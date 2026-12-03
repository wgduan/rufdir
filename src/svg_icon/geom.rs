use super::Point;

pub(super) fn flatten_cubic(p0: Point, p1: Point, p2: Point, p3: Point, out: &mut Vec<Point>) {
    let rough = distance(p0, p1) + distance(p1, p2) + distance(p2, p3);
    let steps = (rough / 1.5).ceil().clamp(3.0, 32.0) as usize;
    for step in 1..=steps {
        let t = step as f32 / steps as f32;
        let u = 1.0 - t;
        out.push((
            u * u * u * p0.0 + 3.0 * u * u * t * p1.0 + 3.0 * u * t * t * p2.0 + t * t * t * p3.0,
            u * u * u * p0.1 + 3.0 * u * u * t * p1.1 + 3.0 * u * t * t * p2.1 + t * t * t * p3.1,
        ));
    }
}

pub(super) fn distance(a: Point, b: Point) -> f32 {
    ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt()
}

/// Convert an elliptical arc (`A` / `a`) to a polyline: solve for the center and start angle with endpoint
/// parameterization from the SVG spec, then split into segments of at most 90 degrees and approximate each with a cubic Bezier. External icon arcs rely entirely on this.
pub(super) fn flatten_arc(
    from: Point,
    rx: f32,
    ry: f32,
    rotation_degrees: f32,
    large_arc: bool,
    sweep: bool,
    to: Point,
    out: &mut Vec<Point>,
) {
    let (mut rx, mut ry) = (rx.abs(), ry.abs());
    if rx <= f32::EPSILON || ry <= f32::EPSILON || (from == to) {
        out.push(to);
        return;
    }
    let phi = rotation_degrees.to_radians();
    let (sin_phi, cos_phi) = phi.sin_cos();
    let (dx, dy) = ((from.0 - to.0) * 0.5, (from.1 - to.1) * 0.5);
    let x1 = cos_phi * dx + sin_phi * dy;
    let y1 = -sin_phi * dx + cos_phi * dy;
    // If the radius is too small to connect the endpoints, scale it up per the spec until it just fits.
    let lambda = x1 * x1 / (rx * rx) + y1 * y1 / (ry * ry);
    if lambda > 1.0 {
        let factor = lambda.sqrt();
        rx *= factor;
        ry *= factor;
    }
    let numerator = (rx * rx * ry * ry) - (rx * rx * y1 * y1) - (ry * ry * x1 * x1);
    let denominator = (rx * rx * y1 * y1) + (ry * ry * x1 * x1);
    let factor = if large_arc != sweep { 1.0 } else { -1.0 }
        * (numerator / denominator).max(0.0).sqrt();
    let center_x1 = factor * rx * y1 / ry;
    let center_y1 = factor * -ry * x1 / rx;
    let center = (
        cos_phi * center_x1 - sin_phi * center_y1 + (from.0 + to.0) * 0.5,
        sin_phi * center_x1 + cos_phi * center_y1 + (from.1 + to.1) * 0.5,
    );
    let start_angle = angle_between(1.0, 0.0, (x1 - center_x1) / rx, (y1 - center_y1) / ry);
    let mut sweep_angle = angle_between(
        (x1 - center_x1) / rx,
        (y1 - center_y1) / ry,
        (-x1 - center_x1) / rx,
        (-y1 - center_y1) / ry,
    );
    if !sweep && sweep_angle > 0.0 {
        sweep_angle -= std::f32::consts::TAU;
    } else if sweep && sweep_angle < 0.0 {
        sweep_angle += std::f32::consts::TAU;
    }
    let segments = (sweep_angle.abs() / std::f32::consts::FRAC_PI_2).ceil().max(1.0) as usize;
    let delta = sweep_angle / segments as f32;
    let alpha = 4.0 / 3.0 * (delta * 0.25).tan();
    let point_at = |angle: f32| -> Point {
        (
            center.0 + rx * cos_phi * angle.cos() - ry * sin_phi * angle.sin(),
            center.1 + rx * sin_phi * angle.cos() + ry * cos_phi * angle.sin(),
        )
    };
    // Derivative of the parametric equation, used to compute Bezier control points.
    let derivative_at = |angle: f32| -> Point {
        (
            -rx * cos_phi * angle.sin() - ry * sin_phi * angle.cos(),
            -rx * sin_phi * angle.sin() + ry * cos_phi * angle.cos(),
        )
    };
    for segment in 0..segments {
        let from_angle = start_angle + delta * segment as f32;
        let to_angle = from_angle + delta;
        let p0 = point_at(from_angle);
        let p3 = point_at(to_angle);
        let d0 = derivative_at(from_angle);
        let d1 = derivative_at(to_angle);
        let p1 = (p0.0 + alpha * d0.0, p0.1 + alpha * d0.1);
        let p2 = (p3.0 - alpha * d1.0, p3.1 - alpha * d1.1);
        flatten_cubic(p0, p1, p2, p3, out);
    }
}

/// Directed angle from `u` to `v` in radians (counter-clockwise positive).
pub(super) fn angle_between(ux: f32, uy: f32, vx: f32, vy: f32) -> f32 {
    (ux * vy - uy * vx).atan2(ux * vx + uy * vy)
}

/// Winding number under the nonzero fill rule; subpaths are treated as implicitly closed.
pub(super) fn winding(subpaths: &[Vec<Point>], x: f32, y: f32) -> i32 {
    let mut winding = 0;
    for subpath in subpaths {
        if subpath.len() < 2 {
            continue;
        }
        for index in 0..subpath.len() {
            let a = subpath[index];
            let b = subpath[(index + 1) % subpath.len()];
            let side = (b.0 - a.0) * (y - a.1) - (x - a.0) * (b.1 - a.1);
            if a.1 <= y {
                if b.1 > y && side > 0.0 {
                    winding += 1;
                }
            } else if b.1 <= y && side < 0.0 {
                winding -= 1;
            }
        }
    }
    winding
}
