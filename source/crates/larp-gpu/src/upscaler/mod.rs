mod audit;
pub(crate) mod camera;
pub mod control;
pub mod hosted_shim;

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::*};
use std::sync::{Arc, Mutex, MutexGuard, Weak};

use windows::Win32::Graphics::Direct3D12::{
    D3D12_RESOURCE_DESC, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,
    D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATES, ID3D12Resource,
};
use windows::core::Interface;

use crate::ffx::Library;
use crate::fsr::{
    DittoNativeBackend, FsrNativeBackend, NativePcTexture, NativePcUpscaleConfig, NativePcUpscaleInput,
};
use crate::host::HostList;
use crate::object::This;
use crate::xess::XessNativeBackend;
use control::{DITTO, FSR, XESS};

/// One upscaler's inputs for one frame: host resources in their shader-read
/// states (the output writable), sizes, and the camera's true near and far.
pub struct UpscaleInputs<'a> {
    pub color: &'a ID3D12Resource,
    pub depth: &'a ID3D12Resource,
    pub vectors: &'a ID3D12Resource,
    pub exposure: Option<&'a ID3D12Resource>,
    pub output: &'a ID3D12Resource,
    pub(crate) descs: Option<&'a Descs>,
    pub render: [u32; 2],
    pub display: [u32; 2],
    pub jitter: [f32; 2],
    pub vectors_scale: [f32; 2],
    pub vectors_jittered: bool,
    pub frame_ms: f32,
    pub pre_exposure: f32,
    pub near: f32,
    pub far: f32,
    pub vfov_rad: f32,
    pub depth_inverted: bool,
    pub hdr: bool,
    pub auto_exposure: bool,
    pub reset: bool,
}

pub(crate) struct Descs {
    color: D3D12_RESOURCE_DESC,
    depth: D3D12_RESOURCE_DESC,
    vectors: D3D12_RESOURCE_DESC,
    exposure: Option<D3D12_RESOURCE_DESC>,
    output: D3D12_RESOURCE_DESC,
}

impl Descs {
    fn of(frame: &TitleFrame) -> Option<Self> {
        let desc = |at: usize| crate::resource::with_host_side(at as This, |copy, _| *copy.desc());
        Some(Descs {
            color: desc(frame.color)?,
            depth: desc(frame.depth)?,
            vectors: desc(frame.vectors)?,
            exposure: desc(frame.exposure),
            output: desc(frame.output)?,
        })
    }
}

/// What an evaluation did with the frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Evaluated {
    pub reset: bool,
}

pub(crate) trait PcUpscaler: Send {
    fn phase_count(&self, render: u32, display: u32) -> i32;
    fn record(&mut self, list: &HostList, inputs: &UpscaleInputs<'_>) -> Result<Evaluated, &'static str>;
    fn vram_bytes(&self) -> u64 {
        0
    }
    fn lists_done(&mut self) {}
}

fn held<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// The sizes and formats an upscaler object is made for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ObjectConfig {
    pub max_render: [u32; 2],
    pub output: [u32; 2],
    pub hdr: bool,
    pub depth_inverted: bool,
    pub depth_infinite: bool,
    pub auto_exposure: bool,
    pub vectors_jittered: bool,
    pub vectors_at_output: bool,
}

/// One frame as the title hands it to its upscaler: its own texture objects by
/// address, jitter in render pixels and motion vectors scaled into them.
#[derive(Clone, Copy, Debug)]
pub struct TitleFrame {
    pub color: usize,
    pub depth: usize,
    pub vectors: usize,
    pub exposure: usize,
    pub output: usize,
    pub jitter: [f32; 2],
    pub vectors_scale: [f32; 2],
    pub render: [u32; 2],
    pub output_size: [u32; 2],
    pub frame_ms: f32,
    pub pre_exposure: f32,
    pub reset: bool,
    pub near: f32,
    pub far: f32,
    pub vfov_rad: f32,
    pub camera: Option<crate::framegen::Camera>,
}

/// Logs, for the exit report, where the cameras of frame generation came from.
pub fn report_exit() {
    tracing::info!("{}", crate::framegen::camera_summary());
}

/// Where an upscaler takes the scene's exposure from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exposure {
    Texture,
    Automatic,
    Fixed,
}

impl Exposure {
    fn of(kind: u32, config: &ObjectConfig, texture: bool, fsr_measures: bool) -> Self {
        if config.auto_exposure && (kind != FSR || fsr_measures) {
            return Self::Automatic;
        }
        match (texture, kind) {
            (true, _) => Self::Texture,
            (false, XESS) => Self::Automatic,
            (false, _) => Self::Fixed,
        }
    }
}

struct Shared(Box<dyn PcUpscaler>);

impl Drop for Shared {
    fn drop(&mut self) {
        self.0.lists_done();
    }
}

struct Native {
    shared: Arc<Mutex<Shared>>,
    exposure: Exposure,
}

impl Native {
    fn made(kind: u32, config: &ObjectConfig, exposure: Exposure) -> Result<Self, &'static str> {
        let _zone = larp_tracy::zone!("upscaler: native context");
        let host = crate::host::host().ok_or("there is no host device")?;
        if crate::ffx::device_removed() {
            return Err("the host device is removed");
        }
        let queue = host.with_queue(crate::queues::GRAPHICS, Clone::clone);
        let asked = NativePcUpscaleConfig {
            max_render: config.max_render,
            display: config.output,
            depth_inverted: config.depth_inverted,
            depth_infinite: config.depth_infinite,
            hdr: config.hdr,
            motion_vectors_at_display: config.vectors_at_output,
            motion_vectors_jittered: config.vectors_jittered,
            dynamic_resolution: false,
            exposure,
        };
        host.log_video_memory("right before the native upscaler is made");
        let made: anyhow::Result<Box<dyn PcUpscaler>> = match kind {
            FSR => FsrNativeBackend::new(&host.device, &queue, asked).map(|made| Box::new(made) as _),
            DITTO => DittoNativeBackend::new(&host.device, &queue, asked).map(|made| Box::new(made) as _),
            XESS => XessNativeBackend::new(&host.device, &queue, asked).map(|made| Box::new(made) as _),
            _ => return Err("no upscaler has this number"),
        };
        host.log_video_memory("right after the native upscaler is made");
        match made {
            Ok(made) => {
                tracing::info!(upscaler = control::name(kind), ?asked, "upscaler: the native backend is made");
                Ok(Native { shared: Arc::new(Mutex::new(Shared(made))), exposure })
            }
            Err(error) => {
                tracing::error!(upscaler = control::name(kind), "upscaler: the native backend was not made: {error:#}");
                Err("its runtime refused the title's sizes or settings")
            }
        }
    }
}

fn texture<'a>(resource: &'a ID3D12Resource, desc: &'a D3D12_RESOURCE_DESC, state: D3D12_RESOURCE_STATES) -> NativePcTexture<'a> {
    NativePcTexture { resource, desc, state, format: desc.Format }
}

fn native_input<'a>(inputs: &UpscaleInputs<'a>, exposure: Exposure) -> Result<NativePcUpscaleInput<'a>, &'static str> {
    const READ: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
    let descs = inputs.descs.ok_or("a texture the title named has no record")?;
    Ok(NativePcUpscaleInput {
        color: texture(inputs.color, &descs.color, READ),
        depth: texture(inputs.depth, &descs.depth, READ),
        motion_vectors: texture(inputs.vectors, &descs.vectors, READ),
        exposure: inputs
            .exposure
            .zip(descs.exposure.as_ref())
            .filter(|_| exposure == Exposure::Texture)
            .map(|(resource, desc)| texture(resource, desc, READ)),
        output: texture(inputs.output, &descs.output, D3D12_RESOURCE_STATE_UNORDERED_ACCESS),
        render: inputs.render,
        display: inputs.display,
        jitter_px: inputs.jitter,
        motion_vector_scale_px: inputs.vectors_scale,
        near: inputs.near,
        far: inputs.far,
        vfov_rad: inputs.vfov_rad,
        depth_inverted: inputs.depth_inverted,
        hdr: inputs.hdr,
        pre_exposure: inputs.pre_exposure,
        reset: inputs.reset,
        frame_time_ms: inputs.frame_ms,
        sharpness: 0.0,
        meters: 1.0,
        flags: 0,
    })
}

fn native_phases(answered: Option<u32>, render: u32, display: u32) -> i32 {
    answered
        .and_then(|count| i32::try_from(count).ok())
        .unwrap_or_else(|| control::jitter_phase_count(render, display))
}

fn native_result(inputs: &UpscaleInputs<'_>, result: anyhow::Result<()>) -> Result<Evaluated, &'static str> {
    static SAID: AtomicU32 = AtomicU32::new(0);
    match result {
        Ok(()) => Ok(Evaluated { reset: inputs.reset }),
        Err(error) => {
            if SAID.fetch_add(1, Relaxed) < 8 {
                tracing::error!("upscaler: a native backend did not upscale a frame: {error:#} (said 8 times at most; counted)");
            }
            Err("the native backend refused the frame")
        }
    }
}

impl PcUpscaler for FsrNativeBackend {
    fn phase_count(&self, render: u32, display: u32) -> i32 {
        native_phases(self.jitter_phase_count(render, display), render, display)
    }

    fn record(&mut self, list: &HostList, inputs: &UpscaleInputs<'_>) -> Result<Evaluated, &'static str> {
        let mut input = native_input(inputs, self.exposure())?;
        input.sharpness = crate::sharpen::strength();
        input.pre_exposure = crate::fsr::pre_exposure_override().unwrap_or(input.pre_exposure);
        let result = crate::mini_pix::record_upscaler(list, "fsr", inputs.render, inputs.display, || unsafe {
            self.evaluate(list.list(), &input)
        });
        native_result(inputs, result)
    }

    fn vram_bytes(&self) -> u64 {
        FsrNativeBackend::vram_bytes(self)
    }

    fn lists_done(&mut self) {
        FsrNativeBackend::lists_done(self);
    }
}

impl PcUpscaler for DittoNativeBackend {
    fn phase_count(&self, render: u32, display: u32) -> i32 {
        native_phases(self.jitter_phase_count(render, display), render, display)
    }

    fn record(&mut self, list: &HostList, inputs: &UpscaleInputs<'_>) -> Result<Evaluated, &'static str> {
        let mut input = native_input(inputs, self.exposure())?;
        input.sharpness = crate::sharpen::strength();
        let result = crate::mini_pix::record_upscaler(list, "dittosr", inputs.render, inputs.display, || unsafe {
            self.evaluate(list.list(), &input)
        });
        native_result(inputs, result)
    }

    fn vram_bytes(&self) -> u64 {
        DittoNativeBackend::vram_bytes(self)
    }

    fn lists_done(&mut self) {
        DittoNativeBackend::lists_done(self);
    }
}

impl PcUpscaler for XessNativeBackend {
    fn phase_count(&self, render: u32, display: u32) -> i32 {
        native_phases(Some(XessNativeBackend::jitter_phase_count(render, display)), render, display)
    }

    fn record(&mut self, list: &HostList, inputs: &UpscaleInputs<'_>) -> Result<Evaluated, &'static str> {
        let mut input = native_input(inputs, self.exposure())?;
        if crate::xess::negate_jitter() {
            input.jitter_px = input.jitter_px.map(|v| -v);
        }
        let result = crate::mini_pix::record_upscaler(list, "xess", inputs.render, inputs.display, || unsafe {
            self.evaluate(list.list(), &input)
        });
        native_result(inputs, result)
    }

    fn vram_bytes(&self) -> u64 {
        XessNativeBackend::vram_bytes(self)
    }

    fn lists_done(&mut self) {
        XessNativeBackend::lists_done(self);
    }
}

/// The upscaler of number `kind` for an object of `config`; none for the title's own.
fn answering(kind: u32, config: &ObjectConfig) -> Option<Native> {
    let made = match kind {
        FSR | DITTO | XESS => {
            Native::made(kind, config, Exposure::of(kind, config, true, !crate::fsr::without_auto_exposure()))
        }
        _ => Err("no upscaler has this number"),
    };
    made.inspect_err(|why| tracing::error!(kind, "upscaler: {why}; the output keeps what it had")).ok()
}

struct Object {
    backend: Option<Native>,
    gone: bool,
}

struct Slot {
    kind: AtomicU32,
    config: ObjectConfig,
    phases_for: AtomicU64,
    owed_reset: AtomicBool,
    last_us: AtomicU64,
    object: Mutex<Object>,
}

static SLOTS: Mutex<Vec<(usize, Arc<Slot>)>> = Mutex::new(Vec::new());
static SLOTS_CHANGED: AtomicU64 = AtomicU64::new(1);

struct Remembered {
    change: u64,
    id: usize,
    slot: Weak<Slot>,
}

thread_local! {
    static LAST_SLOT: RefCell<Remembered> = const { RefCell::new(Remembered { change: 0, id: 0, slot: Weak::new() }) };
}

fn slot(id: usize) -> Option<Arc<Slot>> {
    LAST_SLOT.with_borrow_mut(|last| {
        let change = SLOTS_CHANGED.load(Acquire);
        if last.change != change || last.id != id {
            let found = held(&SLOTS).iter().find(|(at, _)| *at == id).map(|(_, slot)| Arc::downgrade(slot));
            *last = Remembered { change, id, slot: found.unwrap_or_default() };
        }
        last.slot.upgrade()
    })
}

/// Makes the upscaler of the object `id`: the one the settings name.
pub fn create(id: usize, config: ObjectConfig) -> bool {
    let _zone = larp_tracy::zone!("upscaler: create");
    destroy(id);
    let kind = control::answering();
    let backend = answering(kind, &config);
    let made = backend.is_some();
    if kind == XESS {
        crate::sharpen::prewarm_in_background(config.hdr);
    }
    tracing::info!(upscaler = control::name(kind), ?config, "upscaler: made for the title's frame reset");
    note_mismatch(&config);
    let object = Object { backend, gone: false };
    let slot = Slot {
        kind: AtomicU32::new(kind),
        config,
        phases_for: AtomicU64::new(0),
        owed_reset: AtomicBool::new(true),
        last_us: AtomicU64::new(0),
        object: Mutex::new(object),
    };
    held(&SLOTS).push((id, Arc::new(slot)));
    SLOTS_CHANGED.fetch_add(1, AcqRel);
    control::register_live_context(id, config.max_render, config.output);
    made
}

/// Drops the upscaler of the object `id` once the card is done with it.
pub fn destroy(id: usize) {
    let gone = {
        let mut slots = held(&SLOTS);
        slots.iter().position(|(at, _)| *at == id).map(|at| slots.swap_remove(at))
    };
    if let Some((_, slot)) = gone {
        SLOTS_CHANGED.fetch_add(1, AcqRel);
        control::unregister_live_context(id);
        let mut object = held(&slot.object);
        object.gone = true;
        object.backend = None;
    }
}

fn note_mismatch(config: &ObjectConfig) {
    if control::RESET_REQUEST.load(Relaxed) == 0 {
        return;
    }
    let asked = control::asked_for();
    let wanted = control::upscaler_of(asked);
    let wrong_upscaler = wanted == control::OWN;
    let wrong_scale =
        control::expected_render_for_asked(asked, config.output).is_some_and(|expected| expected != config.max_render);
    if wrong_upscaler || wrong_scale {
        control::note_boot_mismatch(asked);
    }
}

/// How many jitter phases the object's upscaler wants from `render` to `display` pixels across.
pub fn phase_count(id: usize, render: u32, display: u32) -> i32 {
    control::QUERIES[0].fetch_add(1, Relaxed);
    let Some(slot) = slot(id) else {
        return control::jitter_phase_count(render, display);
    };
    let object = held(&slot.object);
    match &object.backend {
        Some(native) => held(&native.shared).0.phase_count(render, display),
        None => control::jitter_phase_count(render, display),
    }
}

/// Changes the object `id` to the upscaler the last frame reset took, before anything asks for its jitter.
pub fn follow_taken_choice(id: usize) {
    if let Some(slot) = slot(id) {
        slot.follow_settings(id, control::answering());
    }
}

pub fn changed_phase_count(id: usize, render: u32, display: u32) -> Option<i32> {
    let slot = slot(id)?;
    let asked = u64::from(slot.kind.load(Acquire)) << 48 | u64::from(render) << 24 | u64::from(display);
    (slot.phases_for.swap(asked, AcqRel) != asked).then(|| phase_count(id, render, display))
}

/// The jitter of phase `index` of `count`, in render pixels.
pub fn jitter(index: u32, count: u32) -> [f32; 2] {
    control::QUERIES[1].fetch_add(1, Relaxed);
    crate::flicker::jitter_query(index as i32, count as i32);
    camera::halton_jitter(index, count)
}

/// The jitter of phase `index` of the title's own endless sequence, in render pixels.
pub fn endless_jitter(index: u32) -> [f32; 2] {
    control::QUERIES[1].fetch_add(1, Relaxed);
    camera::r2(index)
}

/// The card memory the object's upscaler says it holds.
pub fn vram_bytes(id: usize) -> u64 {
    control::QUERIES[2].fetch_add(1, Relaxed);
    let Some(slot) = slot(id) else { return 0 };
    let object = held(&slot.object);
    match &object.backend {
        Some(native) => held(&native.shared).0.vram_bytes(),
        None => 0,
    }
}

/// The title shows its last upscaled picture again instead of a new one.
pub fn skipped(id: usize) {
    crate::framegen::missed_upscale(None);
    if let Some(slot) = slot(id) {
        slot.owed_reset.store(true, Release);
    }
}

fn finite(v: f32, or: f32) -> f32 {
    if v.is_finite() { v } else { or }
}

fn sound(frame: &TitleFrame, reset: bool) -> TitleFrame {
    TitleFrame {
        jitter: frame.jitter.map(|v| finite(v, 0.0)),
        vectors_scale: frame.vectors_scale.map(|v| if v == 0.0 { 1.0 } else { finite(v, 1.0) }),
        frame_ms: if frame.frame_ms >= 0.0 { finite(frame.frame_ms, 16.667) } else { 16.667 },
        pre_exposure: if frame.pre_exposure > 0.0 { finite(frame.pre_exposure, 1.0) } else { 1.0 },
        reset,
        ..*frame
    }
}

impl Slot {
    fn follow_settings(&self, id: usize, kind: u32) -> bool {
        if self.kind.load(Acquire) == kind {
            return false;
        }
        let mut object = held(&self.object);
        let from = self.kind.load(Acquire);
        if object.gone || from == kind {
            return false;
        }
        tracing::info!(from = control::name(from), to = control::name(kind), "upscaler: another one answers from this frame on");
        object.backend = None;
        object.backend = answering(kind, &self.config);
        self.kind.store(kind, Release);
        self.owed_reset.store(true, Release);
        control::register_live_context(id, self.config.max_render, self.config.output);
        true
    }
}

/// Records the object's upscaler into the title's open list. False leaves the output
/// as it was.
pub fn evaluate(id: usize, title_list: usize, frame: &TitleFrame) -> bool {
    let title_list = title_list as This;
    let Some(slot) = slot(id) else {
        crate::framegen::missed_upscale(Some(title_list));
        return false;
    };
    let title = crate::framegen::TitleFrameInputs::capture(frame.camera);
    title.replay(|| record(&slot, id, title_list, frame))
}

fn record(slot: &Slot, id: usize, title_list: This, frame: &TitleFrame) -> bool {
    let _zone = larp_tracy::zone!("upscaler: evaluate");
    slot.follow_settings(id, control::answering());
    let owed = slot.owed_reset.swap(false, AcqRel);
    let asked = control::reset_req_gen();
    let forced = asked != 0 && asked > control::reset_done_gen();
    let paused = control::pause(&slot.last_us, crate::host::now_us());
    if let Some(gap) = paused
        && control::PAUSES.fetch_add(1, Relaxed) < 8
    {
        tracing::info!(gap_ms = gap / 1000, "upscaler: history restarted after a pause over a second between frames (said 8 times at most)");
    }
    let frame = sound(frame, frame.reset || forced || owed || paused.is_some());
    note_frame(&frame);
    let done = native(slot, slot.kind.load(Acquire), title_list, &frame);
    match done {
        Some(evaluated) => {
            control::EVALUATED.fetch_add(1, Relaxed);
            control::RESETS.fetch_add(u64::from(evaluated.reset), Relaxed);
            if evaluated.reset && forced {
                control::note_reset_done(asked);
            }
        }
        None => {
            control::FAILED.fetch_add(1, Relaxed);
            slot.owed_reset.store(true, Release);
        }
    }
    done.is_some()
}

fn note_frame(frame: &TitleFrame) {
    crate::flicker::jitter_offset(frame.jitter);
    for (i, v) in frame.render.iter().chain(&frame.output_size).enumerate() {
        control::SIZES[i].store(*v, Relaxed);
    }
    #[cfg(feature = "diagnostics")]
    {
        let [x, y] = frame.jitter;
        let mut span = held(&control::JITTER);
        let span = span.get_or_insert([f32::MAX, f32::MIN, f32::MAX, f32::MIN]);
        *span = [span[0].min(x), span[1].max(x), span[2].min(y), span[3].max(y)];
    }
    control::record_dispatched_sizes(frame.render, frame.output_size);
    static SAID: AtomicBool = AtomicBool::new(false);
    if !SAID.swap(true, Relaxed) {
        tracing::info!(?frame, "upscaler: the title's first frame");
    }
}

struct Resolved<'a> {
    color: &'a ID3D12Resource,
    depth: &'a ID3D12Resource,
    vectors: &'a ID3D12Resource,
    exposure: Option<&'a ID3D12Resource>,
    output: &'a ID3D12Resource,
}

fn resolved<'a>(list: &HostList, frame: &TitleFrame) -> Option<Resolved<'a>> {
    let input = |at: usize| control::input_resource(list, at as This);
    let found = (input(frame.color), input(frame.depth), input(frame.vectors), control::output_resource(list, frame.output as This));
    let (Some(color), Some(depth), Some(vectors), Some(output)) = found else {
        control::SKIPPED.fetch_add(1, Relaxed);
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Relaxed) {
            tracing::warn!(
                colour = found.0.is_some(),
                depth = found.1.is_some(),
                motion_vectors = found.2.is_some(),
                output = found.3.is_some(),
                "upscaler: a frame recorded nothing; a texture the title named has no host copy (false) (said once; counted)"
            );
        }
        return None;
    };
    let exposure = input(frame.exposure);
    if exposure.is_none() {
        control::NO_EXPOSURE.fetch_add(1, Relaxed);
    }
    Some(Resolved { color, depth, vectors, exposure, output })
}

fn inputs_of<'a>(
    config: &ObjectConfig,
    found: &Resolved<'a>,
    output: &'a ID3D12Resource,
    frame: &TitleFrame,
) -> UpscaleInputs<'a> {
    UpscaleInputs {
        color: found.color,
        depth: found.depth,
        vectors: found.vectors,
        exposure: found.exposure,
        output,
        descs: None,
        render: frame.render,
        display: frame.output_size,
        jitter: frame.jitter,
        vectors_scale: frame.vectors_scale,
        vectors_jittered: config.vectors_jittered,
        frame_ms: frame.frame_ms,
        pre_exposure: frame.pre_exposure,
        near: frame.near,
        far: frame.far,
        vfov_rad: frame.vfov_rad,
        depth_inverted: config.depth_inverted,
        hdr: config.hdr,
        auto_exposure: config.auto_exposure,
        reset: frame.reset,
    }
}

fn dispatched(config: &ObjectConfig, frame: &TitleFrame, reset: bool) -> crate::framegen::Dispatched {
    crate::framegen::Dispatched {
        depth: frame.depth as This,
        vectors: frame.vectors as This,
        render: frame.render,
        upscale: frame.output_size,
        vectors_scale: frame.vectors_scale,
        jitter: frame.jitter,
        reset,
        planes: [frame.near, frame.far],
        fov: frame.vfov_rad,
        depth_inverted: config.depth_inverted,
        vectors_jittered: config.vectors_jittered,
        vectors_at_output: config.vectors_at_output,
        camera: frame.camera,
    }
}

fn native(slot: &Slot, kind: u32, title_list: This, frame: &TitleFrame) -> Option<Evaluated> {
    let mut done = None;
    let mut ran = false;
    crate::list::with_state(title_list, |list, state| {
        ran = true;
        done = natively(slot, kind, list, state, title_list, frame);
        crate::cardzones::own(list, crate::cardzones::AFTER_UPSCALER);
    });
    if crate::denoiser::requested() {
        // The noise of the reflections' rays is another one each frame.
        crate::rr_sun::upscaled(false);
    }
    if done.is_none() {
        crate::framegen::missed_upscale(ran.then_some(title_list));
    }
    done
}

fn native_card_name(kind: u32) -> &'static str {
    match kind {
        FSR => crate::fsr::card_name(Library::Amd),
        DITTO => crate::fsr::card_name(Library::Ditto),
        _ => "layer: upscaler (XeSS)",
    }
}

fn natively(
    slot: &Slot,
    kind: u32,
    list: &HostList,
    state: &mut crate::draw::State,
    title_list: This,
    frame: &TitleFrame,
) -> Option<Evaluated> {
    let config = &slot.config;
    let mut object = held(&slot.object);
    let Some(native) = &mut object.backend else { return None };
    let found = resolved(list, frame)?;
    let descs = Descs::of(frame);
    let exposure = Exposure::of(kind, config, found.exposure.is_some(), !crate::fsr::without_auto_exposure());
    if native.exposure != exposure {
        *native = Native::made(kind, config, exposure).ok()?;
    }
    crate::barriers::flush(list);
    list.mark_work();
    crate::cardzones::own(list, native_card_name(kind));
    list.hold(Box::new(native.shared.clone()));
    let inputs = UpscaleInputs { descs: descs.as_ref(), ..inputs_of(config, &found, found.output, frame) };
    let result = list.foreign(|| held(&native.shared).0.record(list, &inputs));
    state.after_foreign(list);
    drop(object);
    let evaluated = result.ok()?;
    if crate::denoiser::shows_debug_view() {
        // SAFETY: the title's open list and its upscaled picture, still in unordered access.
        let held = list.foreign(|| unsafe { crate::denoiser::show_debug_view(list.list(), found.output, frame.output_size) });
        state.after_foreign(list);
        if let Some(held) = held {
            list.hold(held);
        }
    }
    if audit::enabled() {
        list.foreign(|| audit::frame(list, [found.depth, found.vectors], frame, config));
        state.after_foreign(list);
    }
    if crate::mv_flicker::enabled() {
        crate::mv_flicker::inspect_hdr(
            list,
            state,
            Some(found.color),
            Some(found.output),
            frame.render,
            frame.output_size,
            config.hdr,
        );
    }
    crate::framegen::dispatched(list, title_list, &dispatched(config, frame, evaluated.reset));
    if kind == XESS {
        let target = crate::sharpen::prepare(list, found.output.as_raw(), config.hdr);
        crate::sharpen::record(list, state, target);
    }
    Some(evaluated)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame() -> TitleFrame {
        TitleFrame {
            color: 1,
            depth: 2,
            vectors: 3,
            exposure: 4,
            output: 5,
            jitter: [0.25, -0.25],
            vectors_scale: [1.0, 1.0],
            render: [1920, 1080],
            output_size: [3840, 2160],
            frame_ms: 8.0,
            pre_exposure: 1.0,
            reset: false,
            near: 0.1,
            far: 5000.0,
            vfov_rad: 0.9,
            camera: None,
        }
    }

    #[test]
    fn a_dispatch_carries_the_pose_its_frame_was_recorded_with() {
        let viewport = |eye: f32| crate::framegen::Camera {
            matrix: [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [eye, 2.0, 3.0, 1.0]],
            near: 0.1,
            far: 5000.0,
            fov_degrees: 0.9_f32.to_degrees(),
            aspect: 16.0 / 9.0,
        };
        let live = std::cell::Cell::new(viewport(10.0));
        let recorded = TitleFrame { camera: Some(live.get()), ..frame() };
        let title = crate::framegen::TitleFrameInputs::capture(recorded.camera);
        live.set(viewport(11.0));
        let later = crate::framegen::TitleFrameInputs::capture(Some(live.get()));

        let eye = |frame: &TitleFrame| dispatched(&config(), &sound(frame, true), false).camera.map(|camera| camera.matrix[3][0]);
        assert_eq!(eye(&recorded), Some(10.0));
        assert_eq!(eye(&TitleFrame { camera: Some(live.get()), ..frame() }), Some(11.0));
        assert_eq!(eye(&frame()), None);

        let replayed = || crate::framegen::title_view([0.1, 5000.0], 0.9, true).map(|view| view.axes()[3][0]);
        assert_eq!(replayed(), None);
        later.replay(|| {
            assert_eq!(title.replay(replayed), Some(10.0));
            assert_eq!(replayed(), Some(11.0));
        });
        assert_eq!(replayed(), None);
    }

    #[test]
    fn numbers_a_temporal_history_cannot_take_are_replaced() {
        let bad = TitleFrame {
            jitter: [f32::NAN, f32::INFINITY],
            vectors_scale: [0.0, f32::NAN],
            frame_ms: f32::NAN,
            pre_exposure: -1.0,
            ..frame()
        };
        let good = sound(&bad, true);
        assert_eq!((good.jitter, good.vectors_scale), ([0.0; 2], [1.0; 2]));
        assert_eq!((good.frame_ms, good.pre_exposure, good.reset), (16.667, 1.0, true));
        let kept = sound(&frame(), false);
        assert_eq!((kept.jitter, kept.frame_ms, kept.reset), ([0.25, -0.25], 8.0, false));
    }

    fn config() -> ObjectConfig {
        ObjectConfig {
            max_render: [1920, 1080],
            output: [3840, 2160],
            hdr: true,
            depth_inverted: true,
            depth_infinite: false,
            auto_exposure: false,
            vectors_jittered: false,
            vectors_at_output: false,
        }
    }

    #[test]
    fn a_frame_with_the_same_upscaler_takes_no_lock_and_a_gone_object_gets_none() {
        let slot = made(0x74);
        let recording = held(&slot.object);
        assert!(!slot.follow_settings(0x74, FSR));
        drop(recording);
        assert!(slot.follow_settings(0x74, control::OWN));
        assert_eq!(slot.kind.load(Acquire), control::OWN);
        destroy(0x74);
        assert!(!slot.follow_settings(0x74, FSR));
        assert!(held(&slot.object).backend.is_none());
    }

    #[test]
    fn the_object_is_not_locked_before_the_list_is_ready_for_it() {
        let slot = made(0x75);
        let busy = held(&slot.object);
        let (said, heard) = std::sync::mpsc::channel();
        let recording = slot.clone();
        std::thread::spawn(move || {
            said.send(record(&recording, 0x75, std::ptr::null(), &frame()))
        });
        assert_eq!(heard.recv_timeout(std::time::Duration::from_secs(5)), Ok(false));
        drop(busy);
        destroy(0x75);
    }

    #[test]
    fn exposure_comes_from_the_texture_the_runtime_or_the_title_s_own_scale() {
        let measured = ObjectConfig { auto_exposure: true, ..config() };
        for kind in [FSR, DITTO, XESS] {
            assert_eq!(Exposure::of(kind, &config(), true, true), Exposure::Texture);
            assert_eq!(Exposure::of(kind, &measured, true, true), Exposure::Automatic);
        }
        assert_eq!(Exposure::of(FSR, &measured, false, false), Exposure::Fixed);
        assert_eq!(Exposure::of(FSR, &measured, true, false), Exposure::Texture);
        assert_eq!(Exposure::of(DITTO, &measured, false, false), Exposure::Automatic);
        assert_eq!(Exposure::of(XESS, &config(), false, true), Exposure::Automatic);
        assert_eq!(Exposure::of(FSR, &config(), false, true), Exposure::Fixed);
    }

    struct Told(Arc<AtomicU32>);

    impl PcUpscaler for Told {
        fn phase_count(&self, _: u32, _: u32) -> i32 {
            8
        }

        fn record(&mut self, _: &HostList, _: &UpscaleInputs<'_>) -> Result<Evaluated, &'static str> {
            Err("nothing to record")
        }

        fn lists_done(&mut self) {
            self.0.fetch_add(1, Relaxed);
        }
    }

    #[test]
    fn a_replaced_backend_stays_until_the_last_list_that_recorded_it_lets_go() {
        let done = Arc::new(AtomicU32::new(0));
        let native = Native { shared: Arc::new(Mutex::new(Shared(Box::new(Told(done.clone()))))), exposure: Exposure::Fixed };
        let lists: Vec<Box<dyn std::any::Any + Send>> = vec![Box::new(native.shared.clone()), Box::new(native.shared.clone())];
        drop(native);
        let mut lists = lists.into_iter();
        drop(lists.next());
        assert_eq!(done.load(Relaxed), 0);
        drop(lists.next());
        assert_eq!(done.load(Relaxed), 1);
    }

    fn made(id: usize) -> Arc<Slot> {
        let object = Object { backend: None, gone: false };
        let slot = Arc::new(Slot {
            kind: AtomicU32::new(FSR),
            config: config(),
            phases_for: AtomicU64::new(0),
            owed_reset: AtomicBool::new(false),
            last_us: AtomicU64::new(0),
            object: Mutex::new(object),
        });
        held(&SLOTS).push((id, slot.clone()));
        SLOTS_CHANGED.fetch_add(1, AcqRel);
        slot
    }

    #[test]
    fn a_skipped_frame_owes_the_next_one_a_reset() {
        let slot = made(0x71);
        skipped(0x71);
        assert!(slot.owed_reset.swap(false, AcqRel));
        destroy(0x71);
        skipped(0x71);
        assert!(!slot.owed_reset.load(Acquire));
    }

    #[test]
    fn a_remembered_object_is_found_again_until_it_goes() {
        let kept = made(0x72);
        assert!(Arc::ptr_eq(&slot(0x72).unwrap(), &kept));
        assert!(Arc::ptr_eq(&slot(0x72).unwrap(), &kept));
        assert!(slot(0x73).is_none());
        destroy(0x72);
        assert!(slot(0x72).is_none());
        let object = held(&kept.object);
        assert!(object.gone && object.backend.is_none());
    }

}
