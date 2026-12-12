//! Light and dark color palettes following the system appearance,
//! with Material You-inspired tonal accent themes (Blue, Purple, Green).

use crate::state::LogKind;
use gpui::{Font, FontFallbacks, FontWeight, Rgba, WindowAppearance, rgb};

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
                ok: rgb(0x15803d),
                danger: rgb(0xb91c1c),
                log_header: rgb(0x0369a1),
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
                ok: rgb(0x15803d),
                danger: rgb(0xb91c1c),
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
                accent: rgb(0x047857),
                accent_text: rgb(0xffffff),
                ok: rgb(0x047857),
                danger: rgb(0xb91c1c),
                log_header: rgb(0x0f766e),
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
                accent: rgb(0x3573b8),
                accent_text: rgb(0xffffff),
                ok: rgb(0x2ecc71),
                danger: rgb(0xef6a5a),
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
                accent: rgb(0x7c5cd6),
                accent_text: rgb(0xffffff),
                ok: rgb(0x2ecc71),
                danger: rgb(0xef6a5a),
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
                danger: rgb(0xef6a5a),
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

/// Monospaced font at the given weight (log lines, pirate art text).
pub(crate) fn mono_font(weight: FontWeight) -> Font {
    let mut font = gpui::font("DejaVu Sans Mono");
    font.weight = weight;
    font
}

/// Default UI text font with emoji fallbacks.
pub(crate) fn text_input_font() -> Font {
    let mut font = gpui::font(".SystemUIFont");
    font.fallbacks = Some(FontFallbacks::from_fonts(vec![
        "Noto Color Emoji".to_owned(),
        "Segoe UI Emoji".to_owned(),
    ]));
    font
}

/// Color-emoji font used as the *primary* family for emoji graphemes.
///
/// As a fallback this font loses shaping to monochrome symbol fonts that
/// also cover pictographs (DejaVu Sans covers U+1F600..U+1F623, for
/// example), which is what made emoji render whitewashed. Making it primary
/// for emoji graphemes guarantees the color glyphs are picked.
pub(crate) fn emoji_font() -> Font {
    let mut font = gpui::font("Noto Color Emoji");
    font.fallbacks = Some(FontFallbacks::from_fonts(vec![
        "Segoe UI Emoji".to_owned(),
        "Noto Sans Symbols 2".to_owned(),
    ]));
    font
}

#[cfg(test)]
mod tests {
    use super::*;

    /// WCAG 2.x relative luminance of an sRGB color.
    fn luminance(c: Rgba) -> f32 {
        fn linear(v: f32) -> f32 {
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        }
        0.2126 * linear(c.red) + 0.7152 * linear(c.green) + 0.0722 * linear(c.blue)
    }

    fn contrast(a: Rgba, b: Rgba) -> f32 {
        let (hi, lo) = {
            let (x, y) = (luminance(a), luminance(b));
            if x >= y { (x, y) } else { (y, x) }
        };
        (hi + 0.05) / (lo + 0.05)
    }

    /// Every palette's text-bearing colors must meet WCAG AA against the
    /// backgrounds they are drawn on (AAA for primary text). Tokens are
    /// the single source of truth, so this guards all screens at once.
    #[test]
    fn text_colors_meet_wcag_aa_on_their_backgrounds() {
        for accent in AccentTheme::ALL {
            for t in [ThemeColors::light(accent), ThemeColors::dark(accent)] {
                for (name, fg, bg, min) in [
                    ("text/window_bg", t.text, t.window_bg, 7.0),
                    ("text/surface", t.text, t.surface, 7.0),
                    ("text/well", t.text, t.well, 7.0),
                    ("text_muted/window_bg", t.text_muted, t.window_bg, 4.5),
                    ("text_muted/surface", t.text_muted, t.surface, 4.5),
                    ("ok/window_bg", t.ok, t.window_bg, 4.5),
                    ("danger/window_bg", t.danger, t.window_bg, 4.5),
                    ("log_header/window_bg", t.log_header, t.window_bg, 4.5),
                    ("accent_text/accent", t.accent_text, t.accent, 4.5),
                ] {
                    let ratio = contrast(fg, bg);
                    assert!(
                        ratio >= min,
                        "{accent:?} {name}: contrast {ratio:.2} < {min}"
                    );
                }
            }
        }
    }
}
