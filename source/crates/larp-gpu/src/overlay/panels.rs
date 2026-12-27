//! How the F9 counter is placed and how solid it is, from the settings menu
//! (live) or the start (`LARP_PANEL_*`, set by `larp run` from the menu's
//! file).

use std::sync::atomic::{AtomicU8, Ordering};

/// The corner ([`Corner`], `u8::MAX` unread).
static CORNER: AtomicU8 = AtomicU8::new(u8::MAX);

fn var(key: &str) -> Option<String> {
    std::env::var(format!("LARP_{}", key.to_ascii_uppercase())).ok().filter(|v| !v.trim().is_empty())
}

/// Corner or top-edge anchor for the counter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Corner {
    TopLeft = 0,
    TopRight = 1,
    BottomLeft = 2,
    BottomRight = 3,
    TopCenter = 4,
}

impl Corner {
    fn from_code(code: u8) -> Self {
        match code {
            0 => Self::TopLeft,
            1 => Self::TopRight,
            2 => Self::BottomLeft,
            3 => Self::BottomRight,
            4 => Self::TopCenter,
            _ => Self::TopRight,
        }
    }
}

fn corner_of(value: &str) -> u8 {
    match value.trim().to_ascii_lowercase().as_str() {
        "top-left" | "top_left" | "left" => Corner::TopLeft as u8,
        "bottom-left" | "bottom_left" => Corner::BottomLeft as u8,
        "bottom-right" | "bottom_right" => Corner::BottomRight as u8,
        "top-center" | "top_center" | "center" => Corner::TopCenter as u8,
        "top-right" | "top_right" | "right" | "" | "default" => Corner::TopRight as u8,
        _ => Corner::TopRight as u8,
    }
}

/// The active anchor corner (defaults to top-right so gameplay minimap/tips stay clear).
fn corner() -> Corner {
    let mut c = CORNER.load(Ordering::Relaxed);
    if c == u8::MAX {
        c = corner_of(&var("panel_corner").unwrap_or_default());
        CORNER.store(c, Ordering::Relaxed);
    }
    Corner::from_code(c)
}

/// A share in percent with its bounds, read from the start once.
struct Percent {
    value: AtomicU8,
    key: &'static str,
    least: u32,
    most: u32,
    usual: u32,
}

impl Percent {
    fn of(&self, text: &str) -> u8 {
        text.trim().parse::<u32>().map_or(self.usual, |v| v.clamp(self.least, self.most)) as u8
    }

    fn get(&self) -> u32 {
        let mut p = self.value.load(Ordering::Relaxed);
        if p == 0 {
            p = self.of(&var(self.key).unwrap_or_default());
            self.value.store(p, Ordering::Relaxed);
        }
        u32::from(p)
    }
}

/// How solid the panel's ground is. Text stays solid.
static OPACITY: Percent = Percent { value: AtomicU8::new(0), key: "panel_opacity", least: 40, most: 100, usual: 80 };
static SCALE: Percent = Percent { value: AtomicU8::new(0), key: "panel_scale", least: 50, most: 200, usual: 100 };

pub(super) fn opacity_percent() -> u32 {
    OPACITY.get()
}

/// How much larger (or smaller) the panel is drawn than its own size.
pub(super) fn scale_percent() -> u32 {
    SCALE.get()
}

/// Sets an option of the panel by its key in the menu's file, at once.
/// False if the key is not one of its.
pub fn set(key: &str, value: &str) -> bool {
    match key {
        "panel_corner" => CORNER.store(corner_of(value), Ordering::Relaxed),
        "panel_opacity" => OPACITY.value.store(OPACITY.of(value), Ordering::Relaxed),
        "panel_scale" => SCALE.value.store(SCALE.of(value), Ordering::Relaxed),
        _ => return false,
    }
    super::perf::wake();
    true
}

fn place_in(
    corner: Corner,
    (w, h): (u32, u32),
    (width, height): (u32, u32),
    margin: u32,
) -> (u32, u32) {
    let (room_x, room_y) = (width.saturating_sub(w), height.saturating_sub(h));
    match corner {
        Corner::TopLeft => (margin.min(room_x), margin.min(room_y)),
        Corner::TopRight => (room_x.saturating_sub(margin), margin.min(room_y)),
        Corner::TopCenter => (room_x / 2, margin.min(room_y)),
        Corner::BottomLeft => (margin.min(room_x), room_y.saturating_sub(margin)),
        Corner::BottomRight => (room_x.saturating_sub(margin), room_y.saturating_sub(margin)),
    }
}

/// Where a box `(w, h)` goes in an output `(width, height)`: in the corner,
/// `margin` from its edges (at the edge where it does not fit).
pub(crate) fn place((w, h): (u32, u32), (width, height): (u32, u32), margin: u32) -> (u32, u32) {
    place_in(corner(), (w, h), (width, height), margin)
}

#[cfg(test)]
mod tests {
    use super::{Corner, corner_of, place_in};

    #[test]
    fn unset_corner_defaults_to_top_right_and_supports_top_center() {
        for raw in ["", " ", "default", "top-right", "top_right", "right", "bogus"] {
            assert_eq!(Corner::from_code(corner_of(raw)), Corner::TopRight, "{raw:?}");
        }
        for raw in ["top-center", "top_center", "TOP-CENTER", "center"] {
            assert_eq!(Corner::from_code(corner_of(raw)), Corner::TopCenter, "{raw:?}");
        }
        assert_eq!(Corner::from_code(corner_of("top-left")), Corner::TopLeft);
        assert_eq!(Corner::from_code(corner_of("bottom-left")), Corner::BottomLeft);
        assert_eq!(Corner::from_code(corner_of("bottom-right")), Corner::BottomRight);
    }

    #[test]
    fn percentages_keep_to_their_bounds() {
        let read = |p: &super::Percent, texts: [&str; 5]| texts.map(|t| p.of(t));
        assert_eq!(read(&super::OPACITY, ["", "x", "0", "75", "300"]), [80, 80, 40, 75, 100]);
        assert_eq!(read(&super::SCALE, ["", "x", "0", "75", "300"]), [100, 100, 50, 75, 200]);
        assert!(!super::set("panel_color", "plum"));
    }

    #[test]
    fn place_in_positions_all_five_anchors_cleanly() {
        assert_eq!(place_in(Corner::TopLeft, (200, 40), (1920, 1080), 16), (16, 16));
        assert_eq!(place_in(Corner::TopCenter, (200, 40), (1920, 1080), 16), (860, 16));
        assert_eq!(place_in(Corner::TopRight, (200, 40), (1920, 1080), 16), (1704, 16));
        assert_eq!(place_in(Corner::BottomLeft, (200, 40), (1920, 1080), 16), (16, 1024));
        assert_eq!(place_in(Corner::BottomRight, (200, 40), (1920, 1080), 16), (1704, 1024));
    }
}
