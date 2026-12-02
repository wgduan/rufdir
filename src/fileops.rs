//! 文件操作：复制 / 移动 / 重名避让与递归复制。

use crate::prelude::*;

/// 选中项的简短描述：单项显示名称，多项显示数量。
pub(crate) fn selection_summary(selected: &[(PathBuf, String)]) -> String {
    match selected.len() {
        0 => crate::tr("None", "无").to_string(),
        1 => selected[0].1.clone(),
        count => crate::tf!("{} items", "{} 个项目", count),
    }
}

pub(crate) fn unique_dest(dest_dir: &Path, source: &Path) -> PathBuf {
    let name = source
        .file_name()
        .map(|name| name.to_os_string())
        .unwrap_or_default();
    let first = dest_dir.join(&name);
    if !first.exists() {
        return first;
    }
    let stem = source
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default();
    let extension = source
        .extension()
        .map(|ext| ext.to_string_lossy().into_owned())
        .unwrap_or_default();
    for attempt in 1..10000u32 {
        let candidate = if attempt == 1 {
            if extension.is_empty() {
                crate::tf!("{} - copy", "{} - 副本", stem)
            } else {
                crate::tf!("{} - copy.{}", "{} - 副本.{}", stem, extension)
            }
        } else if extension.is_empty() {
            crate::tf!("{} - copy ({})", "{} - 副本 ({})", stem, attempt)
        } else {
            crate::tf!("{} - copy ({}).{}", "{} - 副本 ({}).{}", stem, attempt, extension)
        };
        let candidate_path = dest_dir.join(candidate);
        if !candidate_path.exists() {
            return candidate_path;
        }
    }
    let suffix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos())
        .unwrap_or_default();
    dest_dir.join(format!("{}_{}", stem, suffix))
}

/// 递归复制文件夹及其全部内容。
pub(crate) fn copy_recursive(source: &Path, dest: &Path) -> io::Result<()> {
    let metadata = fs::metadata(source)?;
    if metadata.is_dir() {
        fs::create_dir_all(dest)?;
        for item in fs::read_dir(source)? {
            let item = item?;
            let child_dest = dest.join(item.file_name());
            if item.path().is_dir() {
                copy_recursive(&item.path(), &child_dest)?;
            } else {
                fs::copy(item.path(), child_dest)?;
            }
        }
        Ok(())
    } else {
        fs::copy(source, dest).map(|_| ())
    }
}

/// 移动文件/文件夹：同盘用 rename（瞬时完成且保留元数据），
/// 跨盘 rename 会失败，则先复制再删除源。与 Windows 的移动语义一致。
pub(crate) fn move_path(source: &Path, dest: &Path) -> io::Result<()> {
    if fs::rename(source, dest).is_ok() {
        return Ok(());
    }
    if source.is_dir() {
        copy_recursive(source, dest)?;
        fs::remove_dir_all(source)
    } else {
        fs::copy(source, dest)?;
        fs::remove_file(source)
    }
}

/// 路径在提示文字里的显示名：取最后一段，没有则退回完整路径（如 "C:\"）。
pub(crate) fn path_display_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

/// 把一批路径复制或移动到目标目录，返回（成功数, 失败说明）。
/// 粘贴（Ctrl+V）与拖拽落下共用这一套：重名自动改名为「… - 副本」，
/// 不允许把文件夹放进它自己的子目录；移动时源已在目标目录里算作完成。
pub(crate) fn transfer_paths(sources: &[PathBuf], dest_dir: &Path, is_move: bool) -> (usize, Vec<String>) {
    let mut done = 0usize;
    let mut failures: Vec<String> = Vec::new();
    for source in sources {
        let name = source
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| source.to_string_lossy().into_owned());
        if source.is_dir() && dest_dir.starts_with(source) {
            failures.push(crate::tf!("{}: cannot be moved inside itself", "{}：不能放入其自身内部", name));
            continue;
        }
        // 移动到自己所在的目录时，文件本来就在目标处，直接算成功，
        // 否则会被改名成"副本"再删掉源文件。
        if is_move && source.parent() == Some(dest_dir) {
            done += 1;
            continue;
        }
        let dest = unique_dest(dest_dir, source);
        let result = if is_move {
            move_path(source, &dest)
        } else if source.is_dir() {
            copy_recursive(source, &dest)
        } else {
            fs::copy(source, &dest).map(|_| ())
        };
        match result {
            Ok(()) => done += 1,
            Err(error) => failures.push(format!("{}：{}", name, error)),
        }
    }
    (done, failures)
}
