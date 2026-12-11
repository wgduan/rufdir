//! Windows platform capabilities: drives / windows / file operations / context menus / icons.
//!
//! Each submodule uses `mod imp` internally to separate the Windows implementation from stubs for other platforms.

pub(crate) mod windows_api;
pub(crate) mod windows_network;
pub(crate) mod windows_shell;
pub(crate) mod windows_fileops;
pub(crate) mod windows_menu;
pub(crate) mod windows_icons;
pub(crate) mod windows_thumbnail;
pub(crate) mod windows_video;
pub(crate) mod windows_dragdrop;
pub(crate) mod windows_watch;
