//! Manual smoke tests. Set RUFDIR_TEST_VIDEO (and optionally RUFDIR_TEST_VIDEO_2) to a local
//! video file to verify that Media Foundation opens, positions and actually draws frames.

use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::thread::sleep;
use std::time::Duration;

use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetBitmapBits,
    GetDC, ReleaseDC, SelectObject, SRCCOPY,
};
use windows::Win32::UI::WindowsAndMessaging::GetDesktopWindow;

use super::MfPlayer;

fn describe(player: &MfPlayer) {
    unsafe {
        let mut width = 0u32;
        let mut height = 0u32;
        let _ = player._engine.GetNativeVideoSize(Some(&mut width), Some(&mut height));
        let code = player
            ._engine
            .GetError()
            .map(|error| error.GetErrorCode())
            .unwrap_or(0);
        println!(
            "describe: native={width}x{height} aspect={} ready={} error={code}",
            player.aspect_ratio(),
            player._engine.GetReadyState()
        );
    }
}

fn sampled_colors(window: windows::Win32::Foundation::HWND, width: i32, height: i32) -> usize {
    unsafe {
        let dc = GetDC(window);
        let mem = CreateCompatibleDC(dc);
        let bitmap = CreateCompatibleBitmap(dc, width, height);
        let old = SelectObject(mem, bitmap);
        let _ = BitBlt(mem, 0, 0, width, height, dc, 0, 0, SRCCOPY);
        let mut bits = vec![0u8; (width * height * 4) as usize];
        let read = GetBitmapBits(bitmap, bits.len() as i32, bits.as_mut_ptr().cast());
        let mut unique = std::collections::HashSet::new();
        for y in (0..height).step_by(8) {
            for x in (0..width).step_by(8) {
                let index = ((y * width + x) * 4) as usize;
                unique.insert((bits[index], bits[index + 1], bits[index + 2]));
            }
        }
        println!("capture read={read} unique_colors={}", unique.len());
        SelectObject(mem, old);
        DeleteObject(bitmap);
        DeleteDC(mem);
        ReleaseDC(window, dc);
        unique.len()
    }
}

fn wait_ready(player: &MfPlayer) {
    for _ in 0..60 {
        if unsafe { player._engine.GetReadyState() } >= 2 {
            break;
        }
        sleep(Duration::from_millis(100));
    }
}

#[test]
fn register_lav_from_env() {
    if std::env::var("RUFDIR_TEST_LAV_REG").is_err() {
        return;
    }
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("resources/lavfilters");
    let unregister = std::env::var("RUFDIR_TEST_LAV_UNREG").is_ok();
    let function = if unregister {
        windows::core::s!("DllUnregisterServer")
    } else {
        windows::core::s!("DllRegisterServer")
    };
    unsafe {
        for name in ["LAVSplitter.ax", "LAVVideo.ax", "LAVAudio.ax"] {
            let path: Vec<u16> = dir
                .join(name)
                .as_os_str()
                .encode_wide()
                .chain(std::iter::once(0))
                .collect();
            let library = LoadLibraryW(windows::core::PCWSTR::from_raw(path.as_ptr())).unwrap();
            let address =
                GetProcAddress(library, function).expect("registration export missing");
            let call: unsafe extern "system" fn() -> i32 = std::mem::transmute(address);
            println!("{name} register hr=0x{:08X}", call() as u32);
        }
    }
}

#[test]
fn lav_com_create_from_env() {
    if std::env::var("RUFDIR_TEST_LAV_COM").is_err() {
        return;
    }
    use windows::core::GUID;
    use windows::Win32::Media::DirectShow::IBaseFilter;
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
    super::init_com();
    let filters = [
        ("splitter", GUID::from_u128(0x171252a0_8820_4afe_9df8_5c92b2d66b04)),
        ("source", GUID::from_u128(0xb98d13e7_55db_4385_a33d_09fd1ba26338)),
        ("video", GUID::from_u128(0xee30215d_164f_4a92_a4eb_9d4c13390f9f)),
        ("audio", GUID::from_u128(0xe8e73b6b_4cb3_44a4_be99_4f7bcb96e491)),
    ];
    for (name, guid) in filters {
        let result: windows::core::Result<IBaseFilter> =
            unsafe { CoCreateInstance(&guid, None, CLSCTX_INPROC_SERVER) };
        println!("{name} created={} error={:?}", result.is_ok(), result.err());
    }
}

#[test]
fn lav_source_pins_from_env() {
    if std::env::var("RUFDIR_TEST_LAV_PINS").is_err() {
        return;
    }
    let Ok(path) = std::env::var("RUFDIR_TEST_VIDEO") else {
        return;
    };
    use windows::core::{ComInterface, GUID, PCWSTR};
    use windows::Win32::Media::DirectShow::{IBaseFilter, IEnumPins, IFileSourceFilter};
    use windows::Win32::System::Com::{CoTaskMemFree, CoCreateInstance, CLSCTX_INPROC_SERVER};
    super::init_com();
    let source: IBaseFilter = unsafe {
        CoCreateInstance(
            &GUID::from_u128(0xb98d13e7_55db_4385_a33d_09fd1ba26338),
            None,
            CLSCTX_INPROC_SERVER,
        )
    }
    .expect("create LAV source");
    let file: IFileSourceFilter = source.cast().expect("cast source to file source");
    let wide: Vec<u16> = Path::new(&path)
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    unsafe { file.Load(PCWSTR::from_raw(wide.as_ptr()), None) }.expect("load source file");
    let pins: IEnumPins = unsafe { source.EnumPins() }.expect("enum pins");
    let mut slot = [None];
    loop {
        let mut fetched = 0u32;
        if unsafe { pins.Next(&mut slot, Some(&mut fetched)) }.is_err() || fetched == 0 {
            break;
        }
        let Some(pin) = slot[0].take() else {
            break;
        };
        let id = unsafe { pin.QueryId() }.expect("pin id");
        let text = unsafe { PCWSTR::from_raw(id.0).to_string() }.unwrap_or_default();
        unsafe { CoTaskMemFree(Some(id.0.cast())) } ;
        let direction = unsafe { pin.QueryDirection() }.expect("pin direction");
        println!("pin id={text} direction={:?}", direction);
    }
}

#[test]
fn lav_directshow_audio_from_env() {
    let Ok(path) = std::env::var("RUFDIR_TEST_AUDIO") else {
        return;
    };
    use super::directshow::DshowPlayer;
    super::init_com();
    let owner = unsafe { GetDesktopWindow() }.0 as isize;
    let rect = egui::Rect::from_min_size(
        egui::pos2(0.0, 0.0),
        egui::Vec2::new(320.0, 240.0),
    );
    let mut player = DshowPlayer::open(Path::new(&path), owner, rect, rect, 1.0)
        .unwrap_or_else(|error| panic!("lav audio open failed: {error}"));
    assert!(player.is_audio_only(), "audio graph must not create a video renderer");
    assert!(player.duration_secs() > 0.0, "audio duration is zero");
    assert!(player.set_volume(0.5), "audio graph has no volume control");
    assert!(player.play(), "lav audio play failed");
    player.poll();
    player.hide();
}

#[test]
fn lav_directshow_from_env() {
    if std::env::var("RUFDIR_TEST_LAV_DS").is_err() {
        return;
    }
    let Ok(path) = std::env::var("RUFDIR_TEST_VIDEO") else {
        return;
    };
    use super::directshow::DshowPlayer;
    super::init_com();
    let owner = unsafe { GetDesktopWindow() }.0 as isize;
    let rect = egui::Rect::from_min_size(
        egui::pos2(0.0, 0.0),
        egui::Vec2::new(640.0, 360.0),
    );
    let mut player = DshowPlayer::open(Path::new(&path), owner, rect, rect, 1.0)
        .unwrap_or_else(|error| panic!("lav open failed: {error}"));
    player
        .place(rect, rect, 1.0, owner)
        .unwrap_or_else(|error| panic!("lav place failed: {error}"));
    assert!(player.play(), "lav play failed");
    for _ in 0..30 {
        player.poll();
        if player.duration_secs() > 0.0 && (player.aspect_ratio() - 16.0 / 9.0).abs() > 0.001 {
            break;
        }
        sleep(Duration::from_millis(100));
    }
    println!(
        "lav: duration={} aspect={} playing={} position={}",
        player.duration_secs(),
        player.aspect_ratio(),
        player.is_playing(),
        player.position_secs()
    );
    assert!(player.duration_secs() > 0.0, "lav duration is zero");
    assert!(player.is_playing(), "lav graph is not running");
}

#[test]
fn open_and_place_video_from_env() {
    let Ok(path) = std::env::var("RUFDIR_TEST_VIDEO") else {
        return;
    };
    super::init_com();
    let owner = unsafe { GetDesktopWindow() }.0 as isize;
    let rect = egui::Rect::from_min_size(
        egui::pos2(0.0, 0.0),
        egui::Vec2::new(640.0, 360.0),
    );
    let mut player = match MfPlayer::open(Path::new(&path), owner, rect, rect, 1.0) {
        Ok(player) => player,
        Err(error) => panic!("open failed: {error}"),
    };
    player.place(rect, rect, 1.0, owner).expect("place failed");
    describe(&player);
    assert!(player.play(), "play failed");
    wait_ready(&player);
    describe(&player);
    sleep(Duration::from_millis(500));
    let first = sampled_colors(player.window, 640, 360);

    drop(player);
    let second_path = std::env::var("RUFDIR_TEST_VIDEO_2").unwrap_or(path);
    let mut player =
        MfPlayer::open(Path::new(&second_path), owner, rect, rect, 1.0).expect("reopen failed");
    player.place(rect, rect, 1.0, owner).expect("replace failed");
    describe(&player);
    assert!(player.play(), "replay failed");
    wait_ready(&player);
    describe(&player);
    sleep(Duration::from_millis(500));
    let second = sampled_colors(player.window, 640, 360);

    assert!(first > 8, "first video rendered no frames");
    assert!(second > 8, "second video rendered no frames");
}

#[test]
fn system_volume_is_in_range() {
    super::init_com();
    let volume = super::system_volume();
    assert!((0.0..=1.0).contains(&volume));
}

#[test]
fn directshow_volume_uses_logarithmic_db_scale() {
    // IBasicAudio is 1/100 dB: full volume is 0, silence is -10000. A linear mapping would
    // turn a 50% slider into -50 dB (inaudible); 20*log10 keeps 50% near -6 dB.
    let full = super::directshow::volume_to_directshow(1.0);
    let half = super::directshow::volume_to_directshow(0.5);
    let silent = super::directshow::volume_to_directshow(0.0);
    assert_eq!(full, 0, "full volume must be 0 dB");
    assert_eq!(silent, -10_000, "zero volume must be silence");
    assert!(
        (-700..=-550).contains(&half),
        "50% should map to about -6 dB (1/100 dB), got {half}"
    );
    assert!(half > -10_000 + 9_000, "50% must not be near silence");
    assert!(
        super::directshow::volume_to_directshow(0.25) < half
            && half < super::directshow::volume_to_directshow(0.75),
        "volume must increase monotonically"
    );
}
