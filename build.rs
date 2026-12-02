//! 把 Windows 图标资源链接进最终 exe，让资源管理器、快捷方式、任务栏
//! 显示的也是 Rufdir 图标，而不是默认的白色窗口小图标。
//!
//! `resources/rufdir.res` 是预先用 `rc.exe` 编译好的（由
//! `tools/make_icon.py` 在更换图标时重新生成）；这里刻意不再调用资源
//! 编译器，构建时就不依赖机器上是否装了 Windows SDK。

fn main() {
    let manifest = std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR");
    let res = std::path::Path::new(&manifest).join("resources/rufdir.res");
    println!("cargo:rerun-if-changed=resources/rufdir.res");
    println!("cargo:rerun-if-changed=resources/rufdir.rc");
    // 只作用于可执行目标，examples / 测试不需要带图标资源。
    println!("cargo:rustc-link-arg-bins={}", res.display());
}
