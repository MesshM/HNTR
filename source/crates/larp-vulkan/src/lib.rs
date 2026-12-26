//! An experimental Vulkan host, beside the D3D12 one and apart from it: it
//! shares no object, cache or file with D3D12, and a program built without
//! the `vulkan` feature does not contain it.
//!
//! What a caller works with is small and per batch, not per draw:
//! - [`Device`]: core Vulkan 1.3 and the features the design needs, each
//!   named when it is missing;
//! - [`Buffer`]: bytes in one of four places ([`Place`]);
//! - [`Kernel`]: a compute program with its buffers and parameters;
//! - [`Batch`]: copies, fills and dispatches that say what they read and
//!   write. Barriers follow from that. What a batch names lives until the
//!   card is done with it;
//! - [`Queue`]: takes batches in order and measures ([`Stats`]).
//!
//! No batch without work is accepted: "it ran" always means something ran.
//! It cannot draw the title. See `docs/development/hntr-vulkan-tareas.md`.

mod batch;
pub mod detile;
mod device;
pub mod fsr;
pub mod image;
mod memory;
mod pipelines;
pub mod raster;
pub mod rays;
pub mod shaders;
pub mod title;
pub mod trial;

pub use batch::{Access, Batch, Binding, Kernel, Queue, Stats, Ticket};
pub use device::{Device, validation_errors};
pub use memory::{Buffer, Place};
pub use pipelines::{ComputePipeline, PipelineCounts, Pipelines};
