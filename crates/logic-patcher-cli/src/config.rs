//! Optional TOML configuration file (`~/.config/logic-patcher.toml`).
//!
//! Precedence is strictly: CLI flags > Config file > Built-in defaults.

use crate::args::{Args, ColorWhen};
use serde::Deserialize;
use std::path::{Path, PathBuf};

/// Config file load failures, with the path as context.
#[derive(Debug)]
pub enum ConfigError {
    /// Reading the config file failed.
    Read {
        /// Config file path.
        path: PathBuf,
        /// Underlying I/O error.
        source: std::io::Error,
    },
    /// Parsing the config file failed.
    Parse {
        /// Config file path.
        path: PathBuf,
        /// Underlying TOML error (boxed: `toml::de::Error` is large).
        source: Box<toml::de::Error>,
    },
}

impl std::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ConfigError::Read { path, source } => {
                write!(
                    f,
                    "failed to read config file {}: {}",
                    path.display(),
                    source
                )
            }
            ConfigError::Parse { path, source } => {
                write!(
                    f,
                    "failed to parse config file {}: {}",
                    path.display(),
                    source
                )
            }
        }
    }
}

impl std::error::Error for ConfigError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            ConfigError::Read { source, .. } => Some(source),
            ConfigError::Parse { source, .. } => Some(source),
        }
    }
}

/// User defaults loaded from `logic-patcher.toml`.
#[derive(Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct FileConfig {
    pub name: Option<String>,
    pub roll: Option<String>,
    pub output: Option<PathBuf>,
    pub jobs: Option<usize>,
    pub recursive: Option<bool>,
    pub preserve_structure: Option<bool>,
    pub color: Option<ColorConfigValue>,
    pub post_hook: Option<String>,
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ColorConfigValue {
    Auto,
    Always,
    Never,
}

impl From<ColorConfigValue> for ColorWhen {
    fn from(value: ColorConfigValue) -> Self {
        match value {
            ColorConfigValue::Auto => ColorWhen::Auto,
            ColorConfigValue::Always => ColorWhen::Always,
            ColorConfigValue::Never => ColorWhen::Never,
        }
    }
}

/// Resolve the default config file path (`$XDG_CONFIG_HOME/logic-patcher.toml` or `~/.config/logic-patcher.toml`).
pub fn default_config_path() -> Option<PathBuf> {
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME")
        && !xdg.is_empty()
    {
        return Some(PathBuf::from(xdg).join("logic-patcher.toml"));
    }
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(|home| {
            PathBuf::from(home)
                .join(".config")
                .join("logic-patcher.toml")
        })
}

/// Load `FileConfig` from `path` if it exists; returns `Default` when missing.
pub fn load_config(path: &Path) -> Result<FileConfig, ConfigError> {
    match std::fs::read_to_string(path) {
        Ok(contents) => toml::from_str(&contents).map_err(|source| ConfigError::Parse {
            path: path.to_path_buf(),
            source: Box::new(source),
        }),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(FileConfig::default()),
        Err(source) => Err(ConfigError::Read {
            path: path.to_path_buf(),
            source,
        }),
    }
}

/// Apply `FileConfig` defaults to `Args` without overriding explicitly provided CLI flags.
pub fn apply_config_defaults(args: &mut Args, cfg: &FileConfig, matches: &clap::ArgMatches) {
    use clap::parser::ValueSource;

    let is_cli = |id: &str| matches.value_source(id) == Some(ValueSource::CommandLine);

    if !is_cli("name")
        && args.name.is_none()
        && let Some(name) = &cfg.name
    {
        args.name = Some(name.clone());
    }
    if !is_cli("roll")
        && args.roll.is_none()
        && let Some(roll) = &cfg.roll
    {
        args.roll = Some(roll.clone());
    }
    if !is_cli("output")
        && let Some(output) = &cfg.output
    {
        args.output = output.clone();
    }
    if !is_cli("jobs")
        && let Some(jobs) = cfg.jobs
    {
        args.jobs = jobs;
    }
    if !is_cli("recursive")
        && !is_cli("no_recursive")
        && let Some(recursive) = cfg.recursive
    {
        if recursive {
            args.recursive = true;
        } else {
            args.no_recursive = true;
        }
    }
    if !is_cli("preserve_structure")
        && let Some(preserve) = cfg.preserve_structure
    {
        args.preserve_structure = preserve;
    }
    if !is_cli("color")
        && let Some(color) = cfg.color
    {
        args.color = color.into();
    }
    if !is_cli("post_hook")
        && args.post_hook.is_none()
        && let Some(hook) = &cfg.post_hook
    {
        args.post_hook = Some(hook.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::{CommandFactory, FromArgMatches};

    #[test]
    fn parses_valid_toml_and_rejects_unknown_fields() {
        let valid = r#"
            name = "Rahul Tudu"
            roll = "BT24CS001"
            jobs = 8
            color = "always"
        "#;
        let cfg: FileConfig = toml::from_str(valid).unwrap();
        assert_eq!(cfg.name.as_deref(), Some("Rahul Tudu"));
        assert_eq!(cfg.jobs, Some(8));
        assert_eq!(cfg.color, Some(ColorConfigValue::Always));

        let invalid = r#"unknown_key = true"#;
        assert!(toml::from_str::<FileConfig>(invalid).is_err());
    }

    #[test]
    fn cli_flags_override_config_defaults() {
        let cfg = FileConfig {
            name: Some("Config Name".into()),
            roll: Some("CFG001".into()),
            jobs: Some(2),
            ..Default::default()
        };

        let matches = Args::command()
            .try_get_matches_from(["logic-patcher", "--name", "CLI Name", "--folder", "."])
            .unwrap();
        let mut args = Args::from_arg_matches(&matches).unwrap();
        apply_config_defaults(&mut args, &cfg, &matches);

        assert_eq!(args.name.as_deref(), Some("CLI Name"));
        assert_eq!(args.roll.as_deref(), Some("CFG001"));
        assert_eq!(args.jobs, 2);
    }
}
