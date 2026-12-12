//! Pure animation math: exponential approach and easing curves.
//!
//! Extracted from `ui/mod.rs` so the frame-stepping logic is testable
//! headlessly; `PatcherView::step_animations` only feeds wall-clock
//! deltas in and schedules frames while values still move.

/// Move `current` toward `target` with exponential damping:
/// `current + (target-current) * (1 - exp(-rate*dt))`, snapping
/// exactly to `target` within `snap`. Returns the new value and
/// whether it is still animating (not yet snapped).
pub(super) fn approach(current: f32, target: f32, rate: f32, snap: f32, dt: f32) -> (f32, bool) {
    let diff = target - current;
    if diff.abs() <= snap {
        (target, false)
    } else {
        let k = 1.0 - (-rate * dt).exp();
        (current + diff * k, true)
    }
}

/// Cubic ease-out: fast start, gentle landing.
pub(super) fn ease_out_cubic(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

/// Cubic ease-in-out: slow at both ends.
pub(super) fn ease_in_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}

/// Smoothstep (3t² − 2t³), clamped.
pub(super) fn smoothstep(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approach_snaps_within_snap_distance() {
        assert_eq!(approach(0.999, 1.0, 13.0, 0.004, 0.016), (1.0, false));
        assert_eq!(approach(0.0, 0.0, 13.0, 0.004, 0.016), (0.0, false));
    }

    #[test]
    fn approach_moves_toward_target_without_overshooting() {
        let (next, animating) = approach(0.0, 1.0, 9.0, 0.002, 1.0 / 60.0);
        assert!(animating);
        assert!(next > 0.0 && next < 1.0, "next={next}");

        // Long enough steps converge to the target.
        let mut value = 0.0;
        for _ in 0..10_000 {
            let (v, done) = approach(value, 1.0, 9.0, 0.002, 1.0 / 60.0);
            value = v;
            if !done {
                break;
            }
        }
        assert_eq!(value, 1.0);
    }

    #[test]
    fn approach_with_zero_dt_does_not_move() {
        let (next, animating) = approach(0.25, 1.0, 9.0, 0.002, 0.0);
        assert_eq!(next, 0.25);
        assert!(animating);
    }

    #[test]
    fn easings_hit_endpoints_and_clamp() {
        for ease in [ease_out_cubic, ease_in_out_cubic, smoothstep] {
            assert!(ease(0.0).abs() < 1e-6);
            assert!((ease(1.0) - 1.0).abs() < 1e-6);
            // Out-of-range inputs clamp to the same endpoints.
            assert!(ease(-2.0).abs() < 1e-6);
            assert!((ease(3.0) - 1.0).abs() < 1e-6);
            // Monotonic non-decreasing across the domain.
            let mut prev = ease(0.0);
            for i in 1..=20 {
                let v = ease(i as f32 / 20.0);
                assert!(v + 1e-6 >= prev, "not monotonic at {i}");
                prev = v;
            }
        }
        // Midpoints: ease-in-out and smoothstep pass through 0.5.
        assert!((ease_in_out_cubic(0.5) - 0.5).abs() < 1e-6);
        assert!((smoothstep(0.5) - 0.5).abs() < 1e-6);
    }
}
