//! 快速过滤：检索键（原名 + 拼音首字母）与匹配判断。

use crate::prelude::*;
use crate::*;

/// 快速过滤用的检索键：「小写文件名 + '\0' + 拼音首字母 / ASCII 字母数字串」。
/// 一次 `contains` 同时满足「只包含输入字符」与「按中文拼音首字母过滤」；
/// '\0' 不会出现在用户输入里，所以匹配不会跨越两段。标点、空格等分隔符在
/// 第二段跳过，让首字母保持连续（"新建 文件夹" → xjwjj）。
/// 该串随行缓存一起生成，Win32 字符转换只在目录刷新时发生，不落每帧热路径。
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

/// `query` 由调用方统一转小写；空串表示不过滤（显示全部）。
pub(crate) fn filter_matches(search_key: &str, query: &str) -> bool {
    query.is_empty() || search_key.contains(query)
}

pub(crate) fn filter_edit_id() -> egui::Id {
    egui::Id::new("quick_filter_edit")
}
