//! Synthesized alert sounds (no audio files to ship, tiny CPU cost).
use std::cell::RefCell;
use web_sys::{AudioContext, OscillatorType as O};

pub const SOUNDS: [&str; 5] = ["chime", "pop", "bell", "coin", "none"];
thread_local!(static CTX: RefCell<Option<AudioContext>> = const { RefCell::new(None) });

pub fn play(sound: &str, volume: f64) {
    if sound == "none" || volume <= 0.0 {
        return;
    }
    let notes: &[(f32, f64, O)] = match sound {
        "pop" => &[(620.0, 0.0, O::Triangle)],
        "bell" => &[(1046.0, 0.0, O::Sine), (1568.0, 0.0, O::Sine), (784.0, 0.16, O::Sine)],
        "coin" => &[(988.0, 0.0, O::Square), (1319.0, 0.08, O::Square)],
        _ => &[(880.0, 0.0, O::Sine), (1320.0, 0.09, O::Sine)],
    };
    CTX.with_borrow_mut(|c| {
        if c.is_none() {
            *c = AudioContext::new().ok();
        }
        for n in notes {
            let _ = c.as_ref().map(|c| note(c, *n, volume));
        }
    });
}
fn note(c: &AudioContext, (freq, delay, kind): (f32, f64, O), volume: f64) -> Result<(), web_sys::wasm_bindgen::JsValue> {
    let (o, g, t) = (c.create_oscillator()?, c.create_gain()?, c.current_time() + delay);
    o.set_type(kind);
    o.frequency().set_value(freq);
    let peak = 0.25 * volume * if kind == O::Square { 0.35 } else { 1.0 };
    g.gain().set_value_at_time(0.0001, t)?;
    g.gain().exponential_ramp_to_value_at_time(peak as f32, t + 0.01)?;
    g.gain().exponential_ramp_to_value_at_time(0.0001, t + 0.45)?;
    o.connect_with_audio_node(&g)?.connect_with_audio_node(&c.destination())?;
    o.start_with_when(t)?;
    o.stop_with_when(t + 0.5)
}
