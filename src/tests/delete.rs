use crate::prelude::*;
use crate::*;

fn sample_entries(names: &[&str]) -> Vec<FileEntry> {
    names
        .iter()
        .map(|name| FileEntry {
            name: (*name).to_string(),
            path: PathBuf::from(format!("C:/rufdir-test/{name}")),
            is_dir: false,
            size: 0,
            modified: 0,
        })
        .collect()
}

fn selected(indices: &[usize]) -> BTreeSet<usize> {
    indices.iter().copied().collect()
}

#[test]
fn delete_selects_next_row_and_previous_for_last_row() {
    let entries = sample_entries(&["a.txt", "b.txt", "c.txt"]);
    let visible = vec![0, 1, 2];

    let middle = delete_target_path(
        &entries,
        &visible,
        &selected(&[1]),
        Some(1),
        &[entries[1].path.clone()],
    );
    assert_eq!(middle.as_deref(), Some(entries[2].path.as_path()));

    let last = delete_target_path(
        &entries,
        &visible,
        &selected(&[2]),
        Some(2),
        &[entries[2].path.clone()],
    );
    assert_eq!(last.as_deref(), Some(entries[1].path.as_path()));

    let first = delete_target_path(
        &entries,
        &visible,
        &selected(&[0]),
        Some(0),
        &[entries[0].path.clone()],
    );
    assert_eq!(first.as_deref(), Some(entries[1].path.as_path()));
}

#[test]
fn delete_selection_skips_deleted_rows_and_hidden_rows() {
    let entries = sample_entries(&["a.txt", "b.txt", "c.txt", "d.txt"]);
    // Only rows 0 and 2 are visible because of the quick filter.
    let visible = vec![0, 2];
    let removed = vec![entries[2].path.clone()];

    let target = delete_target_path(&entries, &visible, &selected(&[2]), Some(2), &removed);
    assert_eq!(target.as_deref(), Some(entries[0].path.as_path()));

    let all = delete_target_path(
        &entries,
        &[0, 1, 2, 3],
        &selected(&[1, 2]),
        Some(1),
        &removed,
    );
    assert_eq!(all.as_deref(), Some(entries[3].path.as_path()));
}

#[test]
fn delete_selection_is_none_when_nothing_survives() {
    let entries = sample_entries(&["a.txt"]);
    let target = delete_target_path(
        &entries,
        &[0],
        &selected(&[0]),
        Some(0),
        &[entries[0].path.clone()],
    );
    assert!(target.is_none());
}

#[test]
fn reselect_after_reload_finds_row_by_path() {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("rufdir-delete-{}-{stamp}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("a.txt"), b"a").unwrap();
    fs::write(dir.join("b.txt"), b"b").unwrap();
    fs::write(dir.join("c.txt"), b"c").unwrap();

    let mut tab = Tab::new(dir.clone());
    let target = dir.join("b.txt");
    let index = reselect_after_reload(&mut tab, Some(target.clone()));
    assert_eq!(index, Some(1));
    assert_eq!(tab.selected, selected(&[1]));
    assert_eq!(tab.selection_anchor, Some(1));
    assert_eq!(tab.entries[1].path, target);

    assert_eq!(reselect_after_reload(&mut tab, None), None);
    assert!(tab.selected.is_empty());
    assert_eq!(tab.selection_anchor, None);

    let _ = fs::remove_dir_all(&dir);
}
