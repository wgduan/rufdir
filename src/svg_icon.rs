//! Minimal SVG rasterization: only the subset used by this project's icons -- `<path d="...">` with
//! M/L/H/V/C/S/Q/T/Z (absolute and relative forms, scientific notation, omittable command letters),
//! rasterized with the nonzero fill rule, producing a size x size alpha mask.
/// Arcs (`A` / `a`) from external icons are flattened into Bezier polylines by `flatten_arc`.

type Point = (f32, f32);

pub fn rasterize(svg: &str, size: u32) -> Vec<u8> {
    let mut fills: Vec<Vec<Vec<Point>>> = Vec::new();
    for data in path_data(svg) {
        let mut subpaths: Vec<Vec<Point>> = Vec::new();
        walk(&data, 1.0, 0.0, 0.0, &mut subpaths);
        if !subpaths.is_empty() {
            fills.push(subpaths);
        }
    }

    let mut alpha = vec![0u8; (size * size) as usize];
    if fills.is_empty() {
        return alpha;
    }

    // Scale and center by the shape's actual bounds (not the viewBox): icons carry different built-in padding,
    // and normalizing by bounds makes them look the same size in buttons.
    let mut bounds = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for path in &fills {
        for subpath in path {
            for &(x, y) in subpath {
                bounds.0 = bounds.0.min(x);
                bounds.1 = bounds.1.min(y);
                bounds.2 = bounds.2.max(x);
                bounds.3 = bounds.3.max(y);
            }
        }
    }
    let (width, height) = (bounds.2 - bounds.0, bounds.3 - bounds.1);
    if width <= 0.0 || height <= 0.0 {
        return alpha;
    }
    let extent = size as f32;
    let scale = extent / width.max(height);
    let ox = (extent - width * scale) * 0.5 - bounds.0 * scale;
    let oy = (extent - height * scale) * 0.5 - bounds.1 * scale;
    for path in &mut fills {
        for subpath in path.iter_mut() {
            for point in subpath.iter_mut() {
                point.0 = point.0 * scale + ox;
                point.1 = point.1 * scale + oy;
            }
        }
    }
    // 8x8 supersampling per pixel keeps smooth gray transitions at small font sizes.
    const SS: u32 = 8;
    let step = 1.0 / SS as f32;
    let total = (SS * SS) as f32;
    for y in 0..size {
        for x in 0..size {
            let mut hits = 0.0f32;
            for sub_y in 0..SS {
                let sample_y = y as f32 + (sub_y as f32 + 0.5) * step;
                for sub_x in 0..SS {
                    let sample_x = x as f32 + (sub_x as f32 + 0.5) * step;
                    if fills
                        .iter()
                        .any(|path| winding(path, sample_x, sample_y) != 0)
                    {
                        hits += 1.0;
                    }
                }
            }
            alpha[(y * size + x) as usize] = (hits / total * 255.0).round() as u8;
        }
    }
    alpha
}

/// Extract all `d="..."` attribute values. Require whitespace before the attribute name so `p-id="..."` is not mistaken for it.
fn path_data(svg: &str) -> Vec<String> {
    let bytes = svg.as_bytes();
    let mut result = Vec::new();
    let mut index = 0usize;
    while index + 3 < bytes.len() {
        if bytes[index] == b'd'
            && bytes[index + 1] == b'='
            && bytes[index + 2] == b'"'
            && index > 0
            && bytes[index - 1].is_ascii_whitespace()
        {
            let value_start = index + 3;
            let mut end = value_start;
            while end < bytes.len() && bytes[end] != b'"' {
                end += 1;
            }
            result.push(String::from_utf8_lossy(&bytes[value_start..end]).into_owned());
            index = end + 1;
        } else {
            index += 1;
        }
    }
    result
}

/// Relative coordinate conversion: when `relative` is true, accumulate onto `base`.
fn abs(relative: bool, base: Point, delta: Point) -> Point {
    if relative {
        (base.0 + delta.0, base.1 + delta.1)
    } else {
        delta
    }
}

/// Add the start point when a subpath is empty (can happen after `Z` followed by more drawing).
fn ensure_start(current: &mut Vec<Point>, point: Point) {
    if current.is_empty() {
        current.push(point);
    }
}

/// Expand a path's d string into subpaths with coordinates already converted to pixel space.
fn walk(data: &str, scale: f32, ox: f32, oy: f32, out: &mut Vec<Vec<Point>>) {
    let mut cursor = Cursor {
        bytes: data.as_bytes(),
        index: 0,
    };
    let to_px = |point: Point| (point.0 * scale + ox, point.1 * scale + oy);
    let mut command = 0u8;
    let mut pos: Point = (0.0, 0.0);
    let mut start: Point = (0.0, 0.0);
    let mut control: Option<Point> = None;
    let mut current: Vec<Point> = Vec::new();

    loop {
        let Some(next) = cursor.peek() else { break };
        if next.is_ascii_alphabetic() {
            command = next;
            cursor.index += 1;
        } else if command == 0 {
            break;
        }
        let relative = command.is_ascii_lowercase();

        match command.to_ascii_uppercase() {
            b'M' => {
                let (Some(x), Some(y)) = (cursor.number(), cursor.number()) else {
                    break;
                };
                pos = abs(relative, pos, (x, y));
                start = pos;
                if current.len() > 1 {
                    out.push(std::mem::take(&mut current));
                } else {
                    current.clear();
                }
                current.push(to_px(pos));
                // Coordinates following M are treated as L.
                command = if relative { b'l' } else { b'L' };
                control = None;
            }
            b'L' => {
                let (Some(x), Some(y)) = (cursor.number(), cursor.number()) else {
                    break;
                };
                ensure_start(&mut current, to_px(pos));
                pos = abs(relative, pos, (x, y));
                current.push(to_px(pos));
                control = None;
            }
            b'H' => {
                let Some(x) = cursor.number() else { break };
                ensure_start(&mut current, to_px(pos));
                pos = (if relative { pos.0 + x } else { x }, pos.1);
                current.push(to_px(pos));
                control = None;
            }
            b'V' => {
                let Some(y) = cursor.number() else { break };
                ensure_start(&mut current, to_px(pos));
                pos = (pos.0, if relative { pos.1 + y } else { y });
                current.push(to_px(pos));
                control = None;
            }
            b'C' | b'S' => {
                let (first, second, end) = if command.eq_ignore_ascii_case(&b'C') {
                    let (
                        Some(x1),
                        Some(y1),
                        Some(x2),
                        Some(y2),
                        Some(x),
                        Some(y),
                    ) = (
                        cursor.number(),
                        cursor.number(),
                        cursor.number(),
                        cursor.number(),
                        cursor.number(),
                        cursor.number(),
                    )
                    else {
                        break;
                    };
                    (
                        abs(relative, pos, (x1, y1)),
                        abs(relative, pos, (x2, y2)),
                        abs(relative, pos, (x, y)),
                    )
                } else {
                    let (Some(x2), Some(y2), Some(x), Some(y)) =
                        (cursor.number(), cursor.number(), cursor.number(), cursor.number())
                    else {
                        break;
                    };
                    // S: mirror the previous control point around the current point.
                    let first = match control {
                        Some(previous) => {
                            (2.0 * pos.0 - previous.0, 2.0 * pos.1 - previous.1)
                        }
                        None => pos,
                    };
                    (
                        first,
                        abs(relative, pos, (x2, y2)),
                        abs(relative, pos, (x, y)),
                    )
                };
                ensure_start(&mut current, to_px(pos));
                flatten_cubic(to_px(pos), to_px(first), to_px(second), to_px(end), &mut current);
                pos = end;
                control = Some(second);
            }
            b'Q' | b'T' => {
                let (handle, end) = if command.eq_ignore_ascii_case(&b'Q') {
                    let (Some(x1), Some(y1), Some(x), Some(y)) =
                        (cursor.number(), cursor.number(), cursor.number(), cursor.number())
                    else {
                        break;
                    };
                    (abs(relative, pos, (x1, y1)), abs(relative, pos, (x, y)))
                } else {
                    let (Some(x), Some(y)) = (cursor.number(), cursor.number()) else {
                        break;
                    };
                    let handle = match control {
                        Some(previous) => {
                            (2.0 * pos.0 - previous.0, 2.0 * pos.1 - previous.1)
                        }
                        None => pos,
                    };
                    (handle, abs(relative, pos, (x, y)))
                };
                // Promote quadratic curves to cubic so all curves use the same expansion.
                let first = (
                    pos.0 + 2.0 / 3.0 * (handle.0 - pos.0),
                    pos.1 + 2.0 / 3.0 * (handle.1 - pos.1),
                );
                let second = (
                    end.0 + 2.0 / 3.0 * (handle.0 - end.0),
                    end.1 + 2.0 / 3.0 * (handle.1 - end.1),
                );
                ensure_start(&mut current, to_px(pos));
                flatten_cubic(to_px(pos), to_px(first), to_px(second), to_px(end), &mut current);
                pos = end;
                control = Some(handle);
            }
            b'A' => {
                let (
                    Some(rx),
                    Some(ry),
                    Some(rotation),
                    Some(large),
                    Some(sweep),
                    Some(x),
                    Some(y),
                ) = (
                    cursor.number(),
                    cursor.number(),
                    cursor.number(),
                    cursor.number(),
                    cursor.number(),
                    cursor.number(),
                    cursor.number(),
                )
                else {
                    break;
                };
                let end = abs(relative, pos, (x, y));
                ensure_start(&mut current, to_px(pos));
                let mut points: Vec<Point> = Vec::new();
                flatten_arc(
                    pos,
                    rx,
                    ry,
                    rotation,
                    large != 0.0,
                    sweep != 0.0,
                    end,
                    &mut points,
                );
                for point in points {
                    current.push(to_px(point));
                }
                pos = end;
                control = None;
            }
            b'Z' => {
                if current.len() > 1 {
                    out.push(std::mem::take(&mut current));
                } else {
                    current.clear();
                }
                pos = start;
                control = None;
            }
            _ => break,
        }
    }

    if current.len() > 1 {
        out.push(current);
    }
}

fn flatten_cubic(p0: Point, p1: Point, p2: Point, p3: Point, out: &mut Vec<Point>) {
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

fn distance(a: Point, b: Point) -> f32 {
    ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt()
}

/// Convert an elliptical arc (`A` / `a`) to a polyline: solve for the center and start angle with endpoint
/// parameterization from the SVG spec, then split into segments of at most 90 degrees and approximate each with a cubic Bezier. External icon arcs rely entirely on this.
fn flatten_arc(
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
fn angle_between(ux: f32, uy: f32, vx: f32, vy: f32) -> f32 {
    (ux * vy - uy * vx).atan2(ux * vx + uy * vy)
}

/// Winding number under the nonzero fill rule; subpaths are treated as implicitly closed.
fn winding(subpaths: &[Vec<Point>], x: f32, y: f32) -> i32 {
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

struct Cursor<'a> {
    bytes: &'a [u8],
    index: usize,
}

impl<'a> Cursor<'a> {
    fn skip_separators(&mut self) {
        while let Some(&byte) = self.bytes.get(self.index) {
            if byte == b',' || byte.is_ascii_whitespace() {
                self.index += 1;
            } else {
                break;
            }
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_separators();
        self.bytes.get(self.index).copied()
    }

    /// Parse a number: allow signs, decimal points and exponents; separators between numbers may be omitted.
    fn number(&mut self) -> Option<f32> {
        self.skip_separators();
        let start = self.index;
        let mut seen_digit = false;
        if matches!(self.bytes.get(self.index), Some(b'+') | Some(b'-')) {
            self.index += 1;
        }
        while matches!(self.bytes.get(self.index), Some(c) if c.is_ascii_digit()) {
            self.index += 1;
            seen_digit = true;
        }
        if self.bytes.get(self.index) == Some(&b'.') {
            self.index += 1;
            while matches!(self.bytes.get(self.index), Some(c) if c.is_ascii_digit()) {
                self.index += 1;
                seen_digit = true;
            }
        }
        if seen_digit && matches!(self.bytes.get(self.index), Some(b'e') | Some(b'E')) {
            let save = self.index;
            self.index += 1;
            if matches!(self.bytes.get(self.index), Some(b'+') | Some(b'-')) {
                self.index += 1;
            }
            let mut seen_exponent = false;
            while matches!(self.bytes.get(self.index), Some(c) if c.is_ascii_digit()) {
                self.index += 1;
                seen_exponent = true;
            }
            if !seen_exponent {
                self.index = save;
            }
        }
        if !seen_digit {
            return None;
        }
        std::str::from_utf8(&self.bytes[start..self.index])
            .ok()?
            .parse()
            .ok()
    }
}
