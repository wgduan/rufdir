//! Quick filter: search keys (original name + pinyin initials) and matching.

use crate::prelude::*;
use crate::*;

/// Search key for quick filtering: "lowercase file name + '\0' + pinyin initials / ASCII alphanumeric string".
/// One `contains` satisfies both "contains only the typed characters" and "filter by Chinese pinyin initials";
/// '\0' never appears in user input, so a match cannot cross the two parts. Punctuation, spaces and other separators in
/// the second part are skipped to keep initials contiguous (a Chinese folder name with a space -> xjwjj).
/// The string is generated with the row cache; Win32 character conversion happens only on directory refresh, not on a per-frame hot path.
pub(crate) fn filter_search_key(name: &str) -> String {
    let mut key = name.to_lowercase();
    key.push('\0');
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            key.push(ch.to_ascii_lowercase());
        } else if let Some(initial) = windows_api::pinyin_initial(ch) {
            key.push(char::from(initial.to_ascii_lowercase()));
        }
    }
    key
}

/// `query` is lowercased by the caller; an empty string means no filtering (show everything).
pub(crate) fn filter_matches(search_key: &str, query: &str) -> bool {
    query.is_empty() || search_key.contains(query)
}

pub(crate) fn filter_edit_id() -> egui::Id {
    egui::Id::new("quick_filter_edit")
}
