//! Strongly typed sRGB RGBA color values, hex parsing, and contrast checks.

use std::fmt;

/// Strongly typed sRGB color with 8-bit channels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Color {
    /// Red channel (`0..=255`).
    pub r: u8,
    /// Green channel (`0..=255`).
    pub g: u8,
    /// Blue channel (`0..=255`).
    pub b: u8,
    /// Alpha channel (`0..=255`, where `255` is fully opaque).
    pub a: u8,
}

impl Color {
    /// Construct an opaque color.
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    /// Construct a color with explicit alpha.
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    /// Parse `#RGB`, `#RGBA`, `#RRGGBB`, or `#RRGGBBAA` hex notation.
    pub fn parse_hex(input: &str) -> Option<Self> {
        let hex = input.trim().strip_prefix('#')?;
        match hex.len() {
            3 => {
                let r = expand_nibble(parse_hex_digit(hex.as_bytes()[0])?);
                let g = expand_nibble(parse_hex_digit(hex.as_bytes()[1])?);
                let b = expand_nibble(parse_hex_digit(hex.as_bytes()[2])?);
                Some(Self::rgb(r, g, b))
            }
            4 => {
                let r = expand_nibble(parse_hex_digit(hex.as_bytes()[0])?);
                let g = expand_nibble(parse_hex_digit(hex.as_bytes()[1])?);
                let b = expand_nibble(parse_hex_digit(hex.as_bytes()[2])?);
                let a = expand_nibble(parse_hex_digit(hex.as_bytes()[3])?);
                Some(Self::rgba(r, g, b, a))
            }
            6 => Some(Self::rgb(
                parse_hex_byte(&hex[0..2])?,
                parse_hex_byte(&hex[2..4])?,
                parse_hex_byte(&hex[4..6])?,
            )),
            8 => Some(Self::rgba(
                parse_hex_byte(&hex[0..2])?,
                parse_hex_byte(&hex[2..4])?,
                parse_hex_byte(&hex[4..6])?,
                parse_hex_byte(&hex[6..8])?,
            )),
            _ => None,
        }
    }

    /// Return a copy with alpha scaled by `opacity` (`0.0..=1.0`).
    pub fn with_opacity(self, opacity: f32) -> Self {
        let clamped = opacity.clamp(0.0, 1.0);
        let alpha = (f32::from(self.a) * clamped).round().clamp(0.0, 255.0) as u8;
        Self { a: alpha, ..self }
    }

    /// Format as GTK-compatible CSS `rgb(...)` or `rgba(...)`.
    pub fn to_css(self) -> String {
        if self.a == 255 {
            format!("rgb({}, {}, {})", self.r, self.g, self.b)
        } else {
            let alpha = f32::from(self.a) / 255.0;
            format!("rgba({}, {}, {}, {alpha:.3})", self.r, self.g, self.b)
        }
    }

    /// Compute WCAG 2.1 relative luminance (`0.0..=1.0`).
    pub fn relative_luminance(self) -> f64 {
        let r = linearize(f64::from(self.r) / 255.0);
        let g = linearize(f64::from(self.g) / 255.0);
        let b = linearize(f64::from(self.b) / 255.0);
        0.2126 * r + 0.7152 * g + 0.0722 * b
    }

    /// Compute WCAG 2.1 contrast ratio against `other` (`1.0..=21.0`).
    pub fn contrast_ratio(self, other: Self) -> f64 {
        let l1 = self.relative_luminance();
        let l2 = other.relative_luminance();
        let (lighter, darker) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
        (lighter + 0.05) / (darker + 0.05)
    }
}

impl fmt::Display for Color {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.a == 255 {
            write!(f, "#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
        } else {
            write!(
                f,
                "#{:02x}{:02x}{:02x}{:02x}",
                self.r, self.g, self.b, self.a
            )
        }
    }
}

fn parse_hex_digit(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn expand_nibble(n: u8) -> u8 {
    (n << 4) | n
}

fn parse_hex_byte(s: &str) -> Option<u8> {
    u8::from_str_radix(s, 16).ok()
}

fn linearize(channel: f64) -> f64 {
    if channel <= 0.04045 {
        channel / 12.92
    } else {
        ((channel + 0.055) / 1.055).powf(2.4)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hex_formats() {
        assert_eq!(Color::parse_hex("#fff"), Some(Color::rgb(255, 255, 255)));
        assert_eq!(Color::parse_hex("#0a08"), Some(Color::rgba(0, 170, 0, 136)));
        assert_eq!(Color::parse_hex("#1e293b"), Some(Color::rgb(30, 41, 59)));
        assert_eq!(
            Color::parse_hex("#1e293bcc"),
            Some(Color::rgba(30, 41, 59, 204))
        );
        assert!(Color::parse_hex("1e293b").is_none());
        assert!(Color::parse_hex("#zzzzzz").is_none());
    }

    #[test]
    fn contrast_ratio_black_white_is_21() {
        let ratio = Color::rgb(0, 0, 0).contrast_ratio(Color::rgb(255, 255, 255));
        assert!((ratio - 21.0).abs() < 0.01);
    }

    #[test]
    fn formats_css_correctly() {
        assert_eq!(Color::rgb(10, 20, 30).to_css(), "rgb(10, 20, 30)");
        assert_eq!(
            Color::rgba(10, 20, 30, 128).to_css(),
            "rgba(10, 20, 30, 0.502)"
        );
    }
}
