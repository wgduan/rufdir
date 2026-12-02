//! Windows 平台能力：驱动器 / 窗口 / 文件操作 / 右键菜单 / 图标。
//!
//! 每个子模块内部用 `mod imp` 区分 Windows 实现与其它平台的桩。

pub(crate) mod windows_api;
pub(crate) mod windows_shell;
pub(crate) mod windows_fileops;
pub(crate) mod windows_menu;
pub(crate) mod windows_icons;
