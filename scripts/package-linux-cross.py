#!/usr/bin/env python3
"""Assemble the X11/XWayland Linux release assets from cross-built binaries.

Typical use on Windows after building with cargo-zigbuild:

  cargo zigbuild --release --locked --no-default-features \
      --target x86_64-unknown-linux-gnu.2.28 --target-dir target/linux-cross
  cargo zigbuild --release --locked --no-default-features --features gui \
      --target x86_64-unknown-linux-gnu.2.28 --target-dir target/linux-gui-cross
  python scripts/package-linux-cross.py

Native Linux builds should use scripts/package-linux.sh (cargo-deb) instead.
"""
from __future__ import annotations

import argparse
import gzip
import hashlib
import io
import re
import sys
import tarfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
VERSION = re.search(
    r'^version = "([^"]+)"', (ROOT / "Cargo.toml").read_text(encoding="utf-8"), re.M
).group(1)
ARCH = "amd64"
MACHINE = "x86_64"
STAGE_NAME = f"landrop-{VERSION}-linux-{MACHINE}"
DEFAULT_GUI = ROOT / f"target/linux-gui-cross/x86_64-unknown-linux-gnu/release/landrop"
DEFAULT_CLI = ROOT / f"target/linux-cross/x86_64-unknown-linux-gnu/release/landrop"
DIST = ROOT / "dist"
DIST.mkdir(exist_ok=True)


def install_script() -> bytes:
    text = (ROOT / "scripts/package-linux.sh").read_text(encoding="utf-8")
    match = re.search(r"<<'INSTALL_EOF'\n(.*?)\nINSTALL_EOF\n", text, re.S)
    if not match:
        raise SystemExit("install.sh heredoc missing from scripts/package-linux.sh")
    return (match.group(1).replace("\r\n", "\n") + "\n").encode("utf-8")


def gzip_bytes(raw: bytes) -> bytes:
    out = io.BytesIO()
    with gzip.GzipFile(fileobj=out, mode="wb", mtime=0, compresslevel=9) as gz:
        gz.write(raw)
    return out.getvalue()


def tar_gz(entries: list[tuple[str, bytes | None, int]]) -> bytes:
    raw = io.BytesIO()
    with tarfile.open(fileobj=raw, mode="w", format=tarfile.GNU_FORMAT) as tar:
        for name, data, mode in entries:
            info = tarfile.TarInfo(name)
            info.mode = mode
            info.uid = info.gid = 0
            info.uname = info.gname = "root"
            info.mtime = 0
            if data is None:
                info.type = tarfile.DIRTYPE
                info.size = 0
                tar.addfile(info)
            else:
                info.type = tarfile.REGTYPE
                info.size = len(data)
                tar.addfile(info, io.BytesIO(data))
    return gzip_bytes(raw.getvalue())


def ar_member(name: str, data: bytes) -> bytes:
    header = (
        f"{name:<16}{0:<12}{0:<6}{0:<6}{0o100644:<8o}{len(data):<10}`\n"
    ).encode("ascii")
    assert len(header) == 60
    return header + data + (b"\n" if len(data) % 2 else b"")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--gui", type=Path, default=DEFAULT_GUI, help="cross-built desktop ELF")
    parser.add_argument("--headless", type=Path, default=DEFAULT_CLI, help="cross-built headless ELF")
    args = parser.parse_args()
    gui_path = args.gui.resolve()
    cli_path = args.headless.resolve()
    for required in (gui_path, cli_path):
        if not required.exists():
            raise SystemExit(f"missing binary: {required}")

    screenshots = {
        path.name: path.read_bytes()
        for path in sorted((ROOT / "docs/screenshots").glob("*.png"))
    }
    svg = (ROOT / "assets/icons/landrop.svg").read_bytes()

    portable: list[tuple[str, bytes | None, int]] = [
        (f"{STAGE_NAME}/", None, 0o755),
        (f"{STAGE_NAME}/landrop", gui_path.read_bytes(), 0o755),
        (f"{STAGE_NAME}/landrop-headless", cli_path.read_bytes(), 0o755),
        (f"{STAGE_NAME}/README.md", (ROOT / "README.md").read_bytes(), 0o644),
        (f"{STAGE_NAME}/LICENSE", (ROOT / "LICENSE").read_bytes(), 0o644),
        (f"{STAGE_NAME}/landrop.desktop", (ROOT / "assets/landrop.desktop").read_bytes(), 0o644),
        (f"{STAGE_NAME}/landrop.svg", svg, 0o644),
        (f"{STAGE_NAME}/install.sh", install_script(), 0o755),
        (f"{STAGE_NAME}/docs/", None, 0o755),
        (f"{STAGE_NAME}/docs/screenshots/", None, 0o755),
    ]
    portable += [
        (f"{STAGE_NAME}/docs/screenshots/{name}", data, 0o644)
        for name, data in screenshots.items()
    ]
    tarball = DIST / f"{STAGE_NAME}.tar.gz"
    tarball.write_bytes(tar_gz(portable))

    readme = (ROOT / "README.md").read_bytes()
    mit = (ROOT / "LICENSE").read_bytes()
    ofl = (ROOT / "assets/fonts/OFL.txt").read_bytes()
    copyright_text = (
        b"LanDrop is distributed under the MIT License:\n\n" + mit
        + b"\n\n------------------------------------------------------------\n\n"
        + b"The desktop application bundles a subset of Noto Sans SC under the\n"
        + b"SIL Open Font License 1.1:\n\n" + ofl
    )
    data_files: list[tuple[str, bytes, int]] = [
        ("usr/bin/landrop", gui_path.read_bytes(), 0o755),
        ("usr/share/applications/landrop.desktop", (ROOT / "assets/landrop.desktop").read_bytes(), 0o644),
        ("usr/share/icons/hicolor/scalable/apps/landrop.svg", svg, 0o644),
        ("usr/share/doc/landrop/README.md", readme, 0o644),
        ("usr/share/doc/landrop/LICENSE", mit, 0o644),
        ("usr/share/doc/landrop/copyright", copyright_text, 0o644),
    ]
    for name, data in screenshots.items():
        data_files.append((f"usr/share/doc/landrop/docs/screenshots/{name}", data, 0o644))

    dirs = {
        ".", "usr", "usr/bin", "usr/share", "usr/share/applications", "usr/share/icons",
        "usr/share/icons/hicolor", "usr/share/icons/hicolor/scalable",
        "usr/share/icons/hicolor/scalable/apps", "usr/share/doc", "usr/share/doc/landrop",
        "usr/share/doc/landrop/docs", "usr/share/doc/landrop/docs/screenshots",
    }
    data_entries: list[tuple[str, bytes | None, int]] = [("./", None, 0o755)]
    for directory in sorted(dirs - {"."}):
        data_entries.append((f"./{directory}/", None, 0o755))
    data_entries += [(f"./{rel}", data, mode) for rel, data, mode in data_files]
    data_tar = tar_gz(data_entries)

    md5sums = "".join(
        f"{hashlib.md5(data).hexdigest()}  {rel}\n" for rel, data, _ in data_files
    ).encode("ascii")
    installed_kib = (sum(len(data) for _, data, _ in data_files) + 1023) // 1024
    control = f"""Package: landrop
Version: {VERSION}
Architecture: {ARCH}
Maintainer: LanDrop contributors
Installed-Size: {installed_kib}
Depends: libc6 (>= 2.28), libx11-6, libxcursor1, libxi6, libxrandr2, libxkbcommon0, libxkbcommon-x11-0, libegl1, libgl1, xdg-utils
Section: net
Priority: optional
Homepage: https://github.com/xiaocheng121380/LanDrop
Description: lightweight LAN file sharing with a desktop window and browser UI
 LanDrop shares folders on the local network. Open the displayed HTTP address
 from any device on the same LAN to browse, download and, when enabled, upload
 files. It starts by sharing the directory it was launched from and remembers
 folders added through its desktop window or local admin page.
 .
 This locally built package uses the X11/XWayland backend; packages built by
 the GitHub Actions workflow use the default native Wayland + X11 features.
""".encode("utf-8")
    control_tar = tar_gz([
        ("./", None, 0o755),
        ("./control", control, 0o644),
        ("./md5sums", md5sums, 0o644),
    ])
    deb = b"!<arch>\n" + b"".join(
        ar_member(name, data)
        for name, data in [
            ("debian-binary", b"2.0\n"),
            ("control.tar.gz", control_tar),
            ("data.tar.gz", data_tar),
        ]
    )
    deb_path = DIST / f"landrop_{VERSION}_{ARCH}.deb"
    deb_path.write_bytes(deb)

    for path in (tarball, deb_path):
        print(f"created {path.relative_to(ROOT)}  {path.stat().st_size:,} bytes  sha256={hashlib.sha256(path.read_bytes()).hexdigest()}")
    print("desktop binary sha256:", hashlib.sha256(gui_path.read_bytes()).hexdigest())
    print("headless binary sha256:", hashlib.sha256(cli_path.read_bytes()).hexdigest())
    return 0


if __name__ == "__main__":
    sys.exit(main())
