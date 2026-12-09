//! Tab reordering and cross-pane tab moves.

use crate::prelude::*;
use crate::*;

fn pane_with_titles(names: &[&str]) -> FilePane {
    let mut pane = FilePane::drives();
    pane.tabs.clear();
    for name in names {
        let mut tab = Tab::drives();
        tab.title = (*name).to_string();
        pane.tabs.push(tab);
    }
    pane.active = 0;
    pane
}

fn titles(pane: &FilePane) -> Vec<String> {
    pane.tabs.iter().map(|tab| tab.title.clone()).collect()
}

#[test]
fn tab_reorders_within_a_pane_and_active_follows_it() {
    let mut panes = vec![pane_with_titles(&["A", "B", "C", "D"])];
    panes[0].active = 0;
    assert!(move_tab_in_panes(
        &mut panes,
        TabDrag { pane: 0, index: 0 },
        0,
        3
    ));
    assert_eq!(titles(&panes[0]), ["B", "C", "A", "D"]);
    assert_eq!(panes[0].active, 2);

    // Moving a different tab keeps the previously active tab active.
    panes[0].active = 1;
    assert!(move_tab_in_panes(
        &mut panes,
        TabDrag { pane: 0, index: 0 },
        0,
        2
    ));
    assert_eq!(titles(&panes[0]), ["C", "B", "A", "D"]);
    assert_eq!(panes[0].active, 0);
}

#[test]
fn dropping_at_the_same_slot_is_a_noop() {
    let mut panes = vec![pane_with_titles(&["A", "B"])];
    assert!(!move_tab_in_panes(
        &mut panes,
        TabDrag { pane: 0, index: 0 },
        0,
        1
    ));
    assert_eq!(titles(&panes[0]), ["A", "B"]);
}

#[test]
fn tab_moves_across_panes() {
    let mut panes = vec![pane_with_titles(&["A", "B"]), pane_with_titles(&["X"])];
    panes[0].active = 1;
    assert!(move_tab_in_panes(
        &mut panes,
        TabDrag { pane: 0, index: 0 },
        1,
        1
    ));
    assert_eq!(titles(&panes[0]), ["B"]);
    assert_eq!(panes[0].active, 0);
    assert_eq!(titles(&panes[1]), ["X", "A"]);
    assert_eq!(panes[1].active, 1);
}

#[test]
fn last_ordinary_tab_cannot_leave_its_pane() {
    let mut panes = vec![pane_with_titles(&["A"]), pane_with_titles(&["X"])];
    assert!(!move_tab_in_panes(
        &mut panes,
        TabDrag { pane: 0, index: 0 },
        1,
        0
    ));
    assert_eq!(titles(&panes[0]), ["A"]);
    assert_eq!(titles(&panes[1]), ["X"]);
}

#[test]
fn preview_tab_cannot_be_moved_between_panes() {
    let mut panes = vec![pane_with_titles(&["A", "B"]), pane_with_titles(&["X"])];
    panes[0].tabs[0] = Tab::preview(PathBuf::from("sample.txt"));
    assert!(!move_tab_in_panes(
        &mut panes,
        TabDrag { pane: 0, index: 0 },
        1,
        0
    ));
    assert_eq!(panes[0].tabs[0].source, TabSource::Preview);
}

#[test]
fn drop_zones_pick_the_hovered_pane_and_half() {
    let zones = vec![
        TabDropZone {
            rect: egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(200.0, 30.0)),
            pane: 0,
            insert: 0,
            tail: false,
        },
        TabDropZone {
            rect: egui::Rect::from_min_size(egui::pos2(200.0, 0.0), egui::vec2(100.0, 30.0)),
            pane: 1,
            insert: 0,
            tail: false,
        },
    ];
    let left = resolve_tab_drop(&zones, egui::pos2(210.0, 10.0)).unwrap();
    assert_eq!((left.pane, left.insert), (1, 0));
    let right = resolve_tab_drop(&zones, egui::pos2(150.0, 10.0)).unwrap();
    assert_eq!((right.pane, right.insert), (0, 1));
}
