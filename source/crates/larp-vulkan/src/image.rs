//! Images, and the title's formats as Vulkan's.

use std::sync::Arc;

use anyhow::{Context, Result, ensure};
use ash::vk;
use vk::Format as F;

use crate::{Batch, Buffer, Device};

/// DXGI format numbers, Vulkan's name, bytes a pixel or 4x4 block. Channel
/// for channel the same bits; typeless formats take the view's.
const FORMATS: [(u32, F, u32); 53] = [
    (2, F::R32G32B32A32_SFLOAT, 16),
    (3, F::R32G32B32A32_UINT, 16),
    (4, F::R32G32B32A32_SINT, 16),
    (10, F::R16G16B16A16_SFLOAT, 8),
    (11, F::R16G16B16A16_UNORM, 8),
    (12, F::R16G16B16A16_UINT, 8),
    (13, F::R16G16B16A16_SNORM, 8),
    (14, F::R16G16B16A16_SINT, 8),
    (16, F::R32G32_SFLOAT, 8),
    (17, F::R32G32_UINT, 8),
    (18, F::R32G32_SINT, 8),
    (24, F::A2B10G10R10_UNORM_PACK32, 4),
    (25, F::A2B10G10R10_UINT_PACK32, 4),
    (26, F::B10G11R11_UFLOAT_PACK32, 4),
    (28, F::R8G8B8A8_UNORM, 4),
    (29, F::R8G8B8A8_SRGB, 4),
    (30, F::R8G8B8A8_UINT, 4),
    (31, F::R8G8B8A8_SNORM, 4),
    (32, F::R8G8B8A8_SINT, 4),
    (34, F::R16G16_SFLOAT, 4),
    (35, F::R16G16_UNORM, 4),
    (36, F::R16G16_UINT, 4),
    (37, F::R16G16_SNORM, 4),
    (38, F::R16G16_SINT, 4),
    (40, F::D32_SFLOAT, 4),
    (41, F::R32_SFLOAT, 4),
    (42, F::R32_UINT, 4),
    (43, F::R32_SINT, 4),
    (49, F::R8G8_UNORM, 2),
    (50, F::R8G8_UINT, 2),
    (51, F::R8G8_SNORM, 2),
    (54, F::R16_SFLOAT, 2),
    (55, F::D16_UNORM, 2),
    (56, F::R16_UNORM, 2),
    (57, F::R16_UINT, 2),
    (58, F::R16_SNORM, 2),
    (61, F::R8_UNORM, 1),
    (62, F::R8_UINT, 1),
    (63, F::R8_SNORM, 1),
    (67, F::E5B9G9R9_UFLOAT_PACK32, 4),
    (71, F::BC1_RGBA_UNORM_BLOCK, 8),
    (72, F::BC1_RGBA_SRGB_BLOCK, 8),
    (74, F::BC2_UNORM_BLOCK, 16),
    (77, F::BC3_UNORM_BLOCK, 16),
    (78, F::BC3_SRGB_BLOCK, 16),
    (80, F::BC4_UNORM_BLOCK, 8),
    (81, F::BC4_SNORM_BLOCK, 8),
    (83, F::BC5_UNORM_BLOCK, 16),
    (84, F::BC5_SNORM_BLOCK, 16),
    (87, F::B8G8R8A8_UNORM, 4),
    (95, F::BC6H_UFLOAT_BLOCK, 16),
    (98, F::BC7_UNORM_BLOCK, 16),
    (99, F::BC7_SRGB_BLOCK, 16),
];

/// Vulkan's format and its bytes a pixel or block; none for one not mapped.
pub fn format(dxgi: u32) -> Option<(vk::Format, u32)> {
    // D32_FLOAT_S8X24 has padding Vulkan does not show: planes are copied apart.
    if dxgi == 20 {
        return Some((F::D32_SFLOAT_S8_UINT, 8));
    }
    FORMATS.iter().find(|f| f.0 == dxgi).map(|f| (f.1, f.2))
}
pub(crate) fn formats() -> impl Iterator<Item = (u32, vk::Format, u32)> {
    FORMATS.into_iter()
}

fn aspect(format: F) -> vk::ImageAspectFlags {
    use vk::ImageAspectFlags as A;
    match format {
        F::D32_SFLOAT | F::D16_UNORM => A::DEPTH,
        F::D32_SFLOAT_S8_UINT => A::DEPTH | A::STENCIL,
        _ => A::COLOR,
    }
}

pub struct Image {
    device: Arc<Device>,
    pub(crate) image: vk::Image,
    memory: vk::DeviceMemory,
    pub(crate) view: vk::ImageView,
    pub(crate) format: F,
    pub(crate) extent: vk::Extent2D,
    pub(crate) mips: u32,
}

impl Image {
    pub fn new(device: &Arc<Device>, format: F, extent: vk::Extent2D, mips: u32, samples: u32, usage: vk::ImageUsageFlags) -> Result<Arc<Image>> {
        ensure!(extent.width > 0 && extent.height > 0 && mips > 0, "an image of nothing");
        let d = &device.d;
        let samples = vk::SampleCountFlags::from_raw(samples);
        // SAFETY: descriptions outlive the calls; `made` owns each handle.
        unsafe {
            let can = device
                .instance
                .get_physical_device_image_format_properties(device.phys, format, vk::ImageType::TYPE_2D, vk::ImageTiling::OPTIMAL, usage, Default::default())
                .with_context(|| format!("the card has no {format:?} for {usage:?}"))?;
            ensure!(can.sample_counts.contains(samples) && mips <= can.max_mip_levels, "the card has no such {format:?}");
            let mut made = Image { device: device.clone(), image: vk::Image::null(), memory: vk::DeviceMemory::null(), view: vk::ImageView::null(), format, extent, mips };
            let info = vk::ImageCreateInfo::default()
                .image_type(vk::ImageType::TYPE_2D)
                .format(format)
                .extent(extent.into())
                .mip_levels(mips)
                .array_layers(1)
                .samples(samples)
                .usage(usage);
            made.image = d.create_image(&info, None)?;
            let needs = d.get_image_memory_requirements(made.image);
            let kinds = device.memory.memory_types_as_slice();
            let kind = kinds
                .iter()
                .enumerate()
                .position(|(i, t)| needs.memory_type_bits & 1 << i != 0 && t.property_flags == vk::MemoryPropertyFlags::DEVICE_LOCAL)
                .context("no card memory for the image")?;
            made.memory = d.allocate_memory(&vk::MemoryAllocateInfo::default().allocation_size(needs.size).memory_type_index(kind as u32), None)?;
            d.bind_image_memory(made.image, made.memory, 0)?;
            let info = vk::ImageViewCreateInfo::default().image(made.image).view_type(vk::ImageViewType::TYPE_2D).format(format).subresource_range(made.all());
            let viewed = vk::ImageUsageFlags::from_raw(!(vk::ImageUsageFlags::TRANSFER_SRC | vk::ImageUsageFlags::TRANSFER_DST).as_raw());
            if usage.intersects(viewed) {
                made.view = d.create_image_view(&info, None)?;
            }
            Ok(Arc::new(made))
        }
    }
    pub(crate) fn all(&self) -> vk::ImageSubresourceRange {
        vk::ImageSubresourceRange { aspect_mask: aspect(self.format), base_mip_level: 0, level_count: self.mips, base_array_layer: 0, layer_count: 1 }
    }

    /// Everything here is kept in the general layout: one transition, from
    /// nothing, and memory barriers after. Costs of it are for later.
    pub fn begin(self: &Arc<Self>, batch: &mut Batch) {
        let b = [vk::ImageMemoryBarrier2::default()
            .src_stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)
            .src_access_mask(vk::AccessFlags2::MEMORY_WRITE)
            .dst_stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)
            .dst_access_mask(vk::AccessFlags2::MEMORY_READ | vk::AccessFlags2::MEMORY_WRITE)
            .old_layout(vk::ImageLayout::UNDEFINED)
            .new_layout(vk::ImageLayout::GENERAL)
            .image(self.image)
            .subresource_range(self.all())];
        batch.keep(self.clone());
        // SAFETY: recording; the image lives on.
        batch.alone(|cmd| unsafe { self.device.d.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().image_memory_barriers(&b)) });
    }

    fn region(&self, aspect: vk::ImageAspectFlags, mip: u32) -> [vk::BufferImageCopy; 1] {
        let size = vk::Extent3D { width: (self.extent.width >> mip).max(1), height: (self.extent.height >> mip).max(1), depth: 1 };
        let layers = vk::ImageSubresourceLayers { aspect_mask: aspect, mip_level: mip, base_array_layer: 0, layer_count: 1 };
        [vk::BufferImageCopy::default().image_subresource(layers).image_extent(size)]
    }
    /// One plane of a mip, rows without padding, to the start of `to`, which
    /// must hold it.
    pub(crate) fn read(self: &Arc<Self>, batch: &mut Batch, aspect: vk::ImageAspectFlags, mip: u32, to: &Arc<Buffer>) {
        batch.keep(self.clone());
        batch.keep(to.clone());
        let r = self.region(aspect, mip);
        // SAFETY: recording; both live on.
        batch.alone(|cmd| unsafe { self.device.d.cmd_copy_image_to_buffer(cmd, self.image, vk::ImageLayout::GENERAL, to.buffer, &r) });
    }
    pub(crate) fn write(self: &Arc<Self>, batch: &mut Batch, mip: u32, from: &Arc<Buffer>) {
        batch.keep(self.clone());
        batch.keep(from.clone());
        let r = self.region(vk::ImageAspectFlags::COLOR, mip);
        // SAFETY: as above.
        batch.alone(|cmd| unsafe { self.device.d.cmd_copy_buffer_to_image(cmd, from.buffer, self.image, vk::ImageLayout::GENERAL, &r) });
    }
}

impl Drop for Image {
    fn drop(&mut self) {
        // SAFETY: batches hold their images until the card is done.
        unsafe {
            self.device.d.destroy_image_view(self.view, None);
            self.device.d.destroy_image(self.image, None);
            self.device.d.free_memory(self.memory, None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_are_named_once_and_planes_apart() {
        for (i, a) in FORMATS.iter().enumerate() {
            assert!(FORMATS[..i].iter().all(|b| b.0 < a.0 && b.1 != a.1), "{}", a.0);
            assert_eq!(format(a.0), Some((a.1, a.2)));
        }
        // Red is in the low bits of both 10-bit names.
        assert_eq!(format(24), Some((F::A2B10G10R10_UNORM_PACK32, 4)));
        assert_eq!(format(20), Some((F::D32_SFLOAT_S8_UINT, 8)));
        assert_eq!(format(0), None);
        assert_eq!(format(1), None);
    }
}
