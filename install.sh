#!/usr/bin/env bash
set -euo pipefail

REPO="Aokiro112/Game-Tracker"
APP_NAME="universal-gaming-companion"
BIN_DIR="${UGC_INSTALL_DIR:-$HOME/.local/bin}"
APP_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
ICON_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/icons/hicolor/128x128/apps"

FROM_SOURCE=0
UNINSTALL=0
VERSION="${UGC_VERSION:-latest}"

usage() {
  cat <<EOF
Universal Gaming Companion — Linux Installer

Usage:
  curl -fsSL https://raw.githubusercontent.com/${REPO}/main/install.sh | bash
  curl -fsSL https://raw.githubusercontent.com/${REPO}/main/install.sh | bash -s -- [options]

Options:
  --from-source    Clone repository and build locally (requires rustc/cargo, node/npm, webkit2gtk-4.1)
  --version TAG    Install a specific release tag (e.g. v0.1.0)
  --uninstall      Remove installed binary, desktop entry, and icon (preserves user database)
  -h, --help       Show this help message
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --from-source)
      FROM_SOURCE=1
      shift
      ;;
    --uninstall)
      UNINSTALL=1
      shift
      ;;
    --version)
      VERSION="${2:-}"
      if [[ -z "$VERSION" ]]; then
        echo "Error: --version requires a tag argument (e.g. v0.1.0)." >&2
        exit 1
      fi
      shift 2
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "Unknown option: $1" >&2
      usage
      exit 1
      ;;
  esac
done

log() { printf '[ugc-install] %s\n' "$*"; }
err() { printf '[ugc-install] ERROR: %s\n' "$*" >&2; }

if [[ "$(uname -s)" != "Linux" ]]; then
  err "This script is for Linux. On Windows, run install.ps1 or use winget."
  exit 1
fi

if [[ "$UNINSTALL" -eq 1 ]]; then
  log "Removing installed files (user library/database is preserved)..."
  rm -f "$BIN_DIR/$APP_NAME"
  rm -f "$APP_DIR/$APP_NAME.desktop"
  rm -f "$ICON_DIR/$APP_NAME.png"
  command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$APP_DIR" >/dev/null 2>&1 || true
  command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -f -t "${XDG_DATA_HOME:-$HOME/.local/share}/icons/hicolor" >/dev/null 2>&1 || true
  log "Uninstalled successfully."
  exit 0
fi

TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT

install_desktop_assets() {
  local bin_path="$1"
  local desktop_src="$2"
  local icon_src="$3"

  mkdir -p "$BIN_DIR" "$APP_DIR" "$ICON_DIR"
  install -m 0755 "$bin_path" "$BIN_DIR/$APP_NAME"
  install -m 0644 "$icon_src" "$ICON_DIR/$APP_NAME.png"

  # Point Exec directly to the installed binary so GUI launchers work even if ~/.local/bin isn't in PATH
  sed "s|^Exec=.*|Exec=$BIN_DIR/$APP_NAME|" "$desktop_src" > "$APP_DIR/$APP_NAME.desktop"
  chmod 0644 "$APP_DIR/$APP_NAME.desktop"

  command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$APP_DIR" >/dev/null 2>&1 || true
  command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -f -t "${XDG_DATA_HOME:-$HOME/.local/share}/icons/hicolor" >/dev/null 2>&1 || true
}

build_from_source() {
  for cmd in git npm cargo; do
    if ! command -v "$cmd" >/dev/null 2>&1; then
      err "Building from source requires '$cmd', which was not found in PATH."
      exit 1
    fi
  done

  log "Cloning https://github.com/${REPO}.git ..."
  git clone --depth 1 "https://github.com/${REPO}.git" "$TMP_DIR/repo"
  cd "$TMP_DIR/repo"

  log "Building frontend..."
  npm ci
  npm run build

  log "Building Rust release binary (this may take a few minutes)..."
  cargo build --release --features tauri/custom-protocol -p "$APP_NAME"

  install_desktop_assets \
    "$TMP_DIR/repo/target/release/$APP_NAME" \
    "$TMP_DIR/repo/packaging/$APP_NAME.desktop" \
    "$TMP_DIR/repo/src-tauri/icons/icon.png"
}

check_runtime_deps() {
  if command -v ldd >/dev/null 2>&1 && [[ -x "$BIN_DIR/$APP_NAME" ]]; then
    if ldd "$BIN_DIR/$APP_NAME" 2>/dev/null | grep -q "not found"; then
      echo ""
      log "Warning: Some shared libraries were not found on your system:"
      ldd "$BIN_DIR/$APP_NAME" | grep "not found" || true
      echo "Install WebKitGTK 4.1 & GTK 3 for your distro:"
      echo "  Ubuntu/Debian: sudo apt install libwebkit2gtk-4.1-0 libgtk-3-0"
      echo "  Arch Linux:    sudo pacman -S webkit2gtk-4.1 gtk3"
      echo "  Fedora:        sudo dnf install webkit2gtk4.1 gtk3"
    fi
  fi
}

if [[ "$FROM_SOURCE" -eq 1 ]]; then
  build_from_source
else
  ARCH="$(uname -m)"
  if [[ "$ARCH" != "x86_64" && "$ARCH" != "amd64" ]]; then
    err "Prebuilt Linux binaries are currently x86_64 only (detected: $ARCH). Re-run with --from-source."
    exit 1
  fi

  if ! command -v curl >/dev/null 2>&1; then
    err "'curl' is required to download the release."
    exit 1
  fi

  if [[ "$VERSION" == "latest" ]]; then
    API_URL="https://api.github.com/repos/${REPO}/releases/latest"
  else
    API_URL="https://api.github.com/repos/${REPO}/releases/tags/${VERSION}"
  fi

  log "Checking GitHub Releases (${VERSION})..."
  RELEASE_JSON="$TMP_DIR/release.json"
  HTTP_CODE="$(curl -sSL -w '%{http_code}' -o "$RELEASE_JSON" "$API_URL" || true)"

  ASSET_URL=""
  if [[ "$HTTP_CODE" == "200" ]]; then
    ASSET_URL="$(grep -oE 'https://[^"]+universal-gaming-companion-linux-x86_64\.tar\.gz' "$RELEASE_JSON" | head -n 1 || true)"
  fi

  if [[ -z "$ASSET_URL" ]]; then
    if command -v git >/dev/null 2>&1 && command -v npm >/dev/null 2>&1 && command -v cargo >/dev/null 2>&1; then
      log "No prebuilt release found yet on GitHub (HTTP $HTTP_CODE). Falling back to --from-source..."
      build_from_source
    else
      err "No prebuilt release found on GitHub (HTTP $HTTP_CODE)."
      err "Publish a GitHub Release tag (e.g. v0.1.0), or install git + Node.js + Rust and run with --from-source."
      exit 1
    fi
  else
    log "Downloading $ASSET_URL ..."
    curl -fL --progress-bar "$ASSET_URL" -o "$TMP_DIR/ugc.tar.gz"
    mkdir -p "$TMP_DIR/extract"
    tar -xzf "$TMP_DIR/ugc.tar.gz" -C "$TMP_DIR/extract"

    install_desktop_assets \
      "$TMP_DIR/extract/$APP_NAME" \
      "$TMP_DIR/extract/$APP_NAME.desktop" \
      "$TMP_DIR/extract/icon.png"
  fi
fi

check_runtime_deps

log "Installed binary to:  $BIN_DIR/$APP_NAME"
log "Installed desktop to: $APP_DIR/$APP_NAME.desktop"

case ":$PATH:" in
  *":$BIN_DIR:"*) ;;
  *)
    echo ""
    log "Note: $BIN_DIR is not in your PATH. Add this to ~/.bashrc or ~/.zshrc:"
    echo "  export PATH=\"\$HOME/.local/bin:\$PATH\""
    ;;
esac

echo ""
log "Done! Launch 'Universal Gaming Companion' from your app menu or run: $BIN_DIR/$APP_NAME"
