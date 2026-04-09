/// CVA/HTA angle computation for neck posture analysis (CM03 paper definitions).
///
/// CVA (Craniovertebral Angle): ear→C7 line vs C7 horizontal. abs() removes facing direction.
///   Always in [0°, 90°]. Lower CVA = more forward head posture.
///
/// HTA (Head Tilt Angle): eye-ear line vs vertical through ear. Only needs eye+ear.
///   Always in [0°, 180°]. Measures head tilt relative to vertical.

/// Compute CVA from ear and C7 coordinates (CM03 definition).
/// Uses abs() on both dx/dy to remove facing direction dependency.
/// Returns degrees in [0, 90], rounded to 2 decimal places.
pub fn compute_cva(ear_x: f64, ear_y: f64, c7_x: f64, c7_y: f64) -> f64 {
    let dx = (ear_x - c7_x).abs();
    let dy = (c7_y - ear_y).abs();
    if dx == 0.0 && dy == 0.0 {
        return 0.0;
    }
    (dy.atan2(dx).to_degrees() * 100.0).round() / 100.0
}

/// Compute HTA from eye and ear coordinates (CM03 definition).
/// HTA = angle between eye-ear line and vertical through ear.
/// Only needs eye + ear; c7 parameters are accepted for API compatibility but ignored.
/// Returns degrees in [0, 180], rounded to 2 decimal places, or None if eye==ear.
pub fn compute_hta(
    eye_x: f64,
    eye_y: f64,
    ear_x: f64,
    ear_y: f64,
    _c7_x: f64,
    _c7_y: f64,
) -> Option<f64> {
    let dx = eye_x - ear_x;
    let dy = eye_y - ear_y;
    let dist = (dx * dx + dy * dy).sqrt();
    if dist == 0.0 {
        return None;
    }
    // -dy / dist: cosine of angle between eye-ear vector and upward vertical (0, -1)
    let cos_angle = (-dy / dist).clamp(-1.0, 1.0);
    let angle = cos_angle.acos().to_degrees();
    Some((angle * 100.0).round() / 100.0)
}

/// Compute FHD (Forehead-Horizontal Distance) between ear and C7.
/// Returns the absolute horizontal pixel distance, rounded to 1 decimal place.
pub fn compute_fhd(ear_x: f64, _ear_y: f64, c7_x: f64, _c7_y: f64) -> f64 {
    ((ear_x - c7_x).abs() * 10.0).round() / 10.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx_eq(a: f64, b: f64) -> bool {
        (a - b).abs() < 0.01
    }

    // ── CVA tests (abs-based, always [0, 90]) ──

    #[test]
    fn test_cva_normal() {
        // ear at (100, 100), c7 at (80, 200) — c7 below-left
        // abs(dx)=20, abs(dy)=100 → atan2(100, 20) ≈ 78.69°
        let cva = compute_cva(100.0, 100.0, 80.0, 200.0);
        assert!(approx_eq(cva, 78.69), "got {cva}");
    }

    #[test]
    fn test_cva_directly_below() {
        let cva = compute_cva(100.0, 100.0, 100.0, 200.0);
        assert!(approx_eq(cva, 90.0), "got {cva}");
    }

    #[test]
    fn test_cva_directly_right() {
        // horizontal: abs(dx)=50, abs(dy)=0 → 0°
        let cva = compute_cva(100.0, 100.0, 50.0, 100.0);
        assert!(approx_eq(cva, 0.0), "got {cva}");
    }

    #[test]
    fn test_cva_above() {
        // c7 above ear — with abs(), still 90° (not -90°)
        let cva = compute_cva(100.0, 200.0, 100.0, 100.0);
        assert!(approx_eq(cva, 90.0), "got {cva}");
    }

    #[test]
    fn test_cva_zero() {
        // ear == c7 → 0°
        let cva = compute_cva(100.0, 100.0, 100.0, 100.0);
        assert!(approx_eq(cva, 0.0), "got {cva}");
    }

    // ── HTA tests (eye-ear vs vertical, always [0, 180]) ──

    #[test]
    fn test_hta_eye_directly_above() {
        // eye directly above ear → angle to vertical = 0°
        // eye=(100,0), ear=(100,100): dx=0, dy=-100, -dy/dist = 100/100 = 1 → acos(1) = 0°
        let hta = compute_hta(100.0, 0.0, 100.0, 100.0, 0.0, 0.0);
        assert!(hta.is_some());
        assert!(approx_eq(hta.unwrap(), 0.0), "got {:?}", hta);
    }

    #[test]
    fn test_hta_eye_horizontal() {
        // eye to the right of ear, same height → angle to vertical = 90°
        // eye=(200,100), ear=(100,100): dx=100, dy=0, -dy/dist = 0 → acos(0) = 90°
        let hta = compute_hta(200.0, 100.0, 100.0, 100.0, 0.0, 0.0);
        assert!(hta.is_some());
        assert!(approx_eq(hta.unwrap(), 90.0), "got {:?}", hta);
    }

    #[test]
    fn test_hta_eye_below() {
        // eye directly below ear → angle to vertical = 180°
        // eye=(100,200), ear=(100,100): dx=0, dy=100, -dy/dist = -1 → acos(-1) = 180°
        let hta = compute_hta(100.0, 200.0, 100.0, 100.0, 0.0, 0.0);
        assert!(hta.is_some());
        assert!(approx_eq(hta.unwrap(), 180.0), "got {:?}", hta);
    }

    #[test]
    fn test_hta_typical_posture() {
        // eye forward-above ear: eye=(150, 80), ear=(100, 100)
        // dx=50, dy=-20, dist=sqrt(2500+400)=53.85
        // -dy/dist = 20/53.85 = 0.3714 → acos(0.3714) ≈ 68.20°
        let hta = compute_hta(150.0, 80.0, 100.0, 100.0, 0.0, 0.0);
        assert!(hta.is_some());
        assert!(approx_eq(hta.unwrap(), 68.20), "got {:?}", hta);
    }

    #[test]
    fn test_hta_zero_vector() {
        // eye == ear → None
        let hta = compute_hta(100.0, 100.0, 100.0, 100.0, 0.0, 0.0);
        assert!(hta.is_none());
    }

    // ── FHD tests ──

    #[test]
    fn test_fhd_normal() {
        // ear at x=150, c7 at x=120 → |150-120| = 30.0
        let fhd = compute_fhd(150.0, 250.0, 120.0, 350.0);
        assert!(approx_eq(fhd, 30.0), "got {fhd}");
    }

    #[test]
    fn test_fhd_zero() {
        // Same x → 0
        let fhd = compute_fhd(100.0, 100.0, 100.0, 200.0);
        assert!(approx_eq(fhd, 0.0), "got {fhd}");
    }

    #[test]
    fn test_fhd_rounding() {
        // |100.0 - 83.3| = 16.7
        let fhd = compute_fhd(100.0, 0.0, 83.3, 0.0);
        assert!(approx_eq(fhd, 16.7), "got {fhd}");
    }
}
