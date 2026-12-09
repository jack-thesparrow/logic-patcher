//! Light and dark color palettes following the system appearance,
//! with Material You-inspired tonal accent themes (Blue, Purple, Green).

use crate::state::LogKind;
use gpui::{Rgba, WindowAppearance, rgb};

/// Selectable Material You-inspired accent palette.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AccentTheme {
    #[default]
    Blue,
    Purple,
    Green,
}

impl AccentTheme {
    pub const ALL: [AccentTheme; 3] = [AccentTheme::Purple, AccentTheme::Blue, AccentTheme::Green];

    pub fn label(self) -> &'static str {
        match self {
            AccentTheme::Purple => "Purple",
            AccentTheme::Blue => "Blue",
            AccentTheme::Green => "Green",
        }
    }

    pub fn swatch(self) -> Rgba {
        match self {
            AccentTheme::Purple => rgb(0x8b5cf6),
            AccentTheme::Blue => rgb(0x3b82f6),
            AccentTheme::Green => rgb(0x10b981),
        }
    }
}

/// Concrete color palette for the GUI.
#[derive(Debug, Clone, Copy)]
pub struct ThemeColors {
    pub window_bg: Rgba,
    pub surface: Rgba,
    pub well: Rgba,
    pub row_alt: Rgba,
    pub row_selected: Rgba,
    pub border: Rgba,
    pub text: Rgba,
    pub text_muted: Rgba,
    pub accent: Rgba,
    pub accent_text: Rgba,
    pub ok: Rgba,
    pub danger: Rgba,
    pub log_header: Rgba,
}

impl ThemeColors {
    pub fn from_appearance(appearance: WindowAppearance, accent: AccentTheme) -> Self {
        match appearance {
            WindowAppearance::Dark | WindowAppearance::VibrantDark => Self::dark(accent),
            WindowAppearance::Light | WindowAppearance::VibrantLight => Self::light(accent),
        }
    }

    pub fn light(accent_theme: AccentTheme) -> Self {
        match accent_theme {
            AccentTheme::Blue => Self {
                window_bg: rgb(0xf3f4f6),
                surface: rgb(0xffffff),
                well: rgb(0xf8f9fa),
                row_alt: rgb(0xf1f3f5),
                row_selected: rgb(0xdbeafe),
                border: rgb(0xd5d9e0),
                text: rgb(0x1b1e23),
                text_muted: rgb(0x636b78),
                accent: rgb(0x2563eb),
                accent_text: rgb(0xffffff),
                ok: rgb(0x16a34a),
                danger: rgb(0xdc2626),
                log_header: rgb(0x0284c7),
            },
            AccentTheme::Purple => Self {
                window_bg: rgb(0xf5f3f8),
                surface: rgb(0xffffff),
                well: rgb(0xf8f6fc),
                row_alt: rgb(0xf1edf8),
                row_selected: rgb(0xede9fe),
                border: rgb(0xddd6eb),
                text: rgb(0x1e1b24),
                text_muted: rgb(0x675f78),
                accent: rgb(0x7c3aed),
                accent_text: rgb(0xffffff),
                ok: rgb(0x16a34a),
                danger: rgb(0xdc2626),
                log_header: rgb(0x7c3aed),
            },
            AccentTheme::Green => Self {
                window_bg: rgb(0xf2f7f4),
                surface: rgb(0xffffff),
                well: rgb(0xf6faf7),
                row_alt: rgb(0xebf4ee),
                row_selected: rgb(0xd1fae5),
                border: rgb(0xcfe0d6),
                text: rgb(0x19211d),
                text_muted: rgb(0x5b6b62),
                accent: rgb(0x059669),
                accent_text: rgb(0xffffff),
                ok: rgb(0x059669),
                danger: rgb(0xdc2626),
                log_header: rgb(0x0d9488),
            },
        }
    }

    pub fn dark(accent_theme: AccentTheme) -> Self {
        match accent_theme {
            AccentTheme::Blue => Self {
                window_bg: rgb(0x1e1f22),
                surface: rgb(0x26282c),
                well: rgb(0x17181a),
                row_alt: rgb(0x2a2d32),
                row_selected: rgb(0x2b4365),
                border: rgb(0x393c42),
                text: rgb(0xeaecef),
                text_muted: rgb(0x8e95a2),
                accent: rgb(0x4a90d9),
                accent_text: rgb(0xffffff),
                ok: rgb(0x2ecc71),
                danger: rgb(0xe74c3c),
                log_header: rgb(0x5dade2),
            },
            AccentTheme::Purple => Self {
                window_bg: rgb(0x1f1d26),
                surface: rgb(0x282532),
                well: rgb(0x17151c),
                row_alt: rgb(0x2e2a3a),
                row_selected: rgb(0x3f3163),
                border: rgb(0x3e394d),
                text: rgb(0xedeaf5),
                text_muted: rgb(0x9890ab),
                accent: rgb(0x9d7bf7),
                accent_text: rgb(0xffffff),
                ok: rgb(0x2ecc71),
                danger: rgb(0xe74c3c),
                log_header: rgb(0xb79eff),
            },
            AccentTheme::Green => Self {
                window_bg: rgb(0x1a211e),
                surface: rgb(0x222b27),
                well: rgb(0x131916),
                row_alt: rgb(0x27322d),
                row_selected: rgb(0x1e4b3c),
                border: rgb(0x33413b),
                text: rgb(0xe6f0eb),
                text_muted: rgb(0x889c92),
                accent: rgb(0x2ec28a),
                accent_text: rgb(0x0c1a14),
                ok: rgb(0x2ecc71),
                danger: rgb(0xe74c3c),
                log_header: rgb(0x4dd4a6),
            },
        }
    }

    pub fn log_color(&self, kind: LogKind) -> Rgba {
        match kind {
            LogKind::Info => self.text,
            LogKind::Ok => self.ok,
            LogKind::Skipped => self.text_muted,
            LogKind::Error => self.danger,
            LogKind::Header => self.log_header,
        }
    }
}
