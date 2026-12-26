//! A check of the fixed parts of drawing: formats, depth, stencil, blending,
//! samples, mips, sampling, counting and indirect draws. Answers from the
//! rules, worked out here.

use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use ash::vk;
use vk::{CompareOp as Compare, Format as F, ImageAspectFlags as Aspect, ImageLayout, ImageUsageFlags as U};

use crate::image::{self, Image};
use crate::{Buffer, Device, Place, Queue};

const LIMIT: Duration = Duration::from_secs(10);
const SIDE: u32 = 32;
const COLOUR: F = F::R16G16B16A16_SFLOAT;
const DEPTH: F = F::D32_SFLOAT_S8_UINT;

#[derive(Clone, Copy)]
struct Draw {
    colour: [f32; 4],
    /// Left, top, right, bottom of the target, in its -1 to 1.
    area: [f32; 4],
    depth: f32,
    /// Below 0: the colour. Else the picture's mip.
    level: f32,
    corners: u32,
}
#[derive(Clone, Copy, PartialEq)]
struct State {
    samples: u32,
    blend: bool,
    depth: Compare,
    /// Compare and what a pass writes: the reference, or nothing.
    stencil: (Compare, bool),
}

struct Rig<'a> {
    device: &'a Arc<Device>,
    queue: &'a Queue,
    modules: [vk::ShaderModule; 2],
    set_layout: vk::DescriptorSetLayout,
    layout: vk::PipelineLayout,
    pool: vk::DescriptorPool,
    set: vk::DescriptorSet,
    sampler: vk::Sampler,
    pipelines: Vec<(State, vk::Pipeline)>,
}

impl<'a> Rig<'a> {
    fn new(device: &'a Arc<Device>, queue: &'a Queue) -> Result<Self> {
        let d = &device.d;
        // SAFETY: descriptions outlive the calls; `r` owns what is made.
        unsafe {
            let mut r = Rig {
                device,
                queue,
                modules: Default::default(),
                set_layout: Default::default(),
                layout: Default::default(),
                pool: Default::default(),
                set: Default::default(),
                sampler: Default::default(),
                pipelines: Vec::new(),
            };
            for (m, bytes) in r.modules.iter_mut().zip([include_bytes!("../shaders/raster.vert.spv").as_slice(), include_bytes!("../shaders/raster.frag.spv")]) {
                let words = ash::util::read_spv(&mut std::io::Cursor::new(bytes))?;
                *m = d.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&words), None)?;
            }
            let kind = vk::DescriptorType::COMBINED_IMAGE_SAMPLER;
            let binding = [vk::DescriptorSetLayoutBinding::default().descriptor_type(kind).descriptor_count(1).stage_flags(vk::ShaderStageFlags::FRAGMENT)];
            r.set_layout = d.create_descriptor_set_layout(&vk::DescriptorSetLayoutCreateInfo::default().bindings(&binding), None)?;
            let push = [vk::PushConstantRange::default().size(48).stage_flags(vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT)];
            r.layout = d.create_pipeline_layout(&vk::PipelineLayoutCreateInfo::default().set_layouts(&[r.set_layout]).push_constant_ranges(&push), None)?;
            let size = [vk::DescriptorPoolSize { ty: kind, descriptor_count: 1 }];
            r.pool = d.create_descriptor_pool(&vk::DescriptorPoolCreateInfo::default().max_sets(1).pool_sizes(&size), None)?;
            r.set = d.allocate_descriptor_sets(&vk::DescriptorSetAllocateInfo::default().descriptor_pool(r.pool).set_layouts(&[r.set_layout]))?[0];
            let edge = vk::SamplerAddressMode::CLAMP_TO_EDGE;
            let info = vk::SamplerCreateInfo::default()
                .mag_filter(vk::Filter::LINEAR)
                .min_filter(vk::Filter::LINEAR)
                .mipmap_mode(vk::SamplerMipmapMode::LINEAR)
                .address_mode_u(edge)
                .address_mode_v(edge)
                .max_lod(vk::LOD_CLAMP_NONE);
            r.sampler = d.create_sampler(&info, None)?;
            Ok(r)
        }
    }

    fn pipeline(&mut self, state: State) -> Result<vk::Pipeline> {
        if let Some((_, p)) = self.pipelines.iter().find(|(s, _)| *s == state) {
            return Ok(*p);
        }
        let stage = |s, m| vk::PipelineShaderStageCreateInfo::default().stage(s).module(m).name(c"main");
        let stages = [stage(vk::ShaderStageFlags::VERTEX, self.modules[0]), stage(vk::ShaderStageFlags::FRAGMENT, self.modules[1])];
        let formats = [COLOUR];
        let mut rendering = vk::PipelineRenderingCreateInfo::default().color_attachment_formats(&formats).depth_attachment_format(DEPTH).stencil_attachment_format(DEPTH);
        let input = vk::PipelineVertexInputStateCreateInfo::default();
        let assembly = vk::PipelineInputAssemblyStateCreateInfo::default().topology(vk::PrimitiveTopology::TRIANGLE_STRIP);
        let area = vk::Rect2D { offset: Default::default(), extent: vk::Extent2D { width: SIDE, height: SIDE } };
        let ports = [vk::Viewport { x: 0.0, y: 0.0, width: SIDE as f32, height: SIDE as f32, min_depth: 0.0, max_depth: 1.0 }];
        let areas = [area];
        let viewport = vk::PipelineViewportStateCreateInfo::default().viewports(&ports).scissors(&areas);
        let raster = vk::PipelineRasterizationStateCreateInfo::default().line_width(1.0);
        let samples = vk::PipelineMultisampleStateCreateInfo::default().rasterization_samples(vk::SampleCountFlags::from_raw(state.samples));
        let face = vk::StencilOpState {
            compare_op: state.stencil.0,
            pass_op: if state.stencil.1 { vk::StencilOp::REPLACE } else { vk::StencilOp::KEEP },
            compare_mask: 0xff,
            write_mask: 0xff,
            reference: 0x5a,
            ..Default::default()
        };
        let depth = vk::PipelineDepthStencilStateCreateInfo::default()
            .depth_test_enable(true)
            .depth_write_enable(true)
            .depth_compare_op(state.depth)
            .stencil_test_enable(true)
            .front(face)
            .back(face);
        let blend = [vk::PipelineColorBlendAttachmentState::default()
            .blend_enable(state.blend)
            .src_color_blend_factor(vk::BlendFactor::SRC_ALPHA)
            .dst_color_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
            .src_alpha_blend_factor(vk::BlendFactor::ONE)
            .dst_alpha_blend_factor(vk::BlendFactor::ZERO)
            .color_write_mask(vk::ColorComponentFlags::RGBA)];
        let blend = vk::PipelineColorBlendStateCreateInfo::default().attachments(&blend);
        let info = vk::GraphicsPipelineCreateInfo::default()
            .stages(&stages)
            .vertex_input_state(&input)
            .input_assembly_state(&assembly)
            .viewport_state(&viewport)
            .rasterization_state(&raster)
            .multisample_state(&samples)
            .depth_stencil_state(&depth)
            .color_blend_state(&blend)
            .layout(self.layout)
            .push_next(&mut rendering);
        // SAFETY: descriptions outlive the call.
        let p = unsafe { self.device.d.create_graphics_pipelines(vk::PipelineCache::null(), &[info], None).map_err(|(_, e)| e)?[0] };
        self.pipelines.push((state, p));
        Ok(p)
    }

    /// Clears, then draws all; colour, depth, stencil, and the samples each
    /// draw passed. The last draw is indirect.
    fn draw(&mut self, draws: &[(State, Draw)], picture: Option<&Arc<Image>>) -> Result<(Vec<[f32; 4]>, Vec<f32>, Vec<u8>, Vec<u64>)> {
        let samples = draws[0].0.samples;
        let extent = vk::Extent2D { width: SIDE, height: SIDE };
        let device = self.device;
        let targets = U::COLOR_ATTACHMENT | U::TRANSFER_SRC;
        let colour = Image::new(device, COLOUR, extent, 1, samples, targets)?;
        let depth = Image::new(device, DEPTH, extent, 1, samples, U::DEPTH_STENCIL_ATTACHMENT | U::TRANSFER_SRC)?;
        let resolved = Image::new(device, COLOUR, extent, 1, 1, targets | U::TRANSFER_DST)?;
        // The set must name an image even where no draw samples it.
        let named = match picture {
            Some(p) => p.clone(),
            None => Image::new(device, COLOUR, extent, 1, 1, U::SAMPLED)?,
        };
        let pipelines = draws.iter().map(|(s, _)| self.pipeline(*s)).collect::<Result<Vec<_>>>()?;
        let d = &device.d;
        let indirect = Buffer::new(device, 16, Place::Upload)?;
        let mut words = [4u32, 1, 0, 0];
        words[0] = draws.last().context("no draws")?.1.corners;
        indirect.write(0, &words.map(u32::to_le_bytes).concat())?;
        let count = draws.len() as u32;
        // SAFETY: descriptions outlive the calls; the batch is waited for
        // before the pool goes and the set is written again.
        unsafe {
            let info = [vk::DescriptorImageInfo { sampler: self.sampler, image_view: named.view, image_layout: ImageLayout::GENERAL }];
            let write = vk::WriteDescriptorSet::default().dst_set(self.set).descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER).image_info(&info);
            d.update_descriptor_sets(&[write], &[]);
            let queries = d.create_query_pool(&vk::QueryPoolCreateInfo::default().query_type(vk::QueryType::OCCLUSION).query_count(count), None)?;
            let done = (|| {
                let mut batch = self.queue.batch()?;
                for i in [&colour, &depth, &resolved] {
                    i.begin(&mut batch);
                }
                if picture.is_none() {
                    named.begin(&mut batch);
                }
                batch.keep(named.clone());
                batch.keep(indirect.clone());
                let general = ImageLayout::GENERAL;
                batch.alone(|cmd| {
                    d.cmd_reset_query_pool(cmd, queries, 0, count);
                    let attach = |view, clear| {
                        vk::RenderingAttachmentInfo::default()
                            .image_view(view)
                            .image_layout(general)
                            .load_op(vk::AttachmentLoadOp::CLEAR)
                            .store_op(vk::AttachmentStoreOp::STORE)
                            .clear_value(clear)
                    };
                    let mut c = attach(colour.view, vk::ClearValue { color: vk::ClearColorValue { float32: [0.0, 0.0, 0.0, 1.0] } });
                    if samples > 1 {
                        c = c.resolve_mode(vk::ResolveModeFlags::AVERAGE).resolve_image_view(resolved.view).resolve_image_layout(general);
                    }
                    let z = attach(depth.view, vk::ClearValue { depth_stencil: vk::ClearDepthStencilValue { depth: 1.0, stencil: 0 } });
                    let c = [c];
                    let area = vk::Rect2D { offset: Default::default(), extent };
                    let info = vk::RenderingInfo::default().render_area(area).layer_count(1).color_attachments(&c).depth_attachment(&z).stencil_attachment(&z);
                    d.cmd_begin_rendering(cmd, &info);
                    d.cmd_bind_descriptor_sets(cmd, vk::PipelineBindPoint::GRAPHICS, self.layout, 0, &[self.set], &[]);
                    for (n, ((_, draw), p)) in draws.iter().zip(&pipelines).enumerate() {
                        d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, *p);
                        let mut push: Vec<u8> = draw.colour.iter().chain(&draw.area).chain([&draw.depth, &draw.level]).flat_map(|v| v.to_le_bytes()).collect();
                        push.extend([draw.corners, 0].iter().flat_map(|w| w.to_le_bytes()));
                        d.cmd_push_constants(cmd, self.layout, vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT, 0, &push);
                        d.cmd_begin_query(cmd, queries, n as u32, vk::QueryControlFlags::PRECISE);
                        if n + 1 == draws.len() {
                            d.cmd_draw_indirect(cmd, indirect.buffer, 0, 1, 16);
                        } else {
                            d.cmd_draw(cmd, draw.corners, 1, 0, 0);
                        }
                        d.cmd_end_query(cmd, queries, n as u32);
                    }
                    d.cmd_end_rendering(cmd);
                });
                let pixels = u64::from(SIDE * SIDE);
                let back = |bytes| Buffer::new(device, pixels * bytes, Place::ReadBack);
                let (c, z, s) = (back(8)?, back(4)?, back(1)?);
                let shown = if samples > 1 { &resolved } else { &colour };
                shown.read(&mut batch, Aspect::COLOR, 0, &c);
                if samples == 1 {
                    depth.read(&mut batch, Aspect::DEPTH, 0, &z);
                    depth.read(&mut batch, Aspect::STENCIL, 0, &s);
                }
                self.queue.wait(self.queue.submit(batch)?, LIMIT)?;
                let bytes = |b: &Buffer| -> Result<Vec<u8>> {
                    let mut v = vec![0; b.size() as usize];
                    b.read(0, &mut v)?;
                    Ok(v)
                };
                let colours = bytes(&c)?.chunks_exact(8).map(|p| [0, 2, 4, 6].map(|k| half(u16::from_le_bytes([p[k], p[k + 1]])))).collect();
                let depths = bytes(&z)?.chunks_exact(4).map(|p| f32::from_le_bytes([p[0], p[1], p[2], p[3]])).collect();
                let mut passed = vec![0u64; draws.len()];
                d.get_query_pool_results(queries, 0, &mut passed, vk::QueryResultFlags::TYPE_64)?;
                Ok((colours, depths, bytes(&s)?, passed))
            })();
            d.destroy_query_pool(queries, None);
            done
        }
    }
}

impl Drop for Rig<'_> {
    fn drop(&mut self) {
        // SAFETY: every batch was waited for, or the wait idles here.
        unsafe {
            let d = &self.device.d;
            let _ = d.device_wait_idle();
            self.pipelines.iter().for_each(|(_, p)| d.destroy_pipeline(*p, None));
            self.modules.iter().for_each(|m| d.destroy_shader_module(*m, None));
            d.destroy_sampler(self.sampler, None);
            d.destroy_descriptor_pool(self.pool, None);
            d.destroy_pipeline_layout(self.layout, None);
            d.destroy_descriptor_set_layout(self.set_layout, None);
        }
    }
}

fn half(h: u16) -> f32 {
    let (e, m) = (u32::from(h >> 10 & 31), u32::from(h & 1023));
    let v = if e == 0 { m as f32 / 16_777_216.0 } else { f32::from_bits((e + 112) << 23 | m << 13) };
    if h >> 15 != 0 { -v } else { v }
}

/// Every mapped format goes to the card and back bit for bit, and has the
/// uses D3D12 guarantees for its kind.
fn formats(device: &Arc<Device>, queue: &Queue) -> Result<usize> {
    use vk::FormatFeatureFlags as Can;
    let mut n = 0;
    for (dxgi, format, bytes) in image::formats() {
        // SAFETY: a live device.
        let can = unsafe { device.instance.get_physical_device_format_properties(device.phys, format) }.optimal_tiling_features;
        let name = format!("DXGI {dxgi}, {format:?}");
        let depth = matches!(format, F::D32_SFLOAT | F::D16_UNORM);
        ensure!(can.contains(Can::SAMPLED_IMAGE), "{name}: not sampled");
        ensure!(!depth || can.contains(Can::DEPTH_STENCIL_ATTACHMENT), "{name}: no depth target");
        let block = format!("{format:?}").contains("BLOCK");
        let target = !depth && !block && format != F::E5B9G9R9_UFLOAT_PACK32;
        ensure!(!target || can.contains(Can::COLOR_ATTACHMENT), "{name}: no render target");
        if depth {
            continue; // checked by drawing
        }
        let side = if block { SIDE / 4 } else { SIDE };
        let size = u64::from(side * side * bytes);
        let i = Image::new(device, format, vk::Extent2D { width: SIDE, height: SIDE }, 1, 1, U::SAMPLED | U::TRANSFER_SRC | U::TRANSFER_DST)?;
        let (up, back) = (Buffer::new(device, size, Place::Upload)?, Buffer::new(device, size, Place::ReadBack)?);
        // No pattern of a float's exponent all ones: a copy may change a NaN.
        let sent: Vec<u8> = (0..size).map(|b| (b.wrapping_mul(0x9e37_79b9) >> 9) as u8 & 0x3b).collect();
        up.write(0, &sent)?;
        let mut batch = queue.batch()?;
        i.begin(&mut batch);
        i.write(&mut batch, 0, &up);
        i.read(&mut batch, Aspect::COLOR, 0, &back);
        queue.wait(queue.submit(batch)?, LIMIT)?;
        let mut got = vec![0; size as usize];
        back.read(0, &mut got)?;
        ensure!(got == sent, "{name}: other bytes came back");
        n += 1;
    }
    Ok(n)
}

pub fn check(device: &Arc<Device>, queue: &Queue) -> Result<String> {
    let copied = formats(device, queue)?;
    let mut rig = Rig::new(device, queue)?;
    let plain = State { samples: 1, blend: false, depth: Compare::LESS, stencil: (Compare::ALWAYS, false) };
    let full = [-1.0, -1.0, 1.0, 1.0];
    let flat = |colour, area, depth| Draw { colour, area, depth, level: -1.0, corners: 4 };
    let pixel = |x: u32, y: u32| (y * SIDE + x) as usize;
    let all = u64::from(SIDE * SIDE);

    // Red at 0.5; green behind it fails; the left half gets blue in front at
    // half strength; stencil marks the top half, and only there white passes.
    let (red, green, blue, white) = ([1.0, 0.0, 0.0, 1.0], [0.0, 1.0, 0.0, 1.0], [0.0, 0.0, 1.0, 0.5], [0.25, 0.25, 0.25, 1.0]);
    let draws = [
        (plain, flat(red, full, 0.5)),
        (plain, flat(green, full, 0.75)),
        (State { blend: true, ..plain }, flat(blue, [-1.0, -1.0, 0.0, 1.0], 0.25)),
        (State { depth: Compare::ALWAYS, stencil: (Compare::ALWAYS, true), ..plain }, flat(green, [0.0, -1.0, 1.0, 0.0], 0.125)),
        (State { depth: Compare::GREATER, stencil: (Compare::EQUAL, false), ..plain }, flat(white, full, 0.375)),
    ];
    let (colour, depth, stencil, passed) = rig.draw(&draws, None)?;
    for y in 0..SIDE {
        for x in 0..SIDE {
            let (left, top) = (x < SIDE / 2, y < SIDE / 2);
            let (c, z, s) = match (left, top) {
                (true, _) => ([0.5, 0.0, 0.5, 0.5], 0.25, 0),
                (false, true) => (white, 0.375, 0x5a),
                (false, false) => (red, 0.5, 0),
            };
            let at = pixel(x, y);
            ensure!((colour[at], depth[at], stencil[at]) == (c, z, s), "pixel {x},{y}: {:?} {} {}, expected {c:?} {z} {s}", colour[at], depth[at], stencil[at]);
        }
    }
    ensure!(passed == [all, 0, all / 2, all / 4, all / 4], "samples passed: {passed:?}");

    // Four samples at the places Vulkan and D3D12 both fix.
    const PLACES: [[f32; 2]; 4] = [[0.375, 0.125], [0.875, 0.375], [0.125, 0.625], [0.625, 0.875]];
    let triangle = Draw { colour: [1.0; 4], area: [-0.93, -0.87, 0.95, 0.81], depth: 0.5, level: -1.0, corners: 3 };
    let (colour, .., passed) = rig.draw(&[(State { samples: 4, ..plain }, triangle)], None)?;
    let (mut covered, mut partial) = (0, 0);
    for y in 0..SIDE {
        for x in 0..SIDE {
            let mut doubt = false;
            let inside = PLACES.iter().filter(|p| {
                let to = |v: u32, off: f32, low: f32, high: f32| ((v as f32 + off) / SIDE as f32 * 2.0 - 1.0 - low) / (high - low);
                let (u, v) = (to(x, p[0], triangle.area[0], triangle.area[2]), to(y, p[1], triangle.area[1], triangle.area[3]));
                let margin = u.min(v).min(1.0 - u - v);
                doubt |= margin.abs() < 2e-3;
                margin >= 0.0
            });
            let inside = inside.count();
            let got = colour[pixel(x, y)][0] * 4.0;
            ensure!(doubt || got == inside as f32, "4 samples, pixel {x},{y}: {got} covered, expected {inside}");
            covered += got as u64;
            partial += u32::from(got > 0.0 && got < 4.0);
        }
    }
    ensure!(partial > SIDE / 2 && passed == [covered], "samples: {partial} partial pixels, {covered} covered, {passed:?} counted");

    // Two mips of one colour each: between them the mean, by level.
    let picture = Image::new(device, COLOUR, vk::Extent2D { width: 8, height: 8 }, 2, 1, U::SAMPLED | U::TRANSFER_DST)?;
    let mut batch = queue.batch()?;
    picture.begin(&mut batch);
    for (mip, value) in [(0, 0x3c00u16), (1, 0x4400)] {
        let bytes = value.to_le_bytes().repeat(4 * (8 >> mip) * (8 >> mip));
        let up = Buffer::new(device, bytes.len() as u64, Place::Upload)?;
        up.write(0, &bytes)?;
        picture.write(&mut batch, mip, &up);
    }
    queue.wait(queue.submit(batch)?, LIMIT)?;
    for (level, want) in [(0.0, 1.0), (0.5, 2.5), (0.25, 1.75), (1.0, 4.0), (7.0, 4.0)] {
        let (colour, ..) = rig.draw(&[(plain, Draw { level, ..flat([0.0; 4], full, 0.5) })], Some(&picture))?;
        ensure!(colour.iter().all(|c| c.iter().all(|v| (v - want).abs() < 0.02)), "mip {level}: {:?}, expected {want}", colour[0]);
    }
    Ok(format!(
        "raster: {copied} formats there and back; depth, stencil, blending, 4 samples ({partial} partial pixels), mips, sample counts and an indirect draw as the rules say"
    ))
}
