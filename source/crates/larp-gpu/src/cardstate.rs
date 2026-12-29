//! Con el diagnóstico de cierres encendido ([`crate::host::dred_on`]): cómo
//! estaba la gráfica justo antes de un fallo, para el registro. Un hilo
//! propio apunta cada [`EVERY`] su uso, reloj, vatios y temperatura y, de vez
//! en cuando, si sus ajustes son los de fábrica. Solo lee ([`crate::adlx`]).
//!
//! Se apunta antes y no al fallar porque entonces el controlador puede no
//! contestar, y porque tras un reinicio suyo los ajustes ya no son los que
//! había.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::Duration;

use crate::adlx::Reading;

const EVERY: Duration = Duration::from_secs(2);
/// Las últimas lecturas que se guardan: unos diez segundos.
const KEPT: usize = 5;
/// Cada cuántas lecturas se vuelve a mirar si está de fábrica.
const FACTORY_EVERY: u32 = 15;

struct State {
    /// Microsegundos ([`crate::host::now_us`]) y lectura, la última al final.
    readings: VecDeque<(u64, Reading)>,
    /// Cuándo se miró y si eran los de fábrica.
    factory: Option<(u64, bool)>,
}

static STATE: Mutex<State> = Mutex::new(State { readings: VecDeque::new(), factory: None });

impl State {
    fn note(&mut self, at: u64, reading: Option<Reading>) {
        if let Some(reading) = reading {
            if self.readings.len() == KEPT {
                self.readings.pop_front();
            }
            self.readings.push_back((at, reading));
        }
    }

    fn text(&self, now: u64) -> String {
        let seconds = |at: u64| now.saturating_sub(at) as f64 / 1e6;
        let mut text = match self.factory {
            Some((at, factory)) => format!("{} (seen {:.0} s before)", settings(factory), seconds(at)),
            None => "settings not known".to_owned(),
        };
        for (at, r) in &self.readings {
            let known = [
                r.usage.map(|v| format!("{v:.0}% busy")),
                r.clock_mhz.map(|v| format!("{v} MHz")),
                r.watts.map(|v| format!("{v:.0} W")),
                r.celsius.map(|v| format!("{v:.0} C")),
            ];
            let known = known.into_iter().flatten().collect::<Vec<_>>().join(", ");
            if !known.is_empty() {
                text.push_str(&format!("; {:.1} s before: {known}", seconds(*at)));
            }
        }
        text
    }
}

fn settings(factory: bool) -> &'static str {
    if factory { "factory settings" } else { "settings changed from the factory's (overclock, undervolt, power or fan)" }
}

/// Empieza a apuntar, una sola vez.
pub(crate) fn start() {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        let made = std::thread::Builder::new().name("larp-card-state".into()).spawn(|| {
            for turn in 0u32.. {
                let reading = crate::adlx::read();
                let factory = turn.is_multiple_of(FACTORY_EVERY).then(crate::adlx::at_factory).flatten();
                if turn == 0 && reading.is_none() && factory.is_none() {
                    // No contesta: no lo hará después.
                    return;
                }
                let now = crate::host::now_us();
                let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
                state.note(now, reading);
                if let Some(factory) = factory
                    && state.factory.replace((now, factory)).map(|(_, was)| was) != Some(factory)
                {
                    tracing::info!("graphics card: {}", settings(factory));
                }
                drop(state);
                std::thread::sleep(EVERY);
            }
        });
        if let Err(error) = made {
            tracing::warn!(%error, "graphics card: no thread to note its state");
        }
    });
}

/// Para el registro de un fallo; no espera a nadie.
pub(crate) fn before_failure() -> String {
    match crate::host::try_lock_for_report(&STATE) {
        Some(state) => state.text(crate::host::now_us()),
        None => "state held by another thread".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_report_says_the_settings_and_the_last_readings_only() {
        let mut state = State { readings: VecDeque::new(), factory: None };
        assert_eq!(state.text(0), "settings not known");
        for second in 0..20u64 {
            let reading = Reading { usage: Some(97.0), clock_mhz: Some(3000 + second as u32), watts: Some(165.4), celsius: None };
            state.note(second * 1_000_000, Some(reading));
        }
        state.note(20_000_000, None);
        state.factory = Some((8_000_000, false));
        let text = state.text(20_500_000);
        assert!(text.starts_with("settings changed from the factory's"), "{text}");
        assert!(text.contains("(seen 12 s before)"), "{text}");
        assert!(text.ends_with("; 1.5 s before: 97% busy, 3019 MHz, 165 W"), "{text}");
        assert_eq!(text.matches("MHz").count(), KEPT);
        state.factory = Some((8_000_000, true));
        assert!(state.text(20_500_000).starts_with("factory settings"));
    }
}
