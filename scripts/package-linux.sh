#!/usr/bin/env bash
# Build a portable Linux tarball and a Debian/Ubuntu .deb package.
# Run on Linux (or in the GitHub Actions Ubuntu job):
#   bash scripts/package-linux.sh
set -euo pipefail

ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

VERSION="$(sed -n 's/^version = "\([^"]*\)"/\1/p' Cargo.toml | head -n 1)"
MACHINE="$(uname -m)"
case "$MACHINE" in
  x86_64|amd64) DEB_ARCH="amd64" ;;
  aarch64|arm64) DEB_ARCH="arm64" ;;
  *) DEB_ARCH="$MACHINE" ;;
esac

if ! command -v cargo-deb >/dev/null 2>&1; then
  echo "cargo-deb is required for the .deb package." >&2
  echo "Install it with: cargo install cargo-deb --locked" >&2
  exit 1
fi

echo "==> Building release binary"
cargo build --release --locked

echo "==> Building smaller headless (console-only) binary"
cargo build --release --locked --no-default-features --target-dir target/headless

echo "==> Building Debian package"
cargo deb --no-build

STAGE_NAME="landrop-${VERSION}-linux-${MACHINE}"
STAGE="dist/${STAGE_NAME}"
rm -rf "$STAGE"
mkdir -p "$STAGE" dist

cp target/release/landrop "$STAGE/landrop"
cp target/headless/release/landrop "$STAGE/landrop-headless"
cp README.md LICENSE "$STAGE/"
cp -r docs "$STAGE/"
cp assets/landrop.desktop "$STAGE/"
cp assets/icons/landrop.svg "$STAGE/landrop.svg"
chmod +x "$STAGE/landrop" "$STAGE/landrop-headless"

cat > "$STAGE/install.sh" <<'INSTALL_EOF'
#!/usr/bin/env bash
# Install LanDrop for the current user (no root required).
set -euo pipefail
SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
BIN_DIR="$HOME/.local/bin"
APP_DIR="$HOME/.local/share/applications"
ICON_DIR="$HOME/.local/share/icons/hicolor/scalable/apps"
mkdir -p "$BIN_DIR" "$APP_DIR" "$ICON_DIR"
install -m 755 "$SCRIPT_DIR/landrop" "$BIN_DIR/landrop"
install -m 755 "$SCRIPT_DIR/landrop-headless" "$BIN_DIR/landrop-headless"
install -m 644 "$SCRIPT_DIR/landrop.svg" "$ICON_DIR/landrop.svg"

# Point the menu entry at the absolute install path, quoting for desktop files.
BIN_PATH="$BIN_DIR/landrop"
BIN_PATH="${BIN_PATH//\\/\\\\}"
BIN_PATH="${BIN_PATH//\"/\\\"}"
sed "s|^Exec=.*|Exec=\"${BIN_PATH}\"|" "$SCRIPT_DIR/landrop.desktop" > "$APP_DIR/landrop.desktop"
chmod 644 "$APP_DIR/landrop.desktop"

echo "Installed LanDrop to $BIN_DIR/landrop"
echo "Start it with: $BIN_DIR/landrop"
echo "For a console-only server, use: $BIN_DIR/landrop-headless --headless --no-open"
echo "A menu entry named LanDrop was also installed. If ~/.local/bin is not in your PATH, use the full path."
INSTALL_EOF
chmod +x "$STAGE/install.sh"

echo "==> Creating portable tarball"
tar -C dist -czf "dist/${STAGE_NAME}.tar.gz" "$STAGE_NAME"

DEB_FILE="$(find target/debian -maxdepth 1 -type f -name "landrop_${VERSION}_${DEB_ARCH}.deb" -print -quit)"
if [ -z "$DEB_FILE" ]; then
  DEB_FILE="$(find target/debian -maxdepth 1 -type f -name 'landrop_*.deb' -print -quit)"
fi
if [ -z "$DEB_FILE" ]; then
  echo "cargo-deb did not produce a .deb in target/debian" >&2
  exit 1
fi
cp "$DEB_FILE" dist/

echo
echo "Packages created:"
ls -lh "dist/${STAGE_NAME}.tar.gz" "dist/$(basename "$DEB_FILE")"
