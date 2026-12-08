//! Restoring the file-list selection when navigating back, forward or to the parent folder.

use crate::prelude::*;
use crate::*;

fn unique_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos());
    std::env::temp_dir().join(format!(
        "rufdir_history_{label}_{}_{nanos}",
        std::process::id()
    ))
}

fn setup(label: &str) -> (PathBuf, PathBuf, Tab) {
    let dir = unique_dir(label);
    let child = dir.join("child");
    fs::create_dir_all(&child).unwrap();
    fs::write(dir.join("a.txt"), b"a").unwrap();
    fs::write(dir.join("b.txt"), b"b").unwrap();
    fs::write(child.join("note.txt"), b"note").unwrap();
    let tab = Tab::new(dir.clone());
    (dir, child, tab)
}

fn index_of(tab: &Tab, name: &str) -> usize {
    tab.entries
        .iter()
        .position(|entry| entry.name == name)
        .unwrap()
}

fn selected_names(tab: &Tab) -> Vec<String> {
    let mut names: Vec<String> = tab
        .selected
        .iter()
        .filter_map(|&index| tab.entries.get(index))
        .map(|entry| entry.name.clone())
        .collect();
    names.sort();
    names
}

#[test]
fn back_and_forward_restore_selection_after_sort_change() {
    let (dir, child, mut tab) = setup("back");
    let a = index_of(&tab, "a.txt");
    let b = index_of(&tab, "b.txt");
    tab.selected.insert(a);
    tab.selected.insert(b);
    tab.selection_anchor = Some(b);
    // Sorting remaps indices; the saved selection must still follow the same files.
    tab.toggle_sort(SortColumn::Name);
    let b = index_of(&tab, "b.txt");

    tab.navigate(child.clone()).unwrap();
    assert!(tab.selected.is_empty());
    let note = index_of(&tab, "note.txt");
    tab.selected.insert(note);
    tab.selection_anchor = Some(note);

    assert_eq!(tab.back().unwrap(), Some(b));
    assert_eq!(tab.path, dir);
    assert_eq!(selected_names(&tab), vec!["a.txt", "b.txt"]);
    assert_eq!(tab.selection_anchor, Some(b));

    assert_eq!(tab.forward().unwrap(), Some(note));
    assert_eq!(tab.path, child);
    assert_eq!(selected_names(&tab), vec!["note.txt"]);
    assert_eq!(tab.selection_anchor, Some(note));

    fs::remove_dir_all(&dir).ok();
}

#[test]
fn go_up_reuses_parent_history_entry_and_restores_selection() {
    let (dir, child, mut tab) = setup("up");
    let b = index_of(&tab, "b.txt");
    tab.selected.insert(b);
    tab.selection_anchor = Some(b);

    tab.navigate(child).unwrap();
    assert_eq!(tab.go_up().unwrap(), Some(b));
    assert_eq!(tab.path, dir);
    assert_eq!(selected_names(&tab), vec!["b.txt"]);
    assert_eq!(tab.selection_anchor, Some(b));
    assert_eq!(tab.history.len(), 2);

    fs::remove_dir_all(&dir).ok();
}

#[test]
fn restored_selection_drops_entries_that_no_longer_exist() {
    let (dir, child, mut tab) = setup("missing");
    let a = index_of(&tab, "a.txt");
    let b = index_of(&tab, "b.txt");
    tab.selected.insert(a);
    tab.selected.insert(b);
    tab.selection_anchor = Some(b);

    fs::remove_file(dir.join("b.txt")).unwrap();
    tab.navigate(child).unwrap();
    assert_eq!(tab.back().unwrap(), Some(a));
    assert_eq!(selected_names(&tab), vec!["a.txt"]);
    assert_eq!(tab.selection_anchor, Some(a));

    fs::remove_dir_all(&dir).ok();
}
