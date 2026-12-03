use super::geom::{flatten_arc, flatten_cubic};
use super::Point;

/// Extract all `d="..."` attribute values. Require whitespace before the attribute name so `p-id="..."` is not mistaken for it.
pub(super) fn path_data(svg: &str) -> Vec<String> {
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
pub(super) fn abs(relative: bool, base: Point, delta: Point) -> Point {
    if relative {
        (base.0 + delta.0, base.1 + delta.1)
    } else {
        delta
    }
}

/// Add the start point when a subpath is empty (can happen after `Z` followed by more drawing).
pub(super) fn ensure_start(current: &mut Vec<Point>, point: Point) {
    if current.is_empty() {
        current.push(point);
    }
}

/// Expand a path's d string into subpaths with coordinates already converted to pixel space.
pub(super) fn walk(data: &str, scale: f32, ox: f32, oy: f32, out: &mut Vec<Vec<Point>>) {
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

struct Cursor<'a> {
    bytes: &'a [u8],
    index: usize,
}

impl<'a> Cursor<'a> {
    pub(super) fn skip_separators(&mut self) {
        while let Some(&byte) = self.bytes.get(self.index) {
            if byte == b',' || byte.is_ascii_whitespace() {
                self.index += 1;
            } else {
                break;
            }
        }
    }

    pub(super) fn peek(&mut self) -> Option<u8> {
        self.skip_separators();
        self.bytes.get(self.index).copied()
    }

    /// Parse a number: allow signs, decimal points and exponents; separators between numbers may be omitted.
    pub(super) fn number(&mut self) -> Option<f32> {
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
