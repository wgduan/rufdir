//! Minimal SVG rasterization: only the subset used by this project's icons.
//! Arcs (`A` / `a`) are flattened into Bezier polylines; paths are rasterized with a nonzero fill rule.

pub(super) type Point = (f32, f32);

mod geom;
mod path;
mod raster;

pub use raster::rasterize;
