//! File operations: copy / move / name collision avoidance and recursive copy.

use crate::prelude::*;

/// Short description of the selection: name for a single item, count for multiple items.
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

/// Recursively copy a folder and all its contents.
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

/// Move a file/folder: use rename on the same volume (instant and preserves metadata),
/// if cross-volume rename fails, copy then delete the source. Matches Windows move semantics.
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

/// Display name of a path in hint text: the last component, or the full path if none (e.g. "C:\").
pub(crate) fn path_display_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

/// Copy or move a batch of paths into a target directory; returns (success count, failure description).
/// Paste (Ctrl+V) and drop share this path: name collisions become "… - copy",
/// a folder cannot be placed inside its own subdirectory, and when moving, a source already inside the target counts as done.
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
        // When moving into the directory that already contains the item, it is already at the target, so count it as success,
        // otherwise it would be renamed to "copy" and then the source deleted.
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
