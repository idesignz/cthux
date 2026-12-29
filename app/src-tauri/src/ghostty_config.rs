//! The user's Ghostty config, read for the few keys that make cthux look like
//! their current terminal: `font-family`, `font-size`, `background`,
//! `foreground`.

use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct TermStyle {
    pub font_family: Option<String>,
    pub font_size: Option<f32>,
    pub background: Option<String>,
    pub foreground: Option<String>,
}

/// `$XDG_CONFIG_HOME/ghostty/config`, else `~/.config/ghostty/config`.
pub fn default_path() -> Option<PathBuf> {
    if let Some(x) = std::env::var_os("XDG_CONFIG_HOME").filter(|x| !x.is_empty()) {
        return Some(PathBuf::from(x).join("ghostty/config"));
    }
    std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config/ghostty/config"))
}

/// The style from `path`; all `None` if it can't be read.
pub fn load(path: &Path) -> TermStyle {
    std::fs::read_to_string(path).map(|s| parse(&s)).unwrap_or_default()
}

/// Ghostty's `key = value` lines; `#` starts a comment line. Repeated
/// `font-family` lines add fallbacks, so the first one is the font; for the
/// other keys the last valid line wins, as in Ghostty.
pub fn parse(text: &str) -> TermStyle {
    let mut s = TermStyle::default();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else { continue };
        let value = unquote(value.trim());
        match key.trim() {
            "font-family" if s.font_family.is_none() && !value.is_empty() => s.font_family = Some(value.to_string()),
            "font-size" => {
                if let Some(n) = value.parse::<f32>().ok().filter(|n| n.is_finite() && *n > 0.0) {
                    s.font_size = Some(n);
                }
            }
            "background" => s.background = hex_color(value).or(s.background),
            "foreground" => s.foreground = hex_color(value).or(s.foreground),
            _ => {}
        }
    }
    s
}

fn unquote(v: &str) -> &str {
    v.strip_prefix('"').and_then(|v| v.strip_suffix('"')).unwrap_or(v)
}

/// `1e1e2e` or `#1E1E2E` → `#1e1e2e`; anything else → None.
fn hex_color(v: &str) -> Option<String> {
    let h = v.strip_prefix('#').unwrap_or(v);
    ((h.len() == 6 || h.len() == 3) && h.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| format!("#{}", h.to_ascii_lowercase()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_four_keys() {
        let s = parse("font-family = \"JetBrains Mono\"\nfont-size = 14\n# c\nbackground = 1e1e2e\n");
        assert_eq!(s.font_family.as_deref(), Some("JetBrains Mono"));
        assert_eq!(s.font_size, Some(14.0));
        assert_eq!(s.background.as_deref(), Some("#1e1e2e"));
        assert_eq!(s.foreground, None);
    }

    #[test]
    fn missing_file_gives_all_none() {
        let s = load(Path::new("/nonexistent/cthux-test/ghostty/config"));
        assert_eq!(s, TermStyle::default());
    }

    #[test]
    fn first_font_family_wins_later_ones_are_fallbacks() {
        let s = parse("font-family = Iosevka\nfont-family = Symbols Nerd Font\n");
        assert_eq!(s.font_family.as_deref(), Some("Iosevka"));
    }

    #[test]
    fn colors_keep_or_gain_the_hash_and_reject_non_hex() {
        let s = parse("foreground = #ECE6D6\nbackground = not-a-color\n");
        assert_eq!(s.foreground.as_deref(), Some("#ece6d6"));
        assert_eq!(s.background, None);
    }

    #[test]
    fn later_values_override_and_junk_is_ignored() {
        let s = parse("font-size = 12\nfont-size = 13.5\nfont-size = huge\nno equals sign\n  # indented comment\n");
        assert_eq!(s.font_size, Some(13.5));
        assert_eq!(s.font_family, None);
    }
}
