//! La gráfica según el controlador de AMD (ADLX): uso, reloj, vatios y
//! temperatura para el contador de F9, y si está con los valores de fábrica
//! para el registro de un cierre. Solo lectura: aquí no hay ninguna llamada
//! que cambie un ajuste, y no se debe añadir.
//!
//! Las posiciones de cada método y los nombres siguen las cabeceras en C del
//! SDK oficial (`GPUOpen-LibrariesAndSDKs/ADLX` 2.0, licencia MIT, Copyright
//! Advanced Micro Devices, Inc.): `ADLX.h`, `ISystem.h`,
//! `IPerformanceMonitoring.h` e `IGPUTuning.h`. Solo se usan las interfaces
//! básicas, que están desde la 1.0.
//!
//! `amdadlx64.dll` la instala el controlador y se busca solo en System32. Se
//! carga la primera vez que alguien pide un dato y no se suelta: descargarla
//! con objetos vivos los dejaría colgando. Todo pasa bajo un cerrojo.

use std::ffi::{CStr, c_char, c_void};
use std::sync::{Mutex, OnceLock, PoisonError};

/// `ADLX_RESULT`: los que son un éxito (`ADLX_SUCCEEDED`).
fn succeeded(result: i32) -> bool {
    // ADLX_OK, ADLX_ALREADY_ENABLED y ADLX_ALREADY_INITIALIZED.
    (0..=2).contains(&result)
}

/// Un objeto de ADLX: su primera palabra es la tabla de métodos.
type Object = *mut c_void;

/// Posiciones en las tablas de métodos.
mod slot {
    /// `IADLXInterface`, el principio de todas menos `IADLXSystem`.
    pub const RELEASE: usize = 1;
    /// `IADLXSystem`, que no cuenta referencias.
    pub const SYSTEM_GPUS: usize = 1;
    pub const SYSTEM_TUNING: usize = 8;
    pub const SYSTEM_PERFORMANCE: usize = 9;
    /// `IADLXGPUList`.
    pub const LIST_SIZE: usize = 3;
    pub const LIST_AT: usize = 11;
    /// `IADLXGPU`.
    pub const GPU_DEVICE_ID: usize = 14;
    /// `IADLXPerformanceMonitoringServices`.
    pub const CURRENT_GPU_METRICS: usize = 18;
    pub const SUPPORTED_GPU_METRICS: usize = 21;
    /// `IADLXGPUMetricsSupport`: qué se puede leer (`adlx_bool`).
    pub const HAS_USAGE: usize = 3;
    pub const HAS_CLOCK: usize = 4;
    pub const HAS_TEMPERATURE: usize = 6;
    pub const HAS_POWER: usize = 8;
    pub const HAS_BOARD_POWER: usize = 9;
    /// `IADLXGPUMetrics`.
    pub const USAGE: usize = 4;
    pub const CLOCK: usize = 5;
    pub const TEMPERATURE: usize = 7;
    pub const POWER: usize = 9;
    pub const BOARD_POWER: usize = 10;
    /// `IADLXGPUTuningServices`. (La 5 es `ResetToFactory`: no se usa.)
    pub const IS_AT_FACTORY: usize = 4;
}

/// El método `n` de `object`, como función de tipo `F`.
///
/// # Safety
/// `object` es un objeto vivo de ADLX cuyo método `n` es de tipo `F`.
unsafe fn method<F: Copy>(object: Object, n: usize) -> F {
    const { assert!(size_of::<F>() == size_of::<usize>()) };
    // SAFETY: lo asegura quien llama.
    unsafe {
        let table = *object.cast::<*const usize>();
        std::mem::transmute_copy(&*table.add(n))
    }
}

/// Un objeto con cuenta de referencias; la suelta al terminar.
struct Held(Object);

impl Drop for Held {
    fn drop(&mut self) {
        // SAFETY: un objeto nuestro y vivo; `Release` está en todos.
        unsafe { method::<unsafe extern "system" fn(Object) -> i32>(self.0, slot::RELEASE)(self.0) };
    }
}

/// Llama al método `n`, que devuelve otro objeto.
///
/// # Safety
/// `object` vive y su método `n` es `ADLX_RESULT (this, T** out)`.
unsafe fn made(object: Object, n: usize) -> Option<Held> {
    let mut out: Object = std::ptr::null_mut();
    // SAFETY: lo asegura quien llama.
    let result = unsafe { method::<unsafe extern "system" fn(Object, *mut Object) -> i32>(object, n)(object, &mut out) };
    (succeeded(result) && !out.is_null()).then(|| Held(out))
}

/// Como [`made`], para un método que además recibe la gráfica.
///
/// # Safety
/// `object` y `gpu` viven y el método `n` es `ADLX_RESULT (this, IADLXGPU*, T** out)`.
unsafe fn made_for(object: Object, n: usize, gpu: Object) -> Option<Held> {
    let mut out: Object = std::ptr::null_mut();
    // SAFETY: lo asegura quien llama.
    let result = unsafe {
        method::<unsafe extern "system" fn(Object, Object, *mut Object) -> i32>(object, n)(object, gpu, &mut out)
    };
    (succeeded(result) && !out.is_null()).then(|| Held(out))
}

/// Un número que un método escribe en su único argumento.
///
/// # Safety
/// `object` vive y su método `n` es `ADLX_RESULT (this, T* out)`.
unsafe fn number<T: Copy + Default>(object: Object, n: usize) -> Option<T> {
    let mut out = T::default();
    // SAFETY: lo asegura quien llama.
    let result = unsafe { method::<unsafe extern "system" fn(Object, *mut T) -> i32>(object, n)(object, &mut out) };
    succeeded(result).then_some(out)
}

/// Lo que se puede leer de la gráfica ahora. Lo que falta es `None`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Reading {
    /// Uso, de 0 a 100.
    pub usage: Option<f32>,
    pub clock_mhz: Option<u32>,
    /// De la tarjeta entera donde se sabe; si no, los del chip.
    pub watts: Option<f32>,
    pub celsius: Option<f32>,
}

/// Un dato con sentido, o nada: `most` es el mayor que se cree.
fn sane(value: f64, most: f64) -> Option<f32> {
    (value.is_finite() && (0.0..=most).contains(&value)).then_some(value as f32)
}

/// Qué datos da esta gráfica.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Support {
    usage: bool,
    clock: bool,
    temperature: bool,
    power: bool,
    board_power: bool,
}

struct Reader {
    system: Object,
    gpu: Held,
    performance: Held,
    support: Support,
}

// SAFETY: solo se usa bajo el cerrojo de `READER`, un hilo cada vez, y las
// interfaces de ADLX no están atadas al hilo que las creó.
unsafe impl Send for Reader {}

impl Reader {
    /// # Safety
    /// `system` es el `IADLXSystem` vivo que dio la inicialización.
    unsafe fn new(system: Object, device: Option<u32>) -> Result<Self, &'static str> {
        // SAFETY: `system` vive; cada método es del tipo que dicen las cabeceras.
        unsafe {
            let gpus = made(system, slot::SYSTEM_GPUS).ok_or("no graphics cards listed")?;
            let size = method::<unsafe extern "system" fn(Object) -> u32>(gpus.0, slot::LIST_SIZE)(gpus.0);
            let mut cards = Vec::new();
            for i in 0..size.min(16) {
                let mut out: Object = std::ptr::null_mut();
                let at = method::<unsafe extern "system" fn(Object, u32, *mut Object) -> i32>(gpus.0, slot::LIST_AT);
                if succeeded(at(gpus.0, i, &mut out)) && !out.is_null() {
                    let card = Held(out);
                    let id = number::<PtrOut>(card.0, slot::GPU_DEVICE_ID).and_then(|id| device_id(id.0));
                    cards.push((id, card));
                }
            }
            let ids: Vec<_> = cards.iter().map(|(id, _)| *id).collect();
            let at = pick(&ids, device).ok_or("the game's graphics card is not listed")?;
            let gpu = cards.swap_remove(at).1;
            let performance = made(system, slot::SYSTEM_PERFORMANCE).ok_or("no performance monitoring")?;
            let has = made_for(performance.0, slot::SUPPORTED_GPU_METRICS, gpu.0).ok_or("no list of supported metrics")?;
            // `adlx_bool` es de un byte: se lee como número para no crear un `bool` imposible.
            let yes = |n| number::<u8>(has.0, n).is_some_and(|v| v != 0);
            let support = Support {
                usage: yes(slot::HAS_USAGE),
                clock: yes(slot::HAS_CLOCK),
                temperature: yes(slot::HAS_TEMPERATURE),
                power: yes(slot::HAS_POWER),
                board_power: yes(slot::HAS_BOARD_POWER),
            };
            Ok(Self { system, gpu, performance, support })
        }
    }

    fn read(&self) -> Option<Reading> {
        // SAFETY: objetos vivos de este lector; tipos de las cabeceras.
        unsafe {
            let now = made_for(self.performance.0, slot::CURRENT_GPU_METRICS, self.gpu.0)?;
            let double = |on: bool, n, most| on.then(|| number::<f64>(now.0, n)).flatten().and_then(|v| sane(v, most));
            let s = self.support;
            Some(Reading {
                usage: double(s.usage, slot::USAGE, 100.0),
                clock_mhz: s.clock.then(|| number::<i32>(now.0, slot::CLOCK)).flatten()
                    .and_then(|v| u32::try_from(v).ok()).filter(|v| *v <= 10_000),
                watts: double(s.board_power, slot::BOARD_POWER, 2_000.0)
                    .or_else(|| double(s.power, slot::POWER, 2_000.0)),
                celsius: double(s.temperature, slot::TEMPERATURE, 200.0),
            })
        }
    }

    /// Si los ajustes de rendimiento de la gráfica son los de fábrica.
    fn at_factory(&self) -> Option<bool> {
        // SAFETY: como en `read`.
        unsafe {
            let tuning = made(self.system, slot::SYSTEM_TUNING)?;
            let mut out = 0u8;
            let ask = method::<unsafe extern "system" fn(Object, Object, *mut u8) -> i32>(tuning.0, slot::IS_AT_FACTORY);
            succeeded(ask(tuning.0, self.gpu.0, &mut out)).then_some(out != 0)
        }
    }
}

/// Un `const char*` que escribe ADLX.
#[repr(transparent)]
#[derive(Clone, Copy)]
struct PtrOut(*const c_char);

impl Default for PtrOut {
    fn default() -> Self {
        Self(std::ptr::null())
    }
}

/// El identificador PCI que ADLX da en texto hexadecimal, con `0x` o sin él.
///
/// # Safety
/// `text` es nulo o un texto acabado en cero.
unsafe fn device_id(text: *const c_char) -> Option<u32> {
    if text.is_null() {
        return None;
    }
    // SAFETY: lo asegura quien llama.
    parse_id(unsafe { CStr::from_ptr(text) }.to_str().ok()?)
}

fn parse_id(text: &str) -> Option<u32> {
    let text = text.trim();
    u32::from_str_radix(text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")).unwrap_or(text), 16).ok()
}

/// La gráfica del juego entre las de `ids`; si solo hay una, es esa.
fn pick(ids: &[Option<u32>], device: Option<u32>) -> Option<usize> {
    match device.and_then(|device| ids.iter().position(|id| *id == Some(device))) {
        Some(at) => Some(at),
        None => (ids.len() == 1).then_some(0),
    }
}

/// La versión con la que se pide la biblioteca: la suya, si es de las que
/// tienen estas interfaces.
fn version_to_ask(own: u64) -> Option<u64> {
    matches!(own >> 48, 1 | 2).then_some(own)
}

fn load() -> Result<Reader, &'static str> {
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
    let name: Vec<u16> = "amdadlx64.dll\0".encode_utf16().collect();
    // SAFETY: un nombre acabado en cero, buscado solo en System32.
    let module = unsafe { LoadLibraryExW(name.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32) };
    if module.is_null() {
        return Err("amdadlx64.dll is not in System32");
    }
    // SAFETY: un módulo cargado y nombres acabados en cero.
    let export = |name: &CStr| unsafe { GetProcAddress(module, name.as_ptr().cast()) }.ok_or("amdadlx64.dll lacks a function");
    let (version, start) = (export(c"ADLXQueryFullVersion")?, export(c"ADLXInitialize")?);
    // SAFETY: los tipos de `ADLX.h` para esos nombres.
    let (version, start) = unsafe {
        (
            std::mem::transmute::<_, unsafe extern "C" fn(*mut u64) -> i32>(version),
            std::mem::transmute::<_, unsafe extern "C" fn(u64, *mut Object) -> i32>(start),
        )
    };
    let mut own = 0;
    let mut system = std::ptr::null_mut();
    // SAFETY: salidas nuestras.
    if !succeeded(unsafe { version(&mut own) }) {
        return Err("its version cannot be read");
    }
    let asked = version_to_ask(own).ok_or("a version this program does not know")?;
    // SAFETY: como arriba.
    if !succeeded(unsafe { start(asked, &mut system) }) || system.is_null() {
        return Err("it could not be started");
    }
    let device = crate::host::host_if_initialized().and_then(|host| host.device_id());
    // SAFETY: el sistema que acaba de dar la inicialización.
    let reader = unsafe { Reader::new(system, device) }?;
    tracing::info!(
        version = format_args!("{}.{}.{}", own >> 48, own >> 32 & 0xFFFF, own >> 16 & 0xFFFF),
        support = ?reader.support,
        "ADLX: the graphics card's own figures are read"
    );
    Ok(reader)
}

fn with<T>(ask: impl FnOnce(&Reader) -> Option<T>) -> Option<T> {
    static READER: OnceLock<Option<Mutex<Reader>>> = OnceLock::new();
    let reader = READER
        .get_or_init(|| {
            load()
                .inspect_err(|why| tracing::warn!(why, "ADLX: no figures from the graphics card; its rows are not shown (said once)"))
                .ok()
                .map(Mutex::new)
        })
        .as_ref()?;
    ask(&reader.lock().unwrap_or_else(PoisonError::into_inner))
}

/// Las cifras de ahora. Llama al controlador: nunca desde el hilo que presenta.
pub(crate) fn read() -> Option<Reading> {
    with(|reader| {
        let reading = reader.read();
        if reading.is_none_or(|r| r.usage.is_none()) {
            static SAID: std::sync::Once = std::sync::Once::new();
            SAID.call_once(|| tracing::warn!("ADLX: the graphics card's use cannot be read; its row is not shown (said once)"));
        }
        reading
    })
}

/// Si los ajustes de la gráfica son los de fábrica; `None` si no se sabe.
pub(crate) fn at_factory() -> Option<bool> {
    with(Reader::at_factory)
}

/// La última lectura del contador, que caduca.
#[derive(Default)]
pub(crate) struct Sampler {
    last: Option<(std::time::Instant, Option<Reading>)>,
}

/// Cada cuánto se pregunta al controlador.
pub(crate) const EVERY: std::time::Duration = std::time::Duration::from_millis(500);

impl Sampler {
    /// La lectura en vigor en `now`, pidiendo otra con `ask` si ya toca.
    pub(crate) fn at(&mut self, now: std::time::Instant, ask: impl FnOnce() -> Option<Reading>) -> Option<Reading> {
        match self.last {
            Some((at, reading)) if now.saturating_duration_since(at) < EVERY => reading,
            _ => {
                let reading = ask();
                self.last = Some((now, reading));
                reading
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering::Relaxed;
    use std::time::{Duration, Instant};

    #[test]
    fn a_value_out_of_range_is_no_value() {
        assert_eq!(sane(97.4, 100.0), Some(97.4));
        assert_eq!(sane(0.0, 100.0), Some(0.0));
        for bad in [-1.0, 100.1, f64::NAN, f64::INFINITY] {
            assert_eq!(sane(bad, 100.0), None, "{bad}");
        }
    }

    #[test]
    fn the_games_card_is_picked_and_a_lone_one_needs_no_match() {
        assert_eq!(parse_id("7590"), Some(0x7590));
        assert_eq!(parse_id(" 0x7590 "), Some(0x7590));
        assert_eq!(parse_id("radeon"), None);
        assert_eq!(pick(&[Some(0x164E), Some(0x7590)], Some(0x7590)), Some(1));
        assert_eq!(pick(&[Some(0x164E), Some(0x7590)], Some(0x1234)), None);
        assert_eq!(pick(&[None], Some(0x7590)), Some(0));
        assert_eq!(pick(&[], Some(0x7590)), None);
    }

    #[test]
    fn only_known_major_versions_are_asked_for() {
        assert_eq!(version_to_ask(1 << 48 | 4 << 32), Some(1 << 48 | 4 << 32));
        assert_eq!(version_to_ask(2 << 48 | 125), Some(2 << 48 | 125));
        assert_eq!(version_to_ask(3 << 48), None);
        assert_eq!(version_to_ask(0), None);
    }

    #[test]
    fn the_driver_is_asked_twice_a_second_at_most() {
        let start = Instant::now();
        let mut sampler = Sampler::default();
        let mut asked = 0;
        for tick in 0..8 {
            sampler.at(start + Duration::from_millis(250 * tick), || {
                asked += 1;
                Some(Reading { usage: Some(tick as f32), ..Reading::default() })
            });
        }
        assert_eq!(asked, 4);
        // Un fallo tampoco se repite antes de tiempo.
        let mut sampler = Sampler::default();
        assert_eq!(sampler.at(start, || None), None);
        assert_eq!(sampler.at(start + Duration::from_millis(1), || panic!("too soon")), None);
    }

    /// Un sistema de mentira con las tablas de las cabeceras: cada método
    /// contesta desde su sitio, así que un número de posición equivocado
    /// llama al que no es y falla.
    mod fake {
        use super::super::*;
        use std::sync::atomic::{AtomicI32, AtomicU64, Ordering::Relaxed};

        #[repr(C)]
        pub struct Fake {
            table: *const usize,
            pub refs: AtomicI32,
            made: [Object; 2],
        }

        unsafe extern "system" fn wrong() -> i32 {
            3 // ADLX_FAIL
        }
        unsafe extern "system" fn release(this: Object) -> i32 {
            unsafe { (*this.cast::<Fake>()).refs.fetch_sub(1, Relaxed) - 1 }
        }
        unsafe fn give(this: Object, which: usize, out: *mut Object) -> i32 {
            unsafe {
                let object = (*this.cast::<Fake>()).made[which];
                (*object.cast::<Fake>()).refs.fetch_add(1, Relaxed);
                *out = object;
            }
            0
        }
        unsafe extern "system" fn first(this: Object, out: *mut Object) -> i32 {
            unsafe { give(this, 0, out) }
        }
        unsafe extern "system" fn second(this: Object, out: *mut Object) -> i32 {
            unsafe { give(this, 1, out) }
        }
        unsafe extern "system" fn first_for(this: Object, _gpu: Object, out: *mut Object) -> i32 {
            unsafe { give(this, 0, out) }
        }
        unsafe extern "system" fn second_for(this: Object, _gpu: Object, out: *mut Object) -> i32 {
            unsafe { give(this, 1, out) }
        }
        unsafe extern "system" fn one(_: Object) -> u32 {
            1
        }
        unsafe extern "system" fn at(this: Object, _: u32, out: *mut Object) -> i32 {
            unsafe { give(this, 0, out) }
        }
        unsafe extern "system" fn id(_: Object, out: *mut *const c_char) -> i32 {
            unsafe { *out = c"7590".as_ptr() };
            0
        }
        unsafe extern "system" fn yes(_: Object, out: *mut u8) -> i32 {
            unsafe { *out = 1 };
            0
        }
        unsafe extern "system" fn double<const N: i32>(_: Object, out: *mut f64) -> i32 {
            unsafe { *out = f64::from(N) };
            0
        }
        unsafe extern "system" fn int(_: Object, out: *mut i32) -> i32 {
            unsafe { *out = 3130 };
            0
        }
        unsafe extern "system" fn changed(_: Object, _: Object, out: *mut u8) -> i32 {
            unsafe { *out = 0 };
            0
        }

        fn object(size: usize, methods: &[(usize, usize)], made: [Object; 2]) -> Object {
            let mut table = vec![wrong as *const () as usize; size];
            for &(n, f) in methods {
                table[n] = f;
            }
            Box::into_raw(Box::new(Fake { table: table.leak().as_ptr(), refs: AtomicI32::new(0), made })).cast()
        }

        /// El sistema y todos sus objetos (se quedan en memoria: son de una prueba).
        pub fn system() -> (Object, Vec<Object>) {
            let none = [std::ptr::null_mut(); 2];
            let r = (slot::RELEASE, release as *const () as usize);
            let gpu = object(22, &[r, (14, id as *const () as usize)], none);
            let list = object(13, &[r, (3, one as *const () as usize), (11, at as *const () as usize)], [gpu, gpu]);
            let y = yes as *const () as usize;
            let support = object(25, &[r, (3, y), (4, y), (6, y), (9, y)], none);
            let metrics = object(
                15,
                &[
                    r,
                    (4, double::<97> as *const () as usize),
                    (5, int as *const () as usize),
                    (7, double::<58> as *const () as usize),
                    (10, double::<165> as *const () as usize),
                ],
                none,
            );
            let performance = object(
                23,
                &[r, (18, first_for as *const () as usize), (21, second_for as *const () as usize)],
                [metrics, support],
            );
            let tuning = object(16, &[r, (4, changed as *const () as usize)], none);
            let system = object(
                12,
                &[(1, first as *const () as usize), (9, second as *const () as usize), (8, tuned as *const () as usize)],
                [list, performance],
            );
            TUNING.store(tuning as u64, Relaxed);
            (system, vec![gpu, list, support, metrics, performance, tuning])
        }

        static TUNING: AtomicU64 = AtomicU64::new(0);
        unsafe extern "system" fn tuned(_: Object, out: *mut Object) -> i32 {
            let object = TUNING.load(Relaxed) as Object;
            unsafe {
                (*object.cast::<Fake>()).refs.fetch_add(1, Relaxed);
                *out = object;
            }
            0
        }
    }

    #[test]
    fn figures_come_from_their_places_and_every_object_is_let_go() {
        let (system, objects) = fake::system();
        // SAFETY: el sistema de mentira tiene las tablas de las cabeceras.
        let reader = unsafe { Reader::new(system, Some(0x7590)) }.expect("reader");
        assert!(!reader.support.power && reader.support.board_power);
        let reading = reader.read().expect("reading");
        assert_eq!(
            reading,
            Reading { usage: Some(97.0), clock_mhz: Some(3130), watts: Some(165.0), celsius: Some(58.0) }
        );
        assert_eq!(reader.at_factory(), Some(false));
        drop(reader);
        for object in objects {
            // SAFETY: objetos de la prueba, que no se liberan.
            assert_eq!(unsafe { (*object.cast::<fake::Fake>()).refs.load(Relaxed) }, 0);
        }
    }

    /// En la gráfica de verdad (a mano): `-- --ignored adlx`.
    #[test]
    #[ignore = "asks the installed AMD driver"]
    fn the_installed_driver_answers() {
        let begun = Instant::now();
        let first = read();
        let load = begun.elapsed();
        let begun = Instant::now();
        let second = read();
        println!("first {first:?} in {load:?}; second {second:?} in {:?}; factory {:?}", begun.elapsed(), at_factory());
        assert!(second.is_some_and(|r| r.usage.is_some()));
    }
}
