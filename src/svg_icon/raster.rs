use super::geom::winding;
use super::path::{path_data, walk};

use super::Point;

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
