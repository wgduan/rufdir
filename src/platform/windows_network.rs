//! Network server browsing through the Windows WNet API.
//!
//! A UNC server root such as `\\host` is not a filesystem directory, so the standard
//! directory APIs cannot list its shares. This module wraps the Shell network
//! provider enumeration used to populate that virtual directory view.

#[cfg(windows)]
mod imp {
    use std::ffi::{c_void, OsStr, OsString};
    use std::io;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::path::PathBuf;
    use std::ptr::null_mut;

    const NO_ERROR: u32 = 0;
    const ERROR_NO_MORE_ITEMS: u32 = 259;
    const RESOURCE_GLOBALNET: u32 = 2;
    const RESOURCEUSAGE_CONTAINER: u32 = 2;
    const RESOURCEUSAGE_CONNECTABLE: u32 = 1;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct NetResource {
        scope: u32,
        resource_type: u32,
        display_type: u32,
        usage: u32,
        local_name: *mut u16,
        remote_name: *mut u16,
        comment: *mut u16,
        provider: *mut u16,
    }

    #[link(name = "mpr")]
    extern "system" {
        fn WNetOpenEnumW(
            scope: u32,
            resource_type: u32,
            usage: u32,
            resource: *mut NetResource,
            handle: *mut isize,
        ) -> u32;
        fn WNetEnumResourceW(
            handle: isize,
            count: *mut u32,
            buffer: *mut c_void,
            size: *mut u32,
        ) -> u32;
        fn WNetCloseEnum(handle: isize) -> u32;
    }

    pub(crate) struct Share {
        pub(crate) name: String,
        pub(crate) path: PathBuf,
        pub(crate) comment: String,
    }

    fn wide(text: &str) -> Vec<u16> {
        OsStr::new(text)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    fn read_wide(pointer: *const u16) -> String {
        if pointer.is_null() {
            return String::new();
        }
        unsafe {
            let mut length = 0usize;
            while *pointer.add(length) != 0 {
                length += 1;
            }
            OsString::from_wide(std::slice::from_raw_parts(pointer, length))
                .to_string_lossy()
                .into_owned()
        }
    }

    /// Enumerate the shares published by one UNC host, mirroring what Explorer shows
    /// when `\\host` is opened. Administrative shares ending in `$` are hidden here;
    /// they can still be reached by typing the full path.
    pub(crate) fn list_shares(host: &str) -> io::Result<Vec<Share>> {
        let mut remote = wide(&format!(r"\\{}", host));
        let mut resource = NetResource {
            scope: RESOURCE_GLOBALNET,
            resource_type: 0,
            display_type: 0,
            usage: RESOURCEUSAGE_CONTAINER,
            local_name: null_mut(),
            remote_name: remote.as_mut_ptr(),
            comment: null_mut(),
            provider: null_mut(),
        };
        let mut handle: isize = 0;
        let status = unsafe { WNetOpenEnumW(RESOURCE_GLOBALNET, 0, 0, &mut resource, &mut handle) };
        if status != NO_ERROR {
            return Err(io::Error::from_raw_os_error(status as i32));
        }
        let mut buffer = vec![0u8; 64 * 1024];
        let mut shares = Vec::new();
        loop {
            let mut count = 64u32;
            let mut size = buffer.len() as u32;
            let status = unsafe {
                WNetEnumResourceW(
                    handle,
                    &mut count,
                    buffer.as_mut_ptr() as *mut c_void,
                    &mut size,
                )
            };
            if status == ERROR_NO_MORE_ITEMS {
                break;
            }
            if status != NO_ERROR {
                unsafe { WNetCloseEnum(handle) };
                return Err(io::Error::from_raw_os_error(status as i32));
            }
            let items = unsafe {
                std::slice::from_raw_parts(buffer.as_ptr() as *const NetResource, count as usize)
            };
            for item in items {
                if item.usage & RESOURCEUSAGE_CONNECTABLE == 0 {
                    continue;
                }
                let full = read_wide(item.remote_name);
                let prefix = format!(r"\\{}\", host);
                let Some(name) = full.strip_prefix(&prefix) else {
                    continue;
                };
                if name.is_empty() || name.contains('\\') || name.ends_with('$') {
                    continue;
                }
                shares.push(Share {
                    name: name.to_string(),
                    path: PathBuf::from(&full),
                    comment: read_wide(item.comment),
                });
            }
        }
        unsafe { WNetCloseEnum(handle) };
        Ok(shares)
    }
}

#[cfg(not(windows))]
mod stub {
    use std::io;
    use std::path::PathBuf;

    pub(crate) struct Share {
        pub(crate) name: String,
        pub(crate) path: PathBuf,
        pub(crate) comment: String,
    }

    pub(crate) fn list_shares(_host: &str) -> io::Result<Vec<Share>> {
        Ok(Vec::new())
    }
}

#[cfg(windows)]
pub(crate) use imp::list_shares;
#[cfg(not(windows))]
pub(crate) use stub::list_shares;
