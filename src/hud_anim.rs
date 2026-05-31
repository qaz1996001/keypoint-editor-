#![allow(dead_code)]

/// Pure time-based animation helpers for the HUD skin.
///
/// All functions are deterministic pure functions of `time` (seconds as `f64`).
/// No egui types — safe to call from any thread or test without a context.
///
/// Timing sources (matched from `ref/keypoint-editor/css/app.css`):
/// - `scanline`  : 4.5 s, `cubic-bezier(.45, 0, .55, 1)` (symmetric S-curve),
///                 position sweeps `translateY(-120% … +120%)`, opacity fades
///                 at 0 % (0–8 %) and at the tail (92–100 %).
/// - `spin-slow` : 6.0 s, linear.
/// - `recblink`  : 1.3 s, `steps(1)` — step at 50 % (first half = 1.0, second = 0.2).
/// - `flash`     : 0.5 s, `ease-out` — one-shot ring expansion [0, 1].

// ── Cubic-bezier helper ────────────────────────────────────────────────────
//
// CSS `cubic-bezier(P1x, P1y, P2x, P2y)` defines a Bézier curve where
// P0 = (0,0) and P3 = (1,1).  We need the *output* y for a given input
// *progress* x.  Because x(t) is monotone for the scanline easing we can
// use Newton's method on x(t) to find t, then evaluate y(t).
//
// P1 = (0.45, 0.0), P2 = (0.55, 1.0)  →  symmetric ease-in-out S-curve.

const CB_P1X: f64 = 0.45;
const CB_P1Y: f64 = 0.0;
const CB_P2X: f64 = 0.55;
const CB_P2Y: f64 = 1.0;

/// Evaluate the x component of the cubic Bézier at parameter `t` ∈ [0,1].
#[inline]
fn cb_x(t: f64) -> f64 {
    let mt = 1.0 - t;
    3.0 * mt * mt * t * CB_P1X + 3.0 * mt * t * t * CB_P2X + t * t * t
}

/// Derivative dx/dt of the cubic Bézier at `t`.
#[inline]
fn cb_dx(t: f64) -> f64 {
    let mt = 1.0 - t;
    3.0 * (mt * mt * CB_P1X + 2.0 * mt * t * (CB_P2X - CB_P1X) + t * t * (1.0 - CB_P2X))
}

/// Evaluate the y component of the cubic Bézier at parameter `t` ∈ [0,1].
#[inline]
fn cb_y(t: f64) -> f64 {
    let mt = 1.0 - t;
    3.0 * mt * mt * t * CB_P1Y + 3.0 * mt * t * t * CB_P2Y + t * t * t
}

/// Given a CSS-progress value `x` ∈ [0, 1], return the eased output y ∈ [0, 1].
///
/// Uses 8 Newton iterations; converges to < 1 ULP for this S-curve.
fn cubic_bezier_ease(x: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    // Initial guess: t ≈ x (good for symmetric curves)
    let mut t = x;
    for _ in 0..8 {
        let err = cb_x(t) - x;
        let deriv = cb_dx(t);
        if deriv.abs() < 1e-14 {
            break;
        }
        t -= err / deriv;
        t = t.clamp(0.0, 1.0);
    }
    cb_y(t)
}

// ── Public API ─────────────────────────────────────────────────────────────

/// Scanline vertical offset as a fraction of viewport height.
///
/// Returns a value in `[-1.2, 1.2]` that completes one sweep every **4.5 s**.
///
/// Shape: `cubic-bezier(.45, 0, .55, 1)` applied to the linear progress,
/// matching the CSS `@keyframes scanline` declaration.  The scanline starts
/// at the top of the viewport (`-1.2`) and exits at the bottom (`+1.2`).
pub fn scanline_offset(time: f64) -> f32 {
    let progress = (time % 4.5) / 4.5; // 0..1 within current cycle
    let eased = cubic_bezier_ease(progress);
    // Map eased [0, 1] → [-1.2, +1.2]
    (eased * 2.4 - 1.2) as f32
}

/// Scanline opacity at the current time.
///
/// Returns a value in `[0.0, 0.55]`, mirroring the CSS opacity keyframes:
/// - 0 % → 0.0
/// - 8 % → 0.55  (fade-in completes at 8 % of the 4.5 s cycle = 0.36 s)
/// - 92 % → 0.55 (fade-out begins at 92 % = 4.14 s)
/// - 100 % → 0.0
pub fn scanline_alpha(time: f64) -> f32 {
    let progress = ((time % 4.5) / 4.5) as f32; // 0..1 within cycle
    let alpha = if progress < 0.08 {
        // Fade in: 0 % → 8 %
        progress / 0.08
    } else if progress > 0.92 {
        // Fade out: 92 % → 100 %
        (1.0 - progress) / 0.08
    } else {
        // Fully visible
        1.0
    };
    (alpha * 0.55).clamp(0.0, 0.55)
}

/// Reticle rotation angle in radians.
///
/// Completes one full rotation (`2π`) every **6 s**, advancing linearly.
/// Returned value is wrapped to `[0, 2π)` so callers can pass it directly
/// to a rotation function.
pub fn reticle_angle(time: f64) -> f32 {
    let period = 6.0_f64;
    let frac = (time % period) / period;
    (frac * std::f64::consts::TAU) as f32
}

/// Badge blink opacity.
///
/// Matches CSS `@keyframes recblink { 50% { opacity: .2; } }` with
/// `animation: recblink 1.3s steps(1) infinite`.
///
/// `steps(1)` with a keyframe at 50 % produces a **two-state** waveform:
/// - First half of the 1.3 s period → `1.0`
/// - Second half                    → `0.2`
pub fn blink_alpha(time: f64) -> f32 {
    let period = 1.3_f64;
    let phase = (time % period) / period; // 0..1
    if phase < 0.5 { 1.0 } else { 0.2 }
}

/// One-shot pulse animation (matches `@keyframes flash`, duration **0.5 s**).
///
/// Returns `Some(t)` where `t ∈ [0.0, 1.0]` for `dur` seconds after `start`;
/// `t = 0.0` at `start`, `t = 1.0` at `start + dur`.  Returns `None` once
/// `time >= start + dur`.
///
/// The caller maps `t` to ring radius / alpha; `0` = fully contracted /
/// opaque, `1` = fully expanded / transparent — matching the CSS `flash`
/// keyframe that expands `box-shadow` spread from 0 → 14 px while fading
/// alpha from 0.7 → 0.
pub fn pulse(time: f64, start: f64, dur: f64) -> Option<f32> {
    let elapsed = time - start;
    if elapsed < 0.0 || elapsed >= dur {
        return None;
    }
    // Linear progress [0, 1); ease-out is handled by the caller or the draw
    // layer (matching CSS `ease-out` via a simple quadratic deceleration would
    // also be acceptable, but the contract asks only for [0,1] range).
    Some((elapsed / dur) as f32)
}

// ── Tests ──────────────────────────────────────────────────────────────────
#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;

    // ── cubic_bezier_ease helper ──────────────────────────────────────────

    #[test]
    fn cb_ease_boundary_values() {
        assert_eq!(cubic_bezier_ease(0.0), 0.0);
        assert_eq!(cubic_bezier_ease(1.0), 1.0);
    }

    #[test]
    fn cb_ease_symmetric_at_midpoint() {
        // Symmetric S-curve: f(0.5) == 0.5
        let mid = cubic_bezier_ease(0.5);
        assert!((mid - 0.5).abs() < 1e-9, "mid = {mid}");
    }

    #[test]
    fn cb_ease_monotone() {
        // Output must increase monotonically as input increases
        let steps = 100;
        let mut prev = -1.0_f64;
        for i in 0..=steps {
            let x = i as f64 / steps as f64;
            let y = cubic_bezier_ease(x);
            assert!(y >= prev, "not monotone at x={x}: y={y} < prev={prev}");
            prev = y;
        }
    }

    // ── scanline_offset ───────────────────────────────────────────────────

    #[test]
    fn scanline_offset_range() {
        // Must stay in [-1.2, 1.2] for all t
        for i in 0..1000 {
            let t = i as f64 * 0.0045; // samples over multiple cycles
            let v = scanline_offset(t);
            assert!(
                (-1.2..=1.2).contains(&v),
                "scanline_offset({t}) = {v} out of range"
            );
        }
    }

    #[test]
    fn scanline_offset_at_t0() {
        // At cycle start the scanline is at the top: -1.2
        let v = scanline_offset(0.0);
        assert!(
            (v - (-1.2_f32)).abs() < 1e-5,
            "at t=0 expected -1.2, got {v}"
        );
    }

    #[test]
    fn scanline_offset_at_half_cycle() {
        // At mid-cycle (2.25 s) the S-curve eases through the centre: ≈ 0.0
        let v = scanline_offset(2.25);
        assert!(v.abs() < 0.05, "at t=2.25 s expected ≈0.0, got {v}");
    }

    #[test]
    fn scanline_offset_near_cycle_end() {
        // Very close to the end of a cycle: approaching +1.2
        let v = scanline_offset(4.5 * 0.999);
        assert!(v > 1.1, "near end of cycle expected > 1.1, got {v}");
    }

    #[test]
    fn scanline_offset_periodic() {
        // f(t) == f(t + 4.5) for arbitrary t
        let t = 3.7_f64;
        let a = scanline_offset(t);
        let b = scanline_offset(t + 4.5);
        assert!(
            (a - b).abs() < 1e-4,
            "not periodic: f({t})={a} f({t}+4.5)={b}"
        );
    }

    #[test]
    fn scanline_offset_monotone_within_cycle() {
        // Within one 4.5 s period the scanline moves only downward (offset increases).
        // We test [0, 4.5) — excluding the wrap point at exactly 4.5 s where
        // the next cycle begins and the offset resets to -1.2.
        let steps = 200;
        let mut prev = f32::NEG_INFINITY;
        for i in 0..steps {
            // Use i..steps (exclusive) so t stays strictly inside one cycle
            let t = i as f64 / steps as f64 * 4.5;
            let v = scanline_offset(t);
            assert!(
                v >= prev - 1e-4,
                "not monotone at t={t}: v={v} < prev={prev}"
            );
            prev = v;
        }
    }

    // ── scanline_alpha ────────────────────────────────────────────────────

    #[test]
    fn scanline_alpha_range() {
        for i in 0..1000 {
            let t = i as f64 * 0.0045;
            let a = scanline_alpha(t);
            assert!(
                (0.0..=0.55).contains(&a),
                "scanline_alpha({t}) = {a} out of [0, 0.55]"
            );
        }
    }

    #[test]
    fn scanline_alpha_at_t0() {
        // Cycle start: opacity 0
        assert_eq!(scanline_alpha(0.0), 0.0);
    }

    #[test]
    fn scanline_alpha_peak_at_mid() {
        // Between 8 % and 92 % of the 4.5 s cycle: opacity == 0.55
        let mid = scanline_alpha(2.25); // 50 % = 2.25 s
        assert!((mid - 0.55).abs() < 1e-5, "mid alpha = {mid}");
    }

    #[test]
    fn scanline_alpha_at_8pct() {
        // At exactly 8 % of cycle (0.36 s) alpha reaches 0.55
        let v = scanline_alpha(0.36);
        assert!((v - 0.55).abs() < 1e-5, "at 8% expected 0.55, got {v}");
    }

    #[test]
    fn scanline_alpha_at_92pct() {
        // At exactly 92 % of cycle (4.14 s) alpha is still 0.55
        let v = scanline_alpha(4.14);
        assert!((v - 0.55).abs() < 1e-5, "at 92% expected 0.55, got {v}");
    }

    #[test]
    fn scanline_alpha_near_end() {
        // Very close to end of cycle: alpha approaches 0
        let v = scanline_alpha(4.5 * 0.999);
        assert!(v < 0.05, "near end of cycle expected ≈0, got {v}");
    }

    #[test]
    fn scanline_alpha_periodic() {
        let t = 1.2_f64;
        let a = scanline_alpha(t);
        let b = scanline_alpha(t + 4.5);
        assert!((a - b).abs() < 1e-5, "alpha not periodic");
    }

    // ── reticle_angle ─────────────────────────────────────────────────────

    #[test]
    fn reticle_angle_range() {
        for i in 0..1000 {
            let t = i as f64 * 0.006;
            let a = reticle_angle(t);
            assert!(
                (0.0..TAU).contains(&a),
                "reticle_angle({t}) = {a} out of [0, 2π)"
            );
        }
    }

    #[test]
    fn reticle_angle_at_t0() {
        assert_eq!(reticle_angle(0.0), 0.0);
    }

    #[test]
    fn reticle_angle_at_half_period() {
        // At 3 s (half of 6 s period): π radians
        let v = reticle_angle(3.0);
        assert!(
            (v - std::f32::consts::PI).abs() < 1e-5,
            "at 3 s expected π, got {v}"
        );
    }

    #[test]
    fn reticle_angle_at_full_period() {
        // At exactly one period: angle wraps back to 0
        let v = reticle_angle(6.0);
        assert!(v.abs() < 1e-5, "at 6 s expected 0.0, got {v}");
    }

    #[test]
    fn reticle_angle_linear_within_cycle() {
        // Angle increments linearly; equal steps in time → equal steps in angle
        let dt = 0.1_f64;
        let a0 = reticle_angle(1.0);
        let a1 = reticle_angle(1.0 + dt);
        let a2 = reticle_angle(1.0 + 2.0 * dt);
        let step1 = a1 - a0;
        let step2 = a2 - a1;
        assert!(
            (step1 - step2).abs() < 1e-5,
            "not linear: step1={step1} step2={step2}"
        );
    }

    #[test]
    fn reticle_angle_periodic() {
        let t = 2.3_f64;
        let a = reticle_angle(t);
        let b = reticle_angle(t + 6.0);
        assert!((a - b).abs() < 1e-5, "not periodic");
    }

    #[test]
    fn reticle_angle_full_rotation_in_6s() {
        // Integrated angle over one period == 2π
        let a_start = reticle_angle(0.0);
        let a_end_before = reticle_angle(6.0 - 1e-6);
        // The angle just before a full period should be near 2π
        assert!(
            a_end_before > TAU - 0.01,
            "full period angle {a_end_before} is not near 2π"
        );
        assert_eq!(a_start, 0.0);
    }

    // ── blink_alpha ───────────────────────────────────────────────────────

    #[test]
    fn blink_alpha_first_half_is_one() {
        // 0 % – 49.9 % of 1.3 s period → 1.0
        for i in 0..25 {
            let t = i as f64 * 0.026; // 0.0 .. 0.65 s  (< 0.65 = half of 1.3)
            let v = blink_alpha(t);
            assert_eq!(v, 1.0, "at t={t} expected 1.0, got {v}");
        }
    }

    #[test]
    fn blink_alpha_second_half_is_point2() {
        // 50 % – 100 % of 1.3 s period → 0.2
        for i in 0..25 {
            let t = 0.65 + i as f64 * 0.026; // 0.65 .. 1.3 s
            let v = blink_alpha(t);
            assert_eq!(v, 0.2, "at t={t} expected 0.2, got {v}");
        }
    }

    #[test]
    fn blink_alpha_at_exact_half() {
        // Exactly at 50 % transition: steps(1) steps *at* the keyframe → second-half value
        let v = blink_alpha(0.65);
        assert_eq!(v, 0.2, "at exact half expected 0.2, got {v}");
    }

    #[test]
    fn blink_alpha_periodic() {
        // blink_alpha(t) == blink_alpha(t + 1.3) for all t
        for i in 0..20 {
            let t = i as f64 * 0.1;
            let a = blink_alpha(t);
            let b = blink_alpha(t + 1.3);
            assert!((a - b).abs() < 1e-5, "not periodic at t={t}");
        }
    }

    #[test]
    fn blink_alpha_only_two_values() {
        // The function must only ever return 1.0 or 0.2
        for i in 0..500 {
            let t = i as f64 * 0.005;
            let v = blink_alpha(t);
            assert!(v == 1.0 || v == 0.2, "unexpected value {v} at t={t}");
        }
    }

    // ── pulse ─────────────────────────────────────────────────────────────

    #[test]
    fn pulse_returns_none_before_start() {
        assert_eq!(pulse(0.0, 1.0, 0.5), None);
        assert_eq!(pulse(0.99, 1.0, 0.5), None);
    }

    #[test]
    fn pulse_returns_none_after_dur() {
        assert_eq!(pulse(1.5, 1.0, 0.5), None);
        assert_eq!(pulse(2.0, 1.0, 0.5), None);
        assert_eq!(pulse(100.0, 1.0, 0.5), None);
    }

    #[test]
    fn pulse_returns_zero_at_start() {
        let v = pulse(1.0, 1.0, 0.5).expect("should be Some at start");
        assert!((v - 0.0).abs() < 1e-6, "expected 0.0 at start, got {v}");
    }

    #[test]
    fn pulse_returns_near_one_just_before_end() {
        // Just before expiry: t ≈ 1.0
        let v = pulse(1.499, 1.0, 0.5).expect("should be Some before end");
        assert!(v > 0.99, "expected near 1.0, got {v}");
    }

    #[test]
    fn pulse_range() {
        // For any time within [start, start+dur), value ∈ [0, 1]
        let start = 5.0_f64;
        let dur = 0.5_f64;
        for i in 0..50 {
            let t = start + i as f64 * (dur / 50.0);
            if let Some(v) = pulse(t, start, dur) {
                assert!(
                    (0.0..=1.0).contains(&v),
                    "pulse at t={t} returned {v} out of [0,1]"
                );
            }
        }
    }

    #[test]
    fn pulse_monotone_increasing() {
        // Progress increases monotonically over the animation window
        let start = 2.0_f64;
        let dur = 0.5_f64;
        let mut prev = -1.0_f32;
        for i in 0..50 {
            let t = start + i as f64 * (dur / 50.0);
            let v = pulse(t, start, dur).unwrap_or(1.0);
            assert!(v >= prev - 1e-5, "pulse not monotone at t={t}");
            prev = v;
        }
    }

    #[test]
    fn pulse_at_midpoint() {
        // At start + dur/2: progress == 0.5
        let v = pulse(1.25, 1.0, 0.5).expect("should be Some at midpoint");
        assert!((v - 0.5).abs() < 1e-5, "midpoint expected 0.5, got {v}");
    }

    #[test]
    fn pulse_different_durations() {
        // Works with css flash default 0.5s and with arbitrary durations
        let v_short = pulse(1.1, 1.0, 0.5);
        assert!(v_short.is_some());
        let v_long = pulse(3.0, 1.0, 5.0);
        assert!(v_long.is_some());
        assert_eq!(pulse(6.0, 1.0, 0.5), None);
    }

    #[test]
    fn pulse_exactly_at_expiry_returns_none() {
        // At exactly start + dur: animation is over
        assert_eq!(pulse(1.5, 1.0, 0.5), None);
    }

    #[test]
    fn pulse_zero_dur_always_none() {
        // Duration of 0 → immediately elapsed → always None
        assert_eq!(pulse(1.0, 1.0, 0.0), None);
        assert_eq!(pulse(1.0001, 1.0, 0.0), None);
    }
}
