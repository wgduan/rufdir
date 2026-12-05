#[cfg(windows)]
mod imp {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;
    use std::ptr::null_mut;

    use crate::windows_icons;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Guid {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }

    const IID_ISHELL_ITEM: Guid = Guid {
        data1: 0x4382_6d1e,
        data2: 0xe718,
        data3: 0x42ee,
        data4: [0xbc, 0x55, 0xa1, 0xe2, 0x61, 0xc3, 0x7b, 0xfe],
    };
    const IID_ISHELL_ITEM_IMAGE_FACTORY: Guid = Guid {
        data1: 0xbcc1_8b79,
        data2: 0xba16,
        data3: 0x442f,
        data4: [0x80, 0xc4, 0x8a, 0x59, 0xc3, 0x0c, 0x46, 0x3b],
    };
    const SIIGBF_BIGGERSIZEOK: u32 = 0x0000_0001;
    const SIIGBF_THUMBNAILONLY: u32 = 0x0000_0008;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Size {
        cx: i32,
        cy: i32,
    }

    #[repr(C)]
    struct UnknownVtbl {
        query_interface: unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> i32,
        add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
        release: unsafe extern "system" fn(*mut c_void) -> u32,
    }

    #[repr(C)]
    struct FactoryVtbl {
        unknown: UnknownVtbl,
        get_image: unsafe extern "system" fn(*mut c_void, Size, u32, *mut isize) -> i32,
    }

    #[link(name = "ole32")]
    extern "system" {
        fn CoInitializeEx(reserved: *mut c_void, co_init: u32) -> i32;
        fn CoUninitialize();
    }

    #[link(name = "shell32")]
    extern "system" {
        fn SHCreateItemFromParsingName(
            path: *const u16,
            bind_ctx: *mut c_void,
            riid: *const Guid,
            out: *mut *mut c_void,
        ) -> i32;
    }

    struct ComGuard(bool);

    impl Drop for ComGuard {
        fn drop(&mut self) {
            if self.0 {
                unsafe {
                    CoUninitialize();
                }
            }
        }
    }

    fn shell_thumbnail_rgba(path: &Path, max_edge: u32) -> Option<(Vec<u8>, usize, usize)> {
        let wide: Vec<u16> = path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let mut item: *mut c_void = null_mut();
        let hr = unsafe {
            SHCreateItemFromParsingName(
                wide.as_ptr(),
                null_mut(),
                &IID_ISHELL_ITEM,
                &mut item,
            )
        };
        if hr < 0 || item.is_null() {
            return None;
        }

        let item_vtbl = unsafe { *(item as *const *const UnknownVtbl) };
        let mut factory: *mut c_void = null_mut();
        let hr = unsafe {
            ((*item_vtbl).query_interface)(
                item,
                &IID_ISHELL_ITEM_IMAGE_FACTORY,
                &mut factory,
            )
        };
        unsafe {
            ((*item_vtbl).release)(item);
        }
        if hr < 0 || factory.is_null() {
            return None;
        }

        let factory_vtbl = unsafe { *(factory as *const *const FactoryVtbl) };
        let mut bitmap = 0isize;
        let size = Size {
            cx: max_edge as i32,
            cy: max_edge as i32,
        };
        let hr = unsafe {
            ((*factory_vtbl).get_image)(
                factory,
                size,
                SIIGBF_THUMBNAILONLY | SIIGBF_BIGGERSIZEOK,
                &mut bitmap,
            )
        };
        unsafe {
            ((*factory_vtbl).unknown.release)(factory);
        }
        if hr < 0 || bitmap == 0 {
            return None;
        }
        windows_icons::bitmap_rgba(bitmap)
    }

    /// Real shell thumbnail only. Returns None when the shell has no thumbnail provider for the
    /// type, so callers can show an icon + file details instead of a 16x16 icon as a fake preview.
    pub(crate) fn thumbnail_only_rgba(
        path: &Path,
        max_edge: u32,
    ) -> Option<(Vec<u8>, usize, usize)> {
        let hr = unsafe { CoInitializeEx(null_mut(), 0x0000_0002) };
        if hr < 0 && hr != 0x8001_0106u32 as i32 {
            return None;
        }
        let _guard = ComGuard(hr == 0);
        let result = shell_thumbnail_rgba(path, max_edge)?;
        // Some shell extensions ignore THUMBNAILONLY and hand back a 16/32px icon. A real
        // thumbnail is at least 64px on either edge; anything smaller is not usable content.
        if result.1 < 64 && result.2 < 64 {
            return None;
        }
        Some(result)
    }

    /// Thumbnail for recognized image/video files, falling back to the associated small icon.
    pub(crate) fn thumbnail_rgba(path: &Path, max_edge: u32) -> Option<(Vec<u8>, usize, usize)> {
        thumbnail_only_rgba(path, max_edge).or_else(|| windows_icons::icon_rgba(path))
    }
}

#[cfg(not(windows))]
mod imp {
    use std::path::Path;

    pub(crate) fn thumbnail_rgba(_path: &Path, _max_edge: u32) -> Option<(Vec<u8>, usize, usize)> {
        None
    }

    pub(crate) fn thumbnail_only_rgba(
        _path: &Path,
        _max_edge: u32,
    ) -> Option<(Vec<u8>, usize, usize)> {
        None
    }
}

pub(crate) use imp::*;
