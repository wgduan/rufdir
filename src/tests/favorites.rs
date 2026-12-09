//! Favorites entries, including root directories with no parent.

use crate::prelude::*;
use crate::*;

#[test]
fn drive_root_becomes_a_favorite_entry() {
    let entry = favorite_entry_for(PathBuf::from(r"C:\"));
    assert_eq!(
        entry,
        Some((r"C:\".to_string(), PathBuf::from(r"C:\")))
    );
}

#[test]
fn unc_server_root_becomes_a_favorite_entry() {
    let entry = favorite_entry_for(PathBuf::from(r"\\localhost"));
    assert_eq!(
        entry,
        Some(("localhost".to_string(), PathBuf::from(r"\\localhost")))
    );
}

#[test]
fn ordinary_directory_uses_its_name_as_label() {
    let entry = favorite_entry_for(PathBuf::from(r"C:\work\projects"));
    assert_eq!(
        entry,
        Some(("projects".to_string(), PathBuf::from(r"C:\work\projects")))
    );
}

#[test]
fn empty_path_is_rejected() {
    assert_eq!(favorite_entry_for(PathBuf::new()), None);
}
