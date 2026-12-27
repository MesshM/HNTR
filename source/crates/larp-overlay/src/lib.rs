//! The F9 counter's look, drawn on the processor ([`perf`]), as VODKA had it.
//!
//! The panel is a plain value (a *view*) that its owner fills in: it says how
//! large it is and draws itself into a [`Picture`] at any scale. Nothing here
//! knows about D3D12, windows or the game: `larp-gpu` samples the figures and
//! blends the picture into the frame.
//!
//! Lengths are in design units: pixels of a 1280 x 720 picture.

pub mod canvas;
pub mod geometry;
pub mod meter;
pub mod perf;
pub mod text;
pub mod theme;
pub mod widgets;

pub use canvas::{Canvas, Picture};
pub use geometry::{Point, Rect, Size};
pub use perf::PerfView;
pub use theme::{Rgb, Theme};

/// A number with its thousands separated: "3,798".
pub fn count(value: u64) -> String {
    let mut digits = value.to_string();
    let mut end = digits.len();
    while end > 3 {
        end -= 3;
        digits.insert(end, ',');
    }
    digits
}

/// The card's memory in use, against the target the layer aims to stay
/// under (or the budget where there is none).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Vram {
    pub used: u64,
    pub target: Option<u64>,
    pub budget: u64,
    /// What holds it, largest first. Drawn as segments of the bar.
    pub pools: Vec<Pool>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pool {
    pub name: String,
    pub bytes: u64,
}
