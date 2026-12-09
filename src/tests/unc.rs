//! UNC address parsing and network-server tab detection.

use crate::prelude::*;
use crate::*;

#[test]
fn unc_input_accepts_backslash_and_forward_slash_forms() {
    assert_eq!(
        normalize_unc_input(r"\\localhost").as_deref(),
        Some(r"\\localhost")
    );
    assert_eq!(
        normalize_unc_input("//localhost/share/dir").as_deref(),
        Some(r"\\localhost\share\dir")
    );
    assert_eq!(
        normalize_unc_input(r"  \\localhost\  ").as_deref(),
        Some(r"\\localhost\")
    );
    assert_eq!(normalize_unc_input(r"C:\work"), None);
}

#[test]
fn network_server_path_is_only_the_host_root() {
    assert!(is_network_server_path(Path::new(r"\\localhost")));
    assert!(is_network_server_path(Path::new(r"\\localhost\")));
    assert!(!is_network_server_path(Path::new(r"\\localhost\share")));
    assert!(!is_network_server_path(Path::new(r"\\?\UNC\host\share")));
    assert!(!is_network_server_path(Path::new(r"C:\work")));
}

#[test]
fn share_root_maps_back_to_the_server() {
    assert_eq!(
        unc_share_parent(Path::new(r"\\localhost\share")),
        Some(PathBuf::from(r"\\localhost"))
    );
    assert_eq!(
        unc_share_parent(Path::new(r"\\localhost\share\")),
        Some(PathBuf::from(r"\\localhost"))
    );
    assert_eq!(unc_share_parent(Path::new(r"\\localhost\share\dir")), None);
    assert_eq!(unc_share_parent(Path::new(r"\\localhost")), None);
}

#[test]
fn resolve_path_keeps_unc_addresses_absolute() {
    let base = Path::new(r"C:\work");
    assert_eq!(
        resolve_path(r"\\localhost", base),
        PathBuf::from(r"\\localhost")
    );
    assert_eq!(
        resolve_path("//localhost/share", base),
        PathBuf::from(r"\\localhost\share")
    );
}

#[test]
fn unc_server_root_opens_a_network_tab() {
    let tab = Tab::new(PathBuf::from(r"\\localhost"));
    assert_eq!(tab.source, TabSource::Network);
    assert_eq!(tab.title, r"\\localhost");
}
