#![allow(dead_code)]

/// Pure time-based animation helpers for the HUD skin.
///
/// All functions are deterministic pure functions of `time` (seconds as `f64`).
/// No egui types — safe to call from any thread or test without a context.
///
/// Phase-0 stubs — M5 fills in the math.

/// Scanline vertical offset as a fraction of viewport height.
///
/// Returns a value in `[-1.2, 1.2]` that completes one sweep every 4.5 seconds.
pub fn scanline_offset(time: f64) -> f32 { todo!() }

/// Scanline opacity at the current time.
///
/// Returns a value in `[0.0, 0.55]`, peaking at mid-sweep and approaching zero
/// at the top and bottom edges.
pub fn scanline_alpha(time: f64) -> f32 { todo!() }

/// Reticle rotation angle in radians.
///
/// Completes one full rotation (`2π`) every 6 seconds, advancing linearly.
pub fn reticle_angle(time: f64) -> f32 { todo!() }

/// Badge blink opacity.
///
/// Returns `1.0` for most of a 1.3-second cycle and drops to `0.2` briefly.
pub fn blink_alpha(time: f64) -> f32 { todo!() }

/// One-shot pulse animation.
///
/// Returns `Some(t)` where `t ∈ [0.0, 1.0]` for `dur` seconds after `start`,
/// then `None`. Useful for feedback highlights on button press.
pub fn pulse(time: f64, start: f64, dur: f64) -> Option<f32> { todo!() }
