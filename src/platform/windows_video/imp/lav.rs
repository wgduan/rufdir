//! Per-user COM registration for the bundled LAV filters.
//!
//! LAV ships as in-process COM servers (`.ax`). `DllRegisterServer` needs admin rights, so the
//! app registers the small set of CLSIDs it uses directly under HKCU instead.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const HKEY_CURRENT_USER: isize = 0x80000001u32 as i32 as isize;
const REG_SZ: u32 = 1;
const ERROR_SUCCESS: i32 = 0;

#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegCreateKeyW(hkey: isize, subkey: *const u16, result: *mut isize) -> i32;
    fn RegSetValueExW(
        hkey: isize,
        name: *const u16,
        reserved: u32,
        value_type: u32,
        data: *const u8,
        data_len: u32,
    ) -> i32;
    fn RegCloseKey(hkey: isize) -> i32;
}

static REGISTRATION: OnceLock<Result<(), String>> = OnceLock::new();

const FILTERS: [(&str, &str); 4] = [
    (
        "{171252A0-8820-4AFE-9DF8-5C92B2D66B04}",
        "LAVSplitter.ax",
    ),
    (
        "{B98D13E7-55DB-4385-A33D-09FD1BA26338}",
        "LAVSplitter.ax",
    ),
    (
        "{EE30215D-164F-4A92-A4EB-9D4C13390F9F}",
        "LAVVideo.ax",
    ),
    (
        "{E8E73B6B-4CB3-44A4-BE99-4F7BCB96E491}",
        "LAVAudio.ax",
    ),
];

fn wide(text: &str) -> Vec<u16> {
    OsStr::new(text)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

/// Prefer the installed copy next to the executable; development builds fall back to the source
/// tree so the manual DirectShow smoke tests can run from `cargo test`.
fn lav_dir() -> PathBuf {
    let installed = std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(|parent| parent.join("resources/lavfilters")))
        .filter(|path| path.is_dir());
    installed.unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("resources/lavfilters"))
}

fn create_key(subkey: &[u16]) -> Result<(), String> {
    let mut handle: isize = 0;
    let status = unsafe { RegCreateKeyW(HKEY_CURRENT_USER, subkey.as_ptr(), &mut handle) };
    if status != ERROR_SUCCESS || handle == 0 {
        return Err(format!("create LAV registry key failed: 0x{status:08X}"));
    }
    unsafe { RegCloseKey(handle) };
    Ok(())
}

fn set_string(subkey: &[u16], name: Option<&str>, value: &Path) -> Result<(), String> {
    let mut handle: isize = 0;
    let status = unsafe { RegCreateKeyW(HKEY_CURRENT_USER, subkey.as_ptr(), &mut handle) };
    if status != ERROR_SUCCESS || handle == 0 {
        return Err(format!("open LAV registry key failed: 0x{status:08X}"));
    }
    let name = name.map(wide);
    let name_ptr = name.as_ref().map_or(std::ptr::null(), |text| text.as_ptr());
    let data = value
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect::<Vec<u16>>();
    let status = unsafe {
        RegSetValueExW(
            handle,
            name_ptr,
            0,
            REG_SZ,
            data.as_ptr().cast(),
            (data.len() * 2) as u32,
        )
    };
    unsafe { RegCloseKey(handle) };
    if status != ERROR_SUCCESS {
        return Err(format!("write LAV registry value failed: 0x{status:08X}"));
    }
    Ok(())
}

fn register_all() -> Result<(), String> {
    let dir = lav_dir();
    for (guid, file) in FILTERS {
        let path = dir.join(file);
        if !path.is_file() {
            return Err(format!("missing bundled LAV filter: {}", path.display()));
        }
        let class_key = wide(&format!("Software\\Classes\\CLSID\\{guid}"));
        let server_key = wide(&format!("Software\\Classes\\CLSID\\{guid}\\InprocServer32"));
        create_key(&class_key)?;
        create_key(&server_key)?;
        set_string(&server_key, None, &path)?;
        set_string(
            &server_key,
            Some("ThreadingModel"),
            Path::new("Apartment"),
        )?;
    }
    Ok(())
}

/// Register once per process. A failure is cached so an unsupported installation fails fast
/// instead of writing the same registry keys on every preview.
pub(super) fn ensure_registered() -> Result<(), String> {
    REGISTRATION
        .get_or_init(register_all)
        .clone()
}
