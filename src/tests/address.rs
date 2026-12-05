//! Address bar path submission tests.

use crate::prelude::*;
use crate::*;

fn unique_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos());
    std::env::temp_dir().join(format!("rufdir_address_{}_{}_{}", label, std::process::id(), nanos))
}

#[test]
fn address_file_path_opens_parent_and_selects_file() {
    let dir = unique_dir("file");
    fs::create_dir_all(&dir).unwrap();
    let target = dir.join("target.txt");
    let other = dir.join("other.txt");
    fs::write(&target, b"target").unwrap();
    fs::write(&other, b"other").unwrap();

    let mut tab = Tab::new(std::env::temp_dir());
    let index = tab.navigate_address(target.clone()).unwrap();

    assert_eq!(tab.path, dir);
    assert_eq!(tab.selected.len(), 1);
    let selected = *tab.selected.iter().next().unwrap();
    assert_eq!(tab.entries[selected].path, target);
    assert_eq!(tab.selection_anchor, Some(selected));
    assert_eq!(index, Some(selected));

    // Submitting another file from the same folder replaces the old selection,
    // even though navigation itself is a no-op when already in that folder.
    tab.selected.insert((selected + 1) % tab.entries.len());
    let next = tab.navigate_address(other.clone()).unwrap();
    assert_eq!(tab.selected.len(), 1);
    let selected = *tab.selected.iter().next().unwrap();
    assert_eq!(tab.entries[selected].path, other);
    assert_eq!(tab.selection_anchor, Some(selected));
    assert_eq!(next, Some(selected));

    fs::remove_dir_all(&dir).ok();
}

#[test]
fn address_folder_path_opens_folder_without_selection() {
    let dir = unique_dir("folder");
    fs::create_dir_all(dir.join("child")).unwrap();
    fs::write(dir.join("note.txt"), b"note").unwrap();

    let mut tab = Tab::new(std::env::temp_dir());
    assert_eq!(tab.navigate_address(dir.clone()).unwrap(), None);
    assert_eq!(tab.path, dir);
    assert!(tab.selected.is_empty());
    assert_eq!(tab.selection_anchor, None);

    fs::remove_dir_all(&dir).ok();
}
