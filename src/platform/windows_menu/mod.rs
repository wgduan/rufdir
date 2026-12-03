/// Result of a native context menu: a Shell command ran, the user asked to rename, or nothing happened.
pub(crate) enum MenuResult {
    Executed,
    Rename(std::path::PathBuf),
    Dismissed,
}

#[cfg(windows)]
mod abi;
#[cfg(windows)]
mod popup;
#[cfg(windows)]
mod source;
#[cfg(not(windows))]
mod stub;

#[cfg(windows)]
pub(crate) use source::show_multi;
#[cfg(not(windows))]
pub(crate) use stub::show_multi;
