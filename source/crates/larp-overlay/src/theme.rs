//! The counter's colours: the ember palette.

/// A display colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct Rgb(pub [u8; 3]);

impl Rgb {
    pub const fn hex(v: u32) -> Self {
        Self([(v >> 16) as u8, (v >> 8) as u8, v as u8])
    }

    /// This colour moved by `t` (0 to 1) towards `to`.
    pub fn mix(self, to: Rgb, t: f32) -> Self {
        Self(std::array::from_fn(|i| {
            let (a, b) = (f32::from(self.0[i]), f32::from(to.0[i]));
            (a + (b - a) * t).round().clamp(0.0, 255.0) as u8
        }))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Theme {
    /// A panel's background.
    pub bg: Rgb,
    /// Cards and bars on it.
    pub panel: Rgb,
    /// Controls, and the selected row.
    pub surface: Rgb,
    pub line: Rgb,
    pub line_strong: Rgb,
    pub fg: Rgb,
    pub muted: Rgb,
    pub accent: Rgb,
    /// Text on the accent.
    pub on_accent: Rgb,
    pub warn: Rgb,
    pub danger: Rgb,
}

impl Theme {
    /// As more of the scene shows through, move secondary ink towards
    /// the theme's foreground and keep captions distinct.
    pub fn for_opacity(self, percent: u32) -> Self {
        let amount = (80 - percent.clamp(40, 80)) as f32 / 40.0;
        Self {
            muted: self.muted.mix(self.fg, amount * 0.8),
            ..self
        }
    }

    pub const EMBER: Self = Self {
        bg: Rgb::hex(0x0c0b0a),
        panel: Rgb::hex(0x141210),
        surface: Rgb::hex(0x1c1917),
        line: Rgb::hex(0x2a2522),
        line_strong: Rgb::hex(0x433b35),
        fg: Rgb::hex(0xf5f2ee),
        muted: Rgb::hex(0xa89f96),
        accent: Rgb::hex(0xf97316),
        on_accent: Rgb::hex(0x140900),
        warn: Rgb::hex(0xfbbf24),
        danger: Rgb::hex(0xf87171),
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secondary_ink_gains_contrast_only_below_default_opacity() {
        let base = Theme::EMBER;
        for percent in [80, 90, 100] {
            assert_eq!(base.for_opacity(percent), base);
        }
        let mut previous = base.muted.0[0];
        for percent in [70, 60, 50, 40] {
            let muted = base.for_opacity(percent).muted.0[0];
            assert!(muted > previous && muted < base.fg.0[0], "{percent}");
            previous = muted;
        }
        assert_eq!(base.for_opacity(0), base.for_opacity(40));
    }

    #[test]
    fn translucent_surfaces_keep_premultiplied_edges_and_solid_ink() {
        use crate::{Canvas, Point, Rect, Size, text::{Face, TextStyle}};
        let t = Theme::EMBER;
        for (opacity, alpha) in [(40, 102), (80, 204), (100, 255)] {
            let mut c = Canvas::panel(Size::new(144.0, 64.0), 1.0, t.bg, opacity);
            c.surface(Rect::new(12.0, 12.0, 56.0, 40.0), 4.0, t.panel);
            c.text(Point::new(19.0, 39.0), "60", TextStyle::new(Face::Bold, 24.0), t.fg);
            c.rounded(Rect::new(94.0, 26.0, 12.0, 12.0), 6.0, t.accent);
            c.outline(Rect::new(0.0, 0.0, 144.0, 64.0), 10.0, 1.0, t.line);
            let p = c.finish(10.0);
            let at = |x: usize, y: usize| (p.pixels[y * 144 + x], p.alpha[y * 144 + x]);
            for (x, colour) in [(6, t.bg), (61, t.panel)] {
                let rgb = colour.0.map(|v| ((u16::from(v) * u16::from(alpha) + 127) / 255) as u8);
                assert_eq!(at(x, 32), (rgb, alpha), "{opacity}");
            }
            assert_eq!(at(100, 32), (t.accent.0, 255));
            assert_eq!(at(72, 0), (t.line.0, 255));
            assert_eq!(at(0, 0), ([0; 3], 0));
            assert!((15..50).any(|y| (18..55).any(|x| at(x, y) == (t.fg.0, 255))));
            assert!(p.pixels.iter().zip(&p.alpha).all(|(rgb, a)| rgb.iter().all(|v| v <= a)));
        }
    }
}
