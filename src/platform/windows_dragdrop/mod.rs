//! Native Windows OLE drag-and-drop: drag files out of Rufdir into Explorer / the desktop.
//! `abi` declares the COM layout, `callbacks` implements the interfaces, `driver` runs DoDragDrop.

#[cfg(windows)]
mod abi;
#[cfg(windows)]
mod callbacks;
#[cfg(windows)]
mod driver;
#[cfg(not(windows))]
mod stub;

#[cfg(windows)]
pub(crate) use abi::{DROPEFFECT_MOVE, DROPEFFECT_NONE, NativeDragOutcome};
#[cfg(windows)]
pub(crate) use driver::start_native_drag;
#[cfg(not(windows))]
pub(crate) use stub::*;
