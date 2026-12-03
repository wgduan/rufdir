//! System fonts: enumerate the font directory, parse sfnt `name` tables, font fallback chain and font size.

mod enumerate;
mod install;
mod sfnt;

pub(crate) use enumerate::*;
pub(crate) use install::*;
pub(crate) use sfnt::*;
