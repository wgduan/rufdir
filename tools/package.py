#!/usr/bin/env python3
"""Build and package Rufdir into a versioned release zip.

Version layout: major.minor.serial.revision

- major:    set explicitly with --major when you decide on a big upgrade
- minor:    --bump-minor on each GitHub push (or --minor N to set it directly)
- serial:   incremented by 1 on every local packaging run (or --serial N)
- revision: set explicitly with --revision / --bump-revision when fixing a bug
            in an already released version

Reset rule: when the major version is raised, minor / serial / revision are all
reset to 0; when the minor version is raised, serial / revision are reset to 0.
A lowered or unchanged major/minor does not trigger a reset.

The version state is stored in package.version at the repository root.

On success both home pages are updated to link to that exact version's
GitHub Release asset; the zip stays in publish/ and is not copied into website/.
A self-contained debug build is also staged in publish/rufdir-debug/ so the
local log records detailed operations; it is NOT included in the release zip.
"""

from __future__ import annotations

import argparse
import os
import re
import shutil
import subprocess
import sys
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
VERSION_FILE = ROOT / "package.version"
RELEASE_DIR = ROOT / "target" / "release"
PUBLISH_DIR = ROOT / "publish"
EXTRACT_DIR = PUBLISH_DIR / "rufdir"
DEBUG_DIR = PUBLISH_DIR / "rufdir-debug"
EXE = RELEASE_DIR / "rufdir.exe"
DEBUG_EXE = ROOT / "target" / "debug" / "rufdir.exe"
# Shipped under a different name so extracting a new version over an old install
# never overwrites the user's own config.ini. The app copies it on first launch.
CONFIG_TEMPLATE = RELEASE_DIR / "config.ini"
CONFIG_TEMPLATE_ZIP_NAME = "rufdir/config.default.ini"
WEBSITE_DIR = ROOT / "website"
PAGES = (WEBSITE_DIR / "index.html", WEBSITE_DIR / "index.zh-CN.html")
RELEASE_URL_BASE = "https://github.com/wgduan/rufdir/releases/download"
DOWNLOAD_LINK_RE = re.compile(
    r'href="https://github\.com/wgduan/rufdir/releases/download/'
    r'v\d+\.\d+\.\d+\.\d+/Rufdir\.\d+\.\d+\.\d+\.\d+\.zip"'
)
EXPECTED_LINK_COUNT = 3

CLEAN_CONFIG_SIZE = 1575
EXPECTED_ENTRY_COUNT = 34
LANG_NAMES = ["en.json", "zh.json"]
LAV_NAMES = [
    "IntelQuickSyncDecoder.dll",
    "LAVAudio.ax",
    "LAVFilters.Dependencies.manifest",
    "LAVSplitter.ax",
    "LAVVideo.ax",
    "avcodec-lav-62.dll",
    "avfilter-lav-11.dll",
    "avformat-lav-62.dll",
    "avutil-lav-60.dll",
    "libbluray.dll",
    "swresample-lav-6.dll",
    "swscale-lav-9.dll",
]
THEME_NAMES = ["rust.json", "light.json", "dark.json", "ocean.json"]
ICON_NAMES = [
    "about.svg",
    "add-panel.svg",
    "bw.svg",
    "drive.svg",
    "favorites.svg",
    "folder.svg",
    "left-right.svg",
    "preview.svg",
    "refresh.svg",
    "remove-panel.svg",
    "setting.svg",
    "sidebar.svg",
    "star.svg",
    "up-down.svg",
]


def fail(message: str) -> "NoReturn":
    print(f"error: {message}", file=sys.stderr)
    raise SystemExit(1)


def read_version() -> list[int]:
    if not VERSION_FILE.is_file():
        fail(f"missing version state file: {VERSION_FILE}")
    text = VERSION_FILE.read_text(encoding="utf-8").strip()
    parts = text.split(".")
    if len(parts) != 4 or any(not part.isdigit() for part in parts):
        fail(f"invalid version state: {text!r} (expected major.minor.serial.revision)")
    return [int(part) for part in parts]


def compute_version(args: argparse.Namespace) -> list[int]:
    old_major, old_minor, _old_serial, _old_revision = read_version()
    major, minor = old_major, old_minor
    if args.major is not None:
        major = args.major
    if args.minor is not None:
        minor = args.minor
    if args.bump_minor:
        minor += 1

    # Reset lower segments when a higher segment is actually raised. Lowering or
    # keeping a segment unchanged leaves the rest of the version intact.
    serial, revision = 0, 0
    serial_reset = major > old_major or minor > old_minor
    if major > old_major:
        minor = 0  # a new major also resets minor
    if args.revision is not None:
        revision = args.revision
    if args.bump_revision:
        revision += 1
    # On a normal local build only serial advances; on a major/minor bump it starts at 0.
    serial = args.serial if args.serial is not None else (0 if serial_reset else _old_serial + 1)

    for name, value in (
        ("major", major),
        ("minor", minor),
        ("serial", serial),
        ("revision", revision),
    ):
        if value < 0:
            fail(f"{name} must be non-negative")
    return [major, minor, serial, revision]


def build_binaries(version: list[int]) -> None:
    cargo = shutil.which("cargo")
    if not cargo:
        fail("cargo not found in PATH")
    # The build happens before save_version, so pass the upcoming version explicitly to build.rs;
    # otherwise the exe would embed the previous version from package.version.
    env = os.environ.copy()
    label = ".".join(str(part) for part in version)
    env["RUFDIR_BUILD_VERSION"] = label
    # The debug build is staged beside the release package so a detailed log can be collected
    # without shipping debug symbols in the downloadable zip.
    print(f"building debug {label} ...")
    subprocess.run([cargo, "build"], cwd=ROOT, check=True, env=env)
    print(f"building release {label} ...")
    subprocess.run([cargo, "build", "--release"], cwd=ROOT, check=True, env=env)


def package_items() -> list[tuple[Path, str]]:
    items = [
        (EXE, "rufdir/rufdir.exe"),
        (CONFIG_TEMPLATE, CONFIG_TEMPLATE_ZIP_NAME),
    ]
    for icon in ICON_NAMES:
        items.append(
            (ROOT / "resources" / "icons" / icon, f"rufdir/resources/icons/{icon}")
        )
    for lang in LANG_NAMES:
        items.append((ROOT / "lang" / lang, f"rufdir/lang/{lang}"))
    for theme in THEME_NAMES:
        items.append((ROOT / "themes" / theme, f"rufdir/themes/{theme}"))
    for lav in LAV_NAMES:
        items.append((ROOT / "resources" / "lavfilters" / lav, f"rufdir/resources/lavfilters/{lav}"))

    for source, _ in items:
        if not source.is_file():
            fail(f"missing source file: {source}")

    config_bytes = CONFIG_TEMPLATE.read_bytes()
    if len(config_bytes) != CLEAN_CONFIG_SIZE:
        fail(
            f"config template must be {CLEAN_CONFIG_SIZE} bytes, got {len(config_bytes)}; "
            "restore the clean template before packaging"
        )
    if b"\r" in config_bytes:
        fail("config template contains CR; restore the clean LF template before packaging")
    return items


def create_zip(zip_path: Path, items: list[tuple[Path, str]]) -> None:
    PUBLISH_DIR.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(
        zip_path, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=9
    ) as archive:
        for source, name in items:
            archive.write(source, name)


def verify_zip(zip_path: Path, items: list[tuple[Path, str]]) -> None:
    expected = [name for _, name in items]
    with zipfile.ZipFile(zip_path) as archive:
        names = archive.namelist()
        if len(names) != EXPECTED_ENTRY_COUNT or set(names) != set(expected):
            fail(
                f"unexpected zip entries: {len(names)} entries, "
                f"expected {EXPECTED_ENTRY_COUNT}"
            )
        bad = archive.testzip()
        if bad is not None:
            fail(f"CRC check failed for {bad}")
        for source, name in items:
            if archive.read(name) != source.read_bytes():
                fail(f"zip content does not match source: {name}")


def extract_and_verify(zip_path: Path, items: list[tuple[Path, str]]) -> None:
    # config.ini in the extract dir is a local runtime config, not a shipped file
    # (the zip only carries config.default.ini). Keep it across refreshes.
    user_config = EXTRACT_DIR / "config.ini"
    saved_config = user_config.read_bytes() if user_config.is_file() else None
    if EXTRACT_DIR.exists():
        shutil.rmtree(EXTRACT_DIR)
    with zipfile.ZipFile(zip_path) as archive:
        archive.extractall(PUBLISH_DIR)
    if saved_config is not None:
        user_config.write_bytes(saved_config)
    for source, name in items:
        extracted = PUBLISH_DIR / name
        if not extracted.is_file() or extracted.read_bytes() != source.read_bytes():
            fail(f"extracted file does not match source: {name}")


def debug_items() -> list[tuple[Path, str]]:
    """Same files as the release package, but with the debug executable."""
    items = package_items()
    items[0] = (DEBUG_EXE, items[0][1])
    return items


def stage_debug_build(items: list[tuple[Path, str]]) -> None:
    """Refresh a self-contained debug folder in publish/, preserving its local config.ini."""
    if not DEBUG_EXE.is_file():
        fail(f"missing debug executable: {DEBUG_EXE}")
    user_config = DEBUG_DIR / "config.ini"
    saved_config = user_config.read_bytes() if user_config.is_file() else None
    # Overwrite in place instead of deleting the folder: Windows trash hooks can block rmtree,
    # and the runtime log / config should survive a repack.
    DEBUG_DIR.mkdir(parents=True, exist_ok=True)
    for source, name in items:
        relative = name[len("rufdir/") :]
        target = DEBUG_DIR / relative
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(source, target)
        if target.read_bytes() != source.read_bytes():
            fail(f"staged debug file does not match source: {relative}")
    if saved_config is not None:
        user_config.write_bytes(saved_config)


def save_version(version: list[int]) -> None:
    text = ".".join(str(part) for part in version) + "\n"
    with VERSION_FILE.open("w", encoding="utf-8", newline="\n") as handle:
        handle.write(text)


def publish_download(version: list[int]) -> None:
    """Point both home pages at the GitHub Release asset; keep the zip only in publish/."""
    label = ".".join(str(part) for part in version)
    href = f'href="{RELEASE_URL_BASE}/v{label}/Rufdir.{label}.zip"'
    for page in PAGES:
        text = page.read_text(encoding="utf-8")
        updated, count = DOWNLOAD_LINK_RE.subn(href, text)
        if count != EXPECTED_LINK_COUNT:
            fail(f"{page}: expected {EXPECTED_LINK_COUNT} download links, found {count}")
        with page.open("w", encoding="utf-8", newline="\n") as handle:
            handle.write(updated)
    print(f"website links: {href} ({EXPECTED_LINK_COUNT} links per page)")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--major", type=int, help="set the major version")
    parser.add_argument("--minor", type=int, help="set the minor version")
    parser.add_argument(
        "--bump-minor", action="store_true", help="increment minor (GitHub push)"
    )
    parser.add_argument("--serial", type=int, help="set the serial instead of +1")
    parser.add_argument("--revision", type=int, help="set the revision version")
    parser.add_argument(
        "--bump-revision", action="store_true", help="increment revision (bug fix)"
    )
    parser.add_argument("--no-build", action="store_true", help="skip cargo build")
    parser.add_argument(
        "--dry-run", action="store_true", help="print the planned file without changes"
    )
    args = parser.parse_args()

    version = compute_version(args)
    label = ".".join(str(part) for part in version)
    zip_path = PUBLISH_DIR / f"Rufdir.{label}.zip"

    if args.dry_run:
        print(f"dry run: {zip_path}")
        return

    if not args.no_build:
        build_binaries(version)
    items = package_items()
    create_zip(zip_path, items)
    verify_zip(zip_path, items)
    extract_and_verify(zip_path, items)
    stage_debug_build(debug_items())
    save_version(version)
    publish_download(version)

    print(f"package: {zip_path}")
    print(f"version: {label}")
    print(f"entries: {EXPECTED_ENTRY_COUNT} (CRC ok)")
    print(f"size: {zip_path.stat().st_size} bytes")
    print(f"test extract: {EXTRACT_DIR} (byte-identical)")
    print(f"debug build: {DEBUG_DIR / 'rufdir.exe'} ({EXPECTED_ENTRY_COUNT} files)")


if __name__ == "__main__":
    main()
