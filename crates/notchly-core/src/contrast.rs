//! Adaptive ink contrast calculation following Apple HIG Liquid Glass guidance:
//! monochrome light ink over dark backdrops, monochrome dark ink over bright backdrops.

/// Straight sRGB 8-bit RGBA color.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rgba8 {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba8 {
    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }
}

/// Default unified Apple-style system accent color (iOS/macOS Blue `#0A84FF`).
/// Centralized here so Phase 3 Settings can customize the accent across all surfaces in one click.
pub const DEFAULT_ACCENT: Rgba8 = Rgba8::new(10, 132, 255, 240);

/// Adaptive foreground ink palette for text, secondary metadata, hairlines, and buttons on glass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InkPalette {
    pub dark_backdrop: bool,
    pub primary: Rgba8,
    pub secondary: Rgba8,
    pub muted: Rgba8,
    pub button_fill: Rgba8,
    pub button_border: Rgba8,
    pub accent_dot: Rgba8,
}

/// Computes WCAG relative luminance (`0.0..=1.0`) from sRGB `[0..=1]` channels.
pub fn relative_luminance(r: f32, g: f32, b: f32) -> f32 {
    fn to_linear(c: f32) -> f32 {
        let c = c.clamp(0.0, 1.0);
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }
    0.2126 * to_linear(r) + 0.7152 * to_linear(g) + 0.0722 * to_linear(b)
}

impl InkPalette {
    /// Chooses an Apple HIG-compliant monochrome ink palette from the average backdrop luminance.
    /// Uses a slight bias toward light ink on dark/mid wallpapers (`threshold = 0.42`) matching
    /// `liquid-rust`'s adaptive glass face transition.
    pub fn from_backdrop_luminance(luminance: f32) -> Self {
        if luminance < 0.42 {
            Self {
                dark_backdrop: true,
                primary: Rgba8::new(255, 255, 255, 245),
                secondary: Rgba8::new(235, 238, 245, 195),
                muted: Rgba8::new(220, 226, 238, 145),
                button_fill: Rgba8::new(255, 255, 255, 34),
                button_border: Rgba8::new(255, 255, 255, 58),
                accent_dot: Rgba8::new(52, 199, 89, 240), // iOS systemGreen
            }
        } else {
            Self {
                dark_backdrop: false,
                primary: Rgba8::new(18, 20, 26, 240),
                secondary: Rgba8::new(40, 44, 54, 190),
                muted: Rgba8::new(58, 64, 76, 155),
                button_fill: Rgba8::new(0, 0, 0, 22),
                button_border: Rgba8::new(0, 0, 0, 44),
                accent_dot: Rgba8::new(40, 178, 76, 240),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dark_backdrop_selects_light_ink_and_bright_backdrop_selects_dark_ink() {
        let dark = InkPalette::from_backdrop_luminance(relative_luminance(0.1, 0.1, 0.15));
        let light = InkPalette::from_backdrop_luminance(relative_luminance(0.9, 0.92, 0.95));
        assert!(dark.dark_backdrop);
        assert!(dark.primary.r > 240);
        assert!(!light.dark_backdrop);
        assert!(light.primary.r < 30);
    }
}
