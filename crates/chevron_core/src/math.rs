use glam::Vec2;
use rand::RngExt;

/// Uniform random offset within a circle of radius `force * scatter_per_force`.
/// Uses sqrt-radius sampling for uniform circular distribution.
pub fn scatter_offset(force: f32, scatter_per_force: f32, rng: &mut impl rand::Rng) -> Vec2 {
    let radius = force * scatter_per_force;
    if radius <= 0.0 {
        return Vec2::ZERO;
    }
    let angle = rng.random::<f32>() * std::f32::consts::TAU;
    let r = rng.random::<f32>().sqrt() * radius;
    Vec2::new(r * angle.cos(), r * angle.sin())
}

/// Remaining force after traveling `distance_traveled`.
/// Formula: initial_force / sqrt(1.0 + distance_traveled * decay_rate)
/// Always positive for positive inputs -- no clamping needed.
pub fn force_decay(initial_force: f32, distance_traveled: f32, decay_rate: f32) -> f32 {
    initial_force / (1.0 + distance_traveled * decay_rate).sqrt()
}

/// Minimum distance between two line segments.
/// Returns (t_a, t_b, distance) where t_a and t_b are parametric positions [0,1].
/// Handles degenerate cases: parallel, zero-length (point), collinear.
pub fn closest_point_of_approach(seg_a: (Vec2, Vec2), seg_b: (Vec2, Vec2)) -> (f32, f32, f32) {
    let (p, q) = seg_a;
    let (r, s) = seg_b;

    let d1 = q - p; // direction of segment A
    let d2 = s - r; // direction of segment B
    let r_vec = p - r; // vector from B start to A start

    let a = d1.dot(d1); // squared length of A
    let e = d2.dot(d2); // squared length of B
    let f = d2.dot(r_vec);

    const EPSILON: f32 = 1e-7;

    // Both segments degenerate to points
    if a <= EPSILON && e <= EPSILON {
        let dist = (p - r).length();
        return (0.0, 0.0, dist);
    }

    // Segment A degenerates to a point
    if a <= EPSILON {
        let t_b = (f / e).clamp(0.0, 1.0);
        let closest_on_b = r + d2 * t_b;
        let dist = (p - closest_on_b).length();
        return (0.0, t_b, dist);
    }

    let c = d1.dot(r_vec);

    // Segment B degenerates to a point
    if e <= EPSILON {
        let t_a = (-c / a).clamp(0.0, 1.0);
        let closest_on_a = p + d1 * t_a;
        let dist = (closest_on_a - r).length();
        return (t_a, 0.0, dist);
    }

    // General case: both segments are non-degenerate
    let b = d1.dot(d2);
    let denom = a * e - b * b; // always >= 0

    // If segments are not parallel, compute closest point on infinite lines
    let mut t_a = if denom.abs() > EPSILON {
        ((b * f - c * e) / denom).clamp(0.0, 1.0)
    } else {
        // Parallel segments: pick midpoint of overlap or nearest endpoint
        0.0
    };

    // Compute t_b from t_a
    let mut t_b = (b * t_a + f) / e;

    // Clamp t_b and recompute t_a if needed
    if t_b < 0.0 {
        t_b = 0.0;
        t_a = (-c / a).clamp(0.0, 1.0);
    } else if t_b > 1.0 {
        t_b = 1.0;
        t_a = ((b - c) / a).clamp(0.0, 1.0);
    }

    let closest_a = p + d1 * t_a;
    let closest_b = r + d2 * t_b;
    let dist = (closest_a - closest_b).length();

    (t_a, t_b, dist)
}

/// Projected landing point before scatter. Pure geometry, no RNG.
/// `direction` is radians (0 = +x axis, pi/2 = +y axis).
pub fn intended_destination(
    position: Vec2,
    direction: f32,
    force: f32,
    distance_per_force: f32,
) -> Vec2 {
    let distance = force * distance_per_force;
    let offset = Vec2::new(direction.cos(), direction.sin()) * distance;
    position + offset
}

/// Clamp position to arena bounds [0, arena_width] x [0, arena_height].
pub fn clamp_to_arena(position: Vec2, arena_width: f32, arena_height: f32) -> Vec2 {
    Vec2::new(
        position.x.clamp(0.0, arena_width),
        position.y.clamp(0.0, arena_height),
    )
}

/// Alignment factor for damage calculation.
/// Returns how directly the attacker is moving toward the target at the collision point.
/// Formula: max(0.0, dot(normalize(attacker_end - attacker_start), normalize(target_point - attacker_point)))
/// Returns 0.0 if attacker is not moving (zero-length segment).
pub fn collision_alignment(
    attacker_start: Vec2,
    attacker_end: Vec2,
    attacker_point: Vec2,
    target_point: Vec2,
) -> f32 {
    let movement = attacker_end - attacker_start;
    if movement.length_squared() < 1e-10 {
        return 0.0;
    }
    let move_dir = movement.normalize();

    let to_target = target_point - attacker_point;
    if to_target.length_squared() < 1e-10 {
        return 1.0;
    }
    let target_dir = to_target.normalize();

    move_dir.dot(target_dir).max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::SeedableRng;
    use rand_chacha::ChaCha8Rng;

    const EPSILON: f32 = 1e-3;

    fn approx_eq(a: f32, b: f32, eps: f32) -> bool {
        (a - b).abs() < eps
    }

    // ---- force_decay tests ----

    #[test]
    fn force_decay_no_travel() {
        let result = force_decay(100.0, 0.0, 0.01);
        assert!(
            approx_eq(result, 100.0, EPSILON),
            "Expected 100.0, got {result}"
        );
    }

    #[test]
    fn force_decay_medium_distance() {
        // 100 / sqrt(1 + 100 * 0.01) = 100 / sqrt(2) = 70.710678...
        let result = force_decay(100.0, 100.0, 0.01);
        assert!(
            approx_eq(result, 70.711, EPSILON),
            "Expected ~70.711, got {result}"
        );
    }

    #[test]
    fn force_decay_long_distance() {
        // 100 / sqrt(1 + 1000 * 0.01) = 100 / sqrt(11) = 30.151134...
        let result = force_decay(100.0, 1000.0, 0.01);
        assert!(
            approx_eq(result, 30.151, EPSILON),
            "Expected ~30.151, got {result}"
        );
    }

    #[test]
    fn force_decay_always_positive() {
        for &dist in &[0.0, 1.0, 100.0, 10_000.0, 1_000_000.0] {
            let result = force_decay(100.0, dist, 0.01);
            assert!(
                result > 0.0,
                "force_decay should always be positive, got {result} at distance {dist}"
            );
        }
    }

    // ---- scatter_offset tests ----

    #[test]
    fn scatter_offset_deterministic() {
        let mut rng1 = ChaCha8Rng::seed_from_u64(42);
        let mut rng2 = ChaCha8Rng::seed_from_u64(42);

        let a = scatter_offset(50.0, 1.5, &mut rng1);
        let b = scatter_offset(50.0, 1.5, &mut rng2);
        assert_eq!(a, b, "Same seed should produce same scatter");
    }

    #[test]
    fn scatter_offset_within_radius() {
        let mut rng = ChaCha8Rng::seed_from_u64(123);
        let force = 80.0;
        let scatter_per_force = 1.5;
        let max_radius = force * scatter_per_force;

        for i in 0..10_000 {
            let offset = scatter_offset(force, scatter_per_force, &mut rng);
            let dist = offset.length();
            assert!(
                dist <= max_radius + 1e-4,
                "Sample {i} at distance {dist} exceeds max radius {max_radius}"
            );
        }
    }

    #[test]
    fn scatter_offset_zero_force() {
        let mut rng = ChaCha8Rng::seed_from_u64(99);
        let offset = scatter_offset(0.0, 1.5, &mut rng);
        assert_eq!(offset, Vec2::ZERO, "Zero force should produce zero offset");
    }

    // ---- closest_point_of_approach tests ----

    #[test]
    fn cpa_intersecting_segments() {
        // X-shaped intersection at (0.5, 0.5)
        let seg_a = (Vec2::new(0.0, 0.0), Vec2::new(1.0, 1.0));
        let seg_b = (Vec2::new(0.0, 1.0), Vec2::new(1.0, 0.0));

        let (t_a, t_b, dist) = closest_point_of_approach(seg_a, seg_b);
        assert!(
            dist < 1e-3,
            "Intersecting segments should have ~0 distance, got {dist}"
        );
        assert!(approx_eq(t_a, 0.5, 0.01), "t_a should be ~0.5, got {t_a}");
        assert!(approx_eq(t_b, 0.5, 0.01), "t_b should be ~0.5, got {t_b}");
    }

    #[test]
    fn cpa_parallel_segments() {
        // Two parallel horizontal segments, 10 units apart vertically
        let seg_a = (Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0));
        let seg_b = (Vec2::new(0.0, 10.0), Vec2::new(10.0, 10.0));

        let (_t_a, _t_b, dist) = closest_point_of_approach(seg_a, seg_b);
        assert!(
            approx_eq(dist, 10.0, 0.01),
            "Parallel segments 10 apart should have distance ~10, got {dist}"
        );
    }

    #[test]
    fn cpa_perpendicular_t_intersection() {
        // A horizontal segment and a vertical segment forming a T
        // Horizontal: (0,0) -> (10,0), Vertical: (5, -5) -> (5, 5)
        let seg_a = (Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0));
        let seg_b = (Vec2::new(5.0, -5.0), Vec2::new(5.0, 5.0));

        let (t_a, t_b, dist) = closest_point_of_approach(seg_a, seg_b);
        assert!(
            dist < 1e-3,
            "T-intersection should have ~0 distance, got {dist}"
        );
        assert!(approx_eq(t_a, 0.5, 0.01), "t_a should be ~0.5, got {t_a}");
        assert!(approx_eq(t_b, 0.5, 0.01), "t_b should be ~0.5, got {t_b}");
    }

    #[test]
    fn cpa_point_vs_segment() {
        // Zero-length segment (holding ship at (5,5)) vs segment from (0,0) to (10,0)
        let seg_a = (Vec2::new(5.0, 5.0), Vec2::new(5.0, 5.0));
        let seg_b = (Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0));

        let (t_a, t_b, dist) = closest_point_of_approach(seg_a, seg_b);
        assert_eq!(t_a, 0.0, "Point segment should have t_a=0");
        assert!(
            approx_eq(t_b, 0.5, 0.01),
            "Closest point on B should be midpoint, got {t_b}"
        );
        assert!(
            approx_eq(dist, 5.0, 0.01),
            "Distance should be ~5, got {dist}"
        );
    }

    #[test]
    fn cpa_near_miss() {
        // Two segments that pass near each other but don't cross
        // A: (0,0) -> (10,0), B: (5,2) -> (5,10)
        let seg_a = (Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0));
        let seg_b = (Vec2::new(5.0, 2.0), Vec2::new(5.0, 10.0));

        let (_t_a, _t_b, dist) = closest_point_of_approach(seg_a, seg_b);
        assert!(
            approx_eq(dist, 2.0, 0.01),
            "Near miss should have distance ~2, got {dist}"
        );
    }

    #[test]
    fn cpa_collinear_overlapping() {
        // Two collinear overlapping segments on the x-axis
        let seg_a = (Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0));
        let seg_b = (Vec2::new(5.0, 0.0), Vec2::new(15.0, 0.0));

        let (_t_a, _t_b, dist) = closest_point_of_approach(seg_a, seg_b);
        assert!(
            dist < 1e-3,
            "Collinear overlapping segments should have ~0 distance, got {dist}"
        );
    }

    // ---- clamp_to_arena tests ----

    #[test]
    fn clamp_inside_unchanged() {
        let pos = Vec2::new(500.0, 500.0);
        let result = clamp_to_arena(pos, 1000.0, 1000.0);
        assert_eq!(result, pos);
    }

    #[test]
    fn clamp_beyond_right() {
        let result = clamp_to_arena(Vec2::new(1200.0, 500.0), 1000.0, 1000.0);
        assert_eq!(result, Vec2::new(1000.0, 500.0));
    }

    #[test]
    fn clamp_beyond_left() {
        let result = clamp_to_arena(Vec2::new(-50.0, 500.0), 1000.0, 1000.0);
        assert_eq!(result, Vec2::new(0.0, 500.0));
    }

    #[test]
    fn clamp_beyond_top() {
        let result = clamp_to_arena(Vec2::new(500.0, 1100.0), 1000.0, 1000.0);
        assert_eq!(result, Vec2::new(500.0, 1000.0));
    }

    #[test]
    fn clamp_beyond_bottom() {
        let result = clamp_to_arena(Vec2::new(500.0, -10.0), 1000.0, 1000.0);
        assert_eq!(result, Vec2::new(500.0, 0.0));
    }

    #[test]
    fn clamp_at_boundary_unchanged() {
        let pos = Vec2::new(0.0, 1000.0);
        let result = clamp_to_arena(pos, 1000.0, 1000.0);
        assert_eq!(result, pos);
    }

    #[test]
    fn clamp_beyond_corner() {
        let result = clamp_to_arena(Vec2::new(-10.0, 1200.0), 1000.0, 1000.0);
        assert_eq!(result, Vec2::new(0.0, 1000.0));
    }

    // ---- intended_destination tests ----

    #[test]
    fn intended_destination_east() {
        let result = intended_destination(Vec2::new(100.0, 200.0), 0.0, 50.0, 5.0);
        assert!(
            approx_eq(result.x, 350.0, 0.01),
            "x should be 350, got {}",
            result.x
        );
        assert!(
            approx_eq(result.y, 200.0, 0.01),
            "y should be 200, got {}",
            result.y
        );
    }

    #[test]
    fn intended_destination_north() {
        let result = intended_destination(
            Vec2::new(100.0, 200.0),
            std::f32::consts::FRAC_PI_2,
            50.0,
            5.0,
        );
        assert!(
            approx_eq(result.x, 100.0, 0.01),
            "x should be ~100, got {}",
            result.x
        );
        assert!(
            approx_eq(result.y, 450.0, 0.01),
            "y should be ~450, got {}",
            result.y
        );
    }

    #[test]
    fn intended_destination_west() {
        let result = intended_destination(Vec2::new(500.0, 200.0), std::f32::consts::PI, 50.0, 5.0);
        assert!(
            approx_eq(result.x, 250.0, 0.01),
            "x should be ~250, got {}",
            result.x
        );
    }

    #[test]
    fn intended_destination_known_calc() {
        // position=(0,0), direction=0, force=100, dpf=5.0 -> (500, 0)
        let result = intended_destination(Vec2::ZERO, 0.0, 100.0, 5.0);
        assert!(
            approx_eq(result.x, 500.0, 0.01),
            "x should be 500, got {}",
            result.x
        );
        assert!(
            approx_eq(result.y, 0.0, 0.01),
            "y should be 0, got {}",
            result.y
        );
    }

    // ---- collision_alignment tests ----

    #[test]
    fn alignment_direct_head_on() {
        // Attacker moving right from (0,0) to (10,0), collision at (8,0), target at (9,0)
        let result = collision_alignment(
            Vec2::new(0.0, 0.0),
            Vec2::new(10.0, 0.0),
            Vec2::new(8.0, 0.0),
            Vec2::new(9.0, 0.0),
        );
        assert!(
            approx_eq(result, 1.0, 0.01),
            "Direct head-on should be ~1.0, got {result}"
        );
    }

    #[test]
    fn alignment_perpendicular() {
        // Attacker moving right from (0,0) to (10,0), target directly above at collision point
        let result = collision_alignment(
            Vec2::new(0.0, 0.0),
            Vec2::new(10.0, 0.0),
            Vec2::new(5.0, 0.0),
            Vec2::new(5.0, 10.0),
        );
        assert!(
            approx_eq(result, 0.0, 0.01),
            "Perpendicular should be ~0.0, got {result}"
        );
    }

    #[test]
    fn alignment_moving_away() {
        // Attacker moving right from (0,0) to (10,0), target behind at (-5, 0)
        let result = collision_alignment(
            Vec2::new(0.0, 0.0),
            Vec2::new(10.0, 0.0),
            Vec2::new(5.0, 0.0),
            Vec2::new(-5.0, 0.0),
        );
        assert_eq!(result, 0.0, "Moving away should be clamped to 0.0");
    }

    #[test]
    fn alignment_sixty_degree_glancing() {
        // Attacker moving along +x. Target at 60 degrees from attacker collision point.
        // cos(60) = 0.5
        let result = collision_alignment(
            Vec2::new(0.0, 0.0),
            Vec2::new(10.0, 0.0),
            Vec2::new(5.0, 0.0),
            Vec2::new(5.0 + 10.0 * 0.5, 10.0 * (3.0_f32).sqrt() / 2.0), // 60 degrees offset
        );
        assert!(
            approx_eq(result, 0.5, 0.02),
            "60-degree glancing should be ~0.5, got {result}"
        );
    }

    #[test]
    fn alignment_zero_length_segment() {
        // Holding ship (not moving)
        let result = collision_alignment(
            Vec2::new(5.0, 5.0),
            Vec2::new(5.0, 5.0),
            Vec2::new(5.0, 5.0),
            Vec2::new(10.0, 10.0),
        );
        assert_eq!(result, 0.0, "Non-moving attacker should have 0 alignment");
    }
}
