//! Work for the card, a batch at a time.

use std::collections::VecDeque;
use std::ops::Range;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use ash::vk;
use vk::{AccessFlags2 as A, DescriptorType as T, PipelineStageFlags2 as S};

use crate::{Buffer, ComputePipeline, Device, Place};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Read,
    Write,
}

/// A range of a buffer as a kernel uses it.
#[derive(Clone, Copy)]
pub struct Binding<'a> {
    pub buffer: &'a Arc<Buffer>,
    pub at: u64,
    pub len: u64,
    pub access: Access,
}

/// A compute program: parameters at binding 0 (a uniform buffer), then its
/// storage buffers, all in set 0.
pub struct Kernel {
    device: Arc<Device>,
    set: vk::DescriptorSetLayout,
    layout: vk::PipelineLayout,
    pipeline: vk::Pipeline,
    buffers: usize,
}

impl Kernel {
    /// `spirv` was checked by spirv-val when it was made.
    pub fn new(device: &Arc<Device>, spirv: &[u8], buffers: usize) -> Result<Arc<Kernel>> {
        let d = &device.d;
        let words = ash::util::read_spv(&mut std::io::Cursor::new(spirv)).context("not SPIR-V")?;
        // SAFETY: descriptions outlive the calls; `made` owns what is made.
        unsafe {
            let mut made = Kernel {
                device: device.clone(),
                set: vk::DescriptorSetLayout::null(),
                layout: vk::PipelineLayout::null(),
                pipeline: vk::Pipeline::null(),
                buffers,
            };
            let bindings: Vec<_> = (0..=buffers as u32)
                .map(|n| {
                    vk::DescriptorSetLayoutBinding::default()
                        .binding(n)
                        .descriptor_type(if n == 0 { T::UNIFORM_BUFFER } else { T::STORAGE_BUFFER })
                        .descriptor_count(1)
                        .stage_flags(vk::ShaderStageFlags::COMPUTE)
                })
                .collect();
            made.set = d.create_descriptor_set_layout(&vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings), None)?;
            made.layout = d.create_pipeline_layout(&vk::PipelineLayoutCreateInfo::default().set_layouts(&[made.set]), None)?;
            let module = d.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&words), None)?;
            let stage = vk::PipelineShaderStageCreateInfo::default().stage(vk::ShaderStageFlags::COMPUTE).module(module).name(c"main");
            let info = [vk::ComputePipelineCreateInfo::default().stage(stage).layout(made.layout)];
            let pipelines = d.create_compute_pipelines(vk::PipelineCache::null(), &info, None);
            d.destroy_shader_module(module, None);
            made.pipeline = pipelines.map_err(|(_, e)| e)?[0];
            Ok(Arc::new(made))
        }
    }
}

impl Drop for Kernel {
    fn drop(&mut self) {
        // SAFETY: batches hold their kernels until the card is done.
        unsafe {
            self.device.d.destroy_pipeline(self.pipeline, None);
            self.device.d.destroy_pipeline_layout(self.layout, None);
            self.device.d.destroy_descriptor_set_layout(self.set, None);
        }
    }
}

/// What the queue measured since it was made.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Stats {
    pub batches: u64,
    pub copies: u64,
    pub dispatches: u64,
    pub barriers: u64,
    /// Work a caller asked for that was not recorded.
    pub refused: u64,
    /// The most batches the card had at once.
    pub deepest: usize,
    pub recording: Duration,
    /// The CPU's waits for the card.
    pub waiting: Duration,
    /// Between the first and last command of each batch, on the card. Part
    /// of it may be time behind an earlier batch.
    pub card: Duration,
}

/// Names a submitted batch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Ticket(u64);

/// Ranges used since the last barrier, to know when the next is due.
#[derive(Default)]
struct Hazards(Vec<(vk::Buffer, Range<u64>, Access)>);
impl Hazards {
    /// Whether `uses` must wait for what came before; they are noted.
    fn due(&mut self, uses: &[(vk::Buffer, Range<u64>, Access)]) -> bool {
        let clash = uses.iter().any(|(b, r, a)| {
            self.0.iter().any(|(b2, r2, a2)| {
                b == b2 && r.start < r2.end && r2.start < r.end && (*a == Access::Write || *a2 == Access::Write)
            })
        });
        if clash {
            self.0.clear();
        }
        self.0.extend_from_slice(uses);
        clash
    }
}

const SETS: u32 = 64;
const PARAMETERS: u64 = 64 << 10;

/// Being recorded. Dropped without a submission, its work is not done.
pub struct Batch {
    device: Arc<Device>,
    pool: vk::CommandPool,
    cmd: vk::CommandBuffer,
    sets: vk::DescriptorPool,
    times: vk::QueryPool,
    parameters: Arc<Buffer>,
    parameters_used: u64,
    hazards: Hazards,
    buffers: Vec<Arc<Buffer>>,
    kernels: Vec<Arc<Kernel>>,
    kept: Vec<Arc<dyn std::any::Any + Send + Sync>>,
    counts: Stats,
    started: Instant,
}

impl Batch {
    fn new(device: &Arc<Device>) -> Result<Batch> {
        let d = &device.d;
        // SAFETY: descriptions outlive the calls; `b` owns what is made.
        unsafe {
            let mut b = Batch {
                device: device.clone(),
                pool: vk::CommandPool::null(),
                cmd: vk::CommandBuffer::null(),
                sets: vk::DescriptorPool::null(),
                times: vk::QueryPool::null(),
                parameters: Buffer::new(device, PARAMETERS, Place::Upload)?,
                parameters_used: 0,
                hazards: Hazards::default(),
                buffers: Vec::new(),
                kernels: Vec::new(),
                kept: Vec::new(),
                counts: Stats::default(),
                started: Instant::now(),
            };
            b.pool = d.create_command_pool(&vk::CommandPoolCreateInfo::default().queue_family_index(device.family), None)?;
            b.cmd = d.allocate_command_buffers(&vk::CommandBufferAllocateInfo::default().command_pool(b.pool).command_buffer_count(1))?[0];
            let sizes = [
                vk::DescriptorPoolSize { ty: T::UNIFORM_BUFFER, descriptor_count: SETS },
                vk::DescriptorPoolSize { ty: T::STORAGE_BUFFER, descriptor_count: SETS * 8 },
            ];
            b.sets = d.create_descriptor_pool(&vk::DescriptorPoolCreateInfo::default().max_sets(SETS).pool_sizes(&sizes), None)?;
            b.times = d.create_query_pool(&vk::QueryPoolCreateInfo::default().query_type(vk::QueryType::TIMESTAMP).query_count(2), None)?;
            d.begin_command_buffer(b.cmd, &vk::CommandBufferBeginInfo::default().flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT))?;
            d.cmd_reset_query_pool(b.cmd, b.times, 0, 2);
            b.barrier(); // behind the batches before
            d.cmd_write_timestamp2(b.cmd, S::ALL_COMMANDS, b.times, 0);
            Ok(b)
        }
    }

    fn barrier(&self) {
        let all = A::MEMORY_READ | A::MEMORY_WRITE;
        let b = [vk::MemoryBarrier2::default()
            .src_stage_mask(S::ALL_COMMANDS)
            .src_access_mask(all)
            .dst_stage_mask(S::ALL_COMMANDS | S::HOST)
            .dst_access_mask(all | A::HOST_READ)];
        // SAFETY: recording.
        unsafe { self.device.d.cmd_pipeline_barrier2(self.cmd, &vk::DependencyInfo::default().memory_barriers(&b)) }
    }
    fn uses(&mut self, uses: &[(&Arc<Buffer>, Range<u64>, Access)]) {
        let named: Vec<_> = uses.iter().map(|(b, r, a)| (b.buffer, r.clone(), *a)).collect();
        if self.hazards.due(&named) {
            self.barrier();
            self.counts.barriers += 1;
        }
        self.buffers.extend(uses.iter().map(|(b, ..)| (*b).clone()));
    }
    /// Counts a refusal, so that work left out shows in [`Stats`].
    fn checked(&mut self, ok: bool, why: &str) -> Result<()> {
        if !ok {
            self.counts.refused += 1;
            bail!("{why}");
        }
        Ok(())
    }

    pub fn copy(&mut self, from: &Arc<Buffer>, from_at: u64, to: &Arc<Buffer>, to_at: u64, len: u64) -> Result<()> {
        self.checked(len > 0 && from.holds(from_at, len) && to.holds(to_at, len), "a copy of nothing or past a buffer's end")?;
        let apart = !Arc::ptr_eq(from, to) || from_at + len <= to_at || to_at + len <= from_at;
        self.checked(apart, "a copy over itself")?;
        self.uses(&[(from, from_at..from_at + len, Access::Read), (to, to_at..to_at + len, Access::Write)]);
        let r = [vk::BufferCopy { src_offset: from_at, dst_offset: to_at, size: len }];
        // SAFETY: recording; the ranges are inside the buffers, which live on.
        unsafe { self.device.d.cmd_copy_buffer(self.cmd, from.buffer, to.buffer, &r) };
        self.counts.copies += 1;
        Ok(())
    }

    pub fn fill(&mut self, buffer: &Arc<Buffer>, at: u64, len: u64, word: u32) -> Result<()> {
        self.checked(len > 0 && at.is_multiple_of(4) && len.is_multiple_of(4) && buffer.holds(at, len), "a fill of nothing, unaligned or past the end")?;
        self.uses(&[(buffer, at..at + len, Access::Write)]);
        // SAFETY: as above.
        unsafe { self.device.d.cmd_fill_buffer(self.cmd, buffer.buffer, at, len, word) };
        self.counts.copies += 1;
        Ok(())
    }

    /// Writes `bytes` (64 KiB at most) in the batch's order.
    pub fn write(&mut self, buffer: &Arc<Buffer>, at: u64, bytes: &[u8]) -> Result<()> {
        let len = bytes.len() as u64;
        let whole = at.is_multiple_of(4) && len.is_multiple_of(4) && (1..=65536).contains(&len);
        self.checked(whole && buffer.holds(at, len), "a write of nothing, too much, unaligned or past the end")?;
        self.uses(&[(buffer, at..at + len, Access::Write)]);
        // SAFETY: as above.
        unsafe { self.device.d.cmd_update_buffer(self.cmd, buffer.buffer, at, bytes) };
        self.counts.copies += 1;
        Ok(())
    }

    /// Work of another kind, which holds what it needs with [`Self::keep`]:
    /// alone between two barriers.
    pub(crate) fn alone(&mut self, record: impl FnOnce(vk::CommandBuffer)) {
        self.barrier();
        record(self.cmd);
        self.barrier();
        self.hazards.0.clear();
        self.counts.barriers += 2;
        self.counts.dispatches += 1;
    }

    /// Holds `what` until the card is done with the batch.
    pub(crate) fn keep(&mut self, what: Arc<dyn std::any::Any + Send + Sync>) {
        self.kept.push(what);
    }

    /// A program that may reach any title memory: a barrier on each side.
    pub(crate) fn dispatch_alone(
        &mut self,
        pipeline: &Arc<ComputePipeline>,
        layout: vk::PipelineLayout,
        set: vk::DescriptorSet,
        push: &[u8; 256],
        groups: [u32; 3],
    ) -> Result<()> {
        self.checked(groups.iter().all(|&g| (1..=65535).contains(&g)), "a dispatch of no groups, or too many")?;
        self.barrier();
        let d = &self.device.d;
        let compute = vk::PipelineBindPoint::COMPUTE;
        // SAFETY: recording; the caller keeps the layout and set, `kept` the rest.
        unsafe {
            d.cmd_bind_pipeline(self.cmd, compute, pipeline.pipeline);
            d.cmd_bind_descriptor_sets(self.cmd, compute, layout, 0, &[set], &[]);
            d.cmd_push_constants(self.cmd, layout, vk::ShaderStageFlags::ALL, 0, push);
            d.cmd_dispatch(self.cmd, groups[0], groups[1], groups[2]);
        }
        self.barrier();
        self.hazards.0.clear();
        self.kept.push(pipeline.clone());
        self.counts.barriers += 2;
        self.counts.dispatches += 1;
        Ok(())
    }

    pub fn dispatch(&mut self, kernel: &Arc<Kernel>, parameters: &[u8], bindings: &[Binding<'_>], groups: [u32; 3]) -> Result<()> {
        self.checked(groups.iter().all(|&g| (1..=65535).contains(&g)), "a dispatch of no groups, or too many")?;
        self.checked(bindings.len() == kernel.buffers, "not the kernel's buffers")?;
        self.checked(!parameters.is_empty() && parameters.len().is_multiple_of(4), "parameters are whole words")?;
        // 256: the largest alignment Vulkan lets a device ask for.
        let at = self.parameters_used.next_multiple_of(256);
        self.checked(self.parameters.holds(at, parameters.len() as u64) && self.counts.dispatches < u64::from(SETS), "the batch is full")?;
        for b in bindings {
            self.checked(b.len > 0 && b.at % 256 == 0 && b.buffer.holds(b.at, b.len), "a binding of nothing, unaligned or past the end")?;
        }
        self.parameters.write(at, parameters)?;
        self.parameters_used = at + parameters.len() as u64;
        self.uses(&bindings.iter().map(|b| (b.buffer, b.at..b.at + b.len, b.access)).collect::<Vec<_>>());
        let d = &self.device.d;
        // SAFETY: recording; the pool has room for SETS sets; what is bound lives on.
        unsafe {
            let set = d.allocate_descriptor_sets(&vk::DescriptorSetAllocateInfo::default().descriptor_pool(self.sets).set_layouts(&[kernel.set]))?[0];
            let ranges: Vec<_> = std::iter::once((self.parameters.buffer, at, parameters.len() as u64))
                .chain(bindings.iter().map(|b| (b.buffer.buffer, b.at, b.len)))
                .map(|(buffer, offset, range)| [vk::DescriptorBufferInfo { buffer, offset, range }])
                .collect();
            let writes: Vec<_> = ranges
                .iter()
                .enumerate()
                .map(|(n, info)| {
                    vk::WriteDescriptorSet::default()
                        .dst_set(set)
                        .dst_binding(n as u32)
                        .descriptor_type(if n == 0 { T::UNIFORM_BUFFER } else { T::STORAGE_BUFFER })
                        .buffer_info(info)
                })
                .collect();
            d.update_descriptor_sets(&writes, &[]);
            let compute = vk::PipelineBindPoint::COMPUTE;
            d.cmd_bind_pipeline(self.cmd, compute, kernel.pipeline);
            d.cmd_bind_descriptor_sets(self.cmd, compute, kernel.layout, 0, &[set], &[]);
            d.cmd_dispatch(self.cmd, groups[0], groups[1], groups[2]);
        }
        self.kernels.push(kernel.clone());
        self.counts.dispatches += 1;
        Ok(())
    }
}

impl Drop for Batch {
    fn drop(&mut self) {
        // SAFETY: never submitted, or the queue saw the card finish it.
        unsafe {
            self.device.d.destroy_query_pool(self.times, None);
            self.device.d.destroy_descriptor_pool(self.sets, None);
            self.device.d.destroy_command_pool(self.pool, None);
        }
    }
}

struct State {
    last: u64,
    pending: VecDeque<(u64, Batch)>,
    stats: Stats,
}

/// One queue of the card, in order.
pub struct Queue {
    device: Arc<Device>,
    queue: vk::Queue,
    timeline: vk::Semaphore,
    state: Mutex<State>,
}

impl Queue {
    /// The device has one queue: make one `Queue`.
    pub fn new(device: &Arc<Device>) -> Result<Queue> {
        let mut kind = vk::SemaphoreTypeCreateInfo::default().semaphore_type(vk::SemaphoreType::TIMELINE);
        // SAFETY: a live device, whose family and queue 0 it was made with.
        unsafe {
            Ok(Queue {
                device: device.clone(),
                queue: device.d.get_device_queue(device.family, 0),
                timeline: device.d.create_semaphore(&vk::SemaphoreCreateInfo::default().push_next(&mut kind), None)?,
                state: Mutex::new(State { last: 0, pending: VecDeque::new(), stats: Stats::default() }),
            })
        }
    }
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn batch(&self) -> Result<Batch> {
        Batch::new(&self.device)
    }

    /// Sends the batch. One with nothing in it, or with work refused, is
    /// an error, not a success with less work than asked for.
    pub fn submit(&self, batch: Batch) -> Result<Ticket> {
        let mut s = self.state();
        let c = batch.counts;
        s.stats.refused += c.refused;
        ensure!(c.refused == 0, "{} operations of the batch were refused", c.refused);
        ensure!(c.copies + c.dispatches > 0, "an empty batch");
        let d = &self.device.d;
        let value = s.last + 1;
        // SAFETY: the batch is kept in `pending` until the card is done;
        // the lock orders the use of the queue.
        unsafe {
            batch.barrier();
            d.cmd_write_timestamp2(batch.cmd, S::ALL_COMMANDS, batch.times, 1);
            d.end_command_buffer(batch.cmd)?;
            let cmds = [vk::CommandBufferSubmitInfo::default().command_buffer(batch.cmd)];
            let signals = [vk::SemaphoreSubmitInfo::default().semaphore(self.timeline).value(value).stage_mask(S::ALL_COMMANDS)];
            let info = [vk::SubmitInfo2::default().command_buffer_infos(&cmds).signal_semaphore_infos(&signals)];
            d.queue_submit2(self.queue, &info, vk::Fence::null()).context("submitting to Vulkan")?;
        }
        s.last = value;
        s.stats.batches += 1;
        s.stats.copies += c.copies;
        s.stats.dispatches += c.dispatches;
        s.stats.barriers += c.barriers;
        s.stats.recording += batch.started.elapsed();
        s.pending.push_back((value, batch));
        self.retire(&mut s)?;
        s.stats.deepest = s.stats.deepest.max(s.pending.len());
        Ok(Ticket(value))
    }

    /// Lets go of what the card is done with.
    fn retire(&self, s: &mut State) -> Result<()> {
        // SAFETY: a live semaphore; results of finished batches only.
        unsafe {
            let done = self.device.d.get_semaphore_counter_value(self.timeline)?;
            while s.pending.front().is_some_and(|(v, _)| *v <= done) {
                let Some((_, batch)) = s.pending.pop_front() else { break };
                let mut t = [0u64; 2];
                self.device.d.get_query_pool_results(batch.times, 0, &mut t, vk::QueryResultFlags::TYPE_64)?;
                let (period, mask) = self.device.tick;
                s.stats.card += Duration::from_nanos(((t[1].wrapping_sub(t[0]) & mask) as f64 * period) as u64);
            }
        }
        Ok(())
    }

    /// Returns once the batch is done; an error after `limit`.
    pub fn wait(&self, ticket: Ticket, limit: Duration) -> Result<()> {
        let started = Instant::now();
        let (semaphores, values) = ([self.timeline], [ticket.0]);
        let info = vk::SemaphoreWaitInfo::default().semaphores(&semaphores).values(&values);
        // SAFETY: a live semaphore.
        let waited = unsafe { self.device.d.wait_semaphores(&info, limit.as_nanos().min(u128::from(u64::MAX)) as u64) };
        let mut s = self.state();
        s.stats.waiting += started.elapsed();
        match waited {
            Ok(()) => self.retire(&mut s),
            Err(vk::Result::TIMEOUT) => bail!("the card did not finish within {limit:?}"),
            Err(e) => Err(e).context("waiting for the card"),
        }
    }

    pub fn stats(&self) -> Stats {
        self.state().stats
    }
}

impl Drop for Queue {
    fn drop(&mut self) {
        // SAFETY: the card is idle, then the batches go, then the semaphore.
        unsafe {
            let _ = self.device.d.device_wait_idle();
            self.state().pending.clear();
            self.device.d.destroy_semaphore(self.timeline, None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ash::vk::Handle;

    #[test]
    fn a_barrier_is_due_only_where_ranges_meet_and_one_writes() {
        let [a, b] = [1, 2].map(vk::Buffer::from_raw);
        let mut h = Hazards::default();
        assert!(!h.due(&[(a, 0..64, Access::Write)]));
        assert!(!h.due(&[(a, 64..128, Access::Write)]), "side by side");
        assert!(!h.due(&[(b, 0..64, Access::Write)]), "another buffer");
        assert!(h.due(&[(a, 63..65, Access::Read)]), "read after write");
        assert!(!h.due(&[(a, 0..128, Access::Read)]), "read after read; the writes are behind the barrier");
        assert!(h.due(&[(a, 0..4, Access::Write)]), "write after read");
        assert!(h.due(&[(a, 0..4, Access::Write)]), "write after write");
    }
}
