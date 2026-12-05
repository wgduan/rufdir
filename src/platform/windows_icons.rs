#[cfg(windows)]
mod imp {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    const SHGFI_ICON: u32 = 0x0000_0100;
    const SHGFI_SMALLICON: u32 = 0x0000_0001;
    const SHGFI_LARGEICON: u32 = 0x0000_0000;

    #[repr(C)]
    struct IconInfo {
        f_icon: i32,
        x_hotspot: u32,
        y_hotspot: u32,
        hbm_mask: isize,
        hbm_color: isize,
    }

    #[repr(C)]
    struct Bitmap {
        bm_type: i32,
        bm_width: i32,
        bm_height: i32,
        bm_width_bytes: i32,
        bm_planes: u16,
        bm_bits_pixel: u16,
        bm_bits: *mut c_void,
    }

    #[repr(C)]
    pub(crate) struct BitmapInfoHeader {
        pub(crate) bi_size: u32,
        pub(crate) bi_width: i32,
        pub(crate) bi_height: i32,
        pub(crate) bi_planes: u16,
        pub(crate) bi_bit_count: u16,
        pub(crate) bi_compression: u32,
        pub(crate) bi_size_image: u32,
        pub(crate) bi_x_pels_per_meter: i32,
        pub(crate) bi_y_pels_per_meter: i32,
        pub(crate) bi_clr_used: u32,
        pub(crate) bi_clr_important: u32,
    }

    #[repr(C)]
    struct ShellFileInfoW {
        h_icon: isize,
        i_icon: i32,
        dw_attributes: u32,
        sz_display_name: [u16; 260],
        sz_type_name: [u16; 80],
    }

    #[link(name = "shell32")]
    extern "system" {
        fn SHGetFileInfoW(
            path: *const u16,
            attributes: u32,
            info: *mut ShellFileInfoW,
            size: u32,
            flags: u32,
        ) -> isize;
    }

    #[link(name = "user32")]
    extern "system" {
        fn DestroyIcon(icon: isize) -> i32;
        fn GetIconInfo(icon: isize, info: *mut IconInfo) -> i32;
        pub(crate) fn GetDC(window: isize) -> isize;
        pub(crate) fn ReleaseDC(window: isize, dc: isize) -> i32;
    }

    #[link(name = "gdi32")]
    extern "system" {
        fn GetObjectW(object: isize, size: i32, out: *mut c_void) -> i32;
        pub(crate) fn GetDIBits(
            dc: isize,
            bitmap: isize,
            start: u32,
            count: u32,
            bits: *mut c_void,
            info: *mut BitmapInfoHeader,
            usage: u32,
        ) -> i32;
        pub(crate) fn DeleteObject(object: isize) -> i32;
    }

    /// Read a 32-bpp DIB section into bottom-up RGBA bytes. Consumes and deletes `bitmap`.
    pub(crate) fn bitmap_rgba(bitmap: isize) -> Option<(Vec<u8>, usize, usize)> {
        let mut info: Bitmap = unsafe { std::mem::zeroed() };
        let got = unsafe {
            GetObjectW(
                bitmap,
                std::mem::size_of::<Bitmap>() as i32,
                &mut info as *mut Bitmap as *mut c_void,
            )
        };
        if got == 0 || bitmap == 0 || info.bm_width <= 0 || info.bm_height <= 0 {
            unsafe {
                if bitmap != 0 {
                    DeleteObject(bitmap);
                }
            }
            return None;
        }

        let width = info.bm_width as usize;
        let height = info.bm_height as usize;
        if width > 4096 || height > 4096 {
            unsafe {
                DeleteObject(bitmap);
            }
            return None;
        }
        let mut header: BitmapInfoHeader = unsafe { std::mem::zeroed() };
        header.bi_size = std::mem::size_of::<BitmapInfoHeader>() as u32;
        header.bi_width = width as i32;
        header.bi_height = -(height as i32);
        header.bi_planes = 1;
        header.bi_bit_count = 32;
        header.bi_compression = 0;
        header.bi_size_image = (width * height * 4) as u32;

        let mut bgra = vec![0u8; width * height * 4];
        let dc = unsafe { GetDC(0) };
        let copied = unsafe {
            GetDIBits(
                dc,
                bitmap,
                0,
                height as u32,
                bgra.as_mut_ptr() as *mut c_void,
                &mut header,
                0,
            )
        };
        unsafe {
            if dc != 0 {
                ReleaseDC(0, dc);
            }
            DeleteObject(bitmap);
        }
        if copied == 0 {
            return None;
        }

        let mut rgba = vec![0u8; width * height * 4];
        for index in 0..width * height {
            let source = index * 4;
            rgba[source] = bgra[source + 2];
            rgba[source + 1] = bgra[source + 1];
            rgba[source + 2] = bgra[source];
            rgba[source + 3] = bgra[source + 3];
        }
        Some((rgba, width, height))
    }

    fn icon_rgba_sized(path: &Path, size_flag: u32) -> Option<(Vec<u8>, usize, usize)> {
        let wide: Vec<u16> = path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let mut shell_info: ShellFileInfoW = unsafe { std::mem::zeroed() };
        let result = unsafe {
            SHGetFileInfoW(
                wide.as_ptr(),
                0,
                &mut shell_info,
                std::mem::size_of::<ShellFileInfoW>() as u32,
                SHGFI_ICON | size_flag,
            )
        };
        if result == 0 || shell_info.h_icon == 0 {
            return None;
        }

        let icon = shell_info.h_icon;
        let mut icon_info: IconInfo = unsafe { std::mem::zeroed() };
        if unsafe { GetIconInfo(icon, &mut icon_info) } == 0 {
            unsafe {
                DestroyIcon(icon);
            }
            return None;
        }

        let bitmap = icon_info.hbm_color;
        let rgba = bitmap_rgba(bitmap);
        unsafe {
            if icon_info.hbm_mask != 0 {
                DeleteObject(icon_info.hbm_mask);
            }
            DestroyIcon(icon);
        }
        rgba
    }

    /// 32x32 icon for a large, centered display (unsupported / folder previews).
    pub fn large_icon_rgba(path: &Path) -> Option<(Vec<u8>, usize, usize)> {
        icon_rgba_sized(path, SHGFI_LARGEICON)
    }

    pub fn icon_rgba(path: &Path) -> Option<(Vec<u8>, usize, usize)> {
        icon_rgba_sized(path, SHGFI_SMALLICON)
    }
}

#[cfg(not(windows))]
mod imp {
    use std::path::Path;

    pub fn icon_rgba(_path: &Path) -> Option<(Vec<u8>, usize, usize)> {
        None
    }

    pub fn large_icon_rgba(_path: &Path) -> Option<(Vec<u8>, usize, usize)> {
        None
    }
}

pub(crate) use imp::*;
