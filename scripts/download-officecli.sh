#!/usr/bin/env bash
# Download OfficeCLI release binary into src-tauri/bin/ (not committed to git).
#
# Usage:
#   bash scripts/download-officecli.sh
#   OFFICECLI_VERSION=v1.0.103 bash scripts/download-officecli.sh

set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BIN_DIR="$ROOT/src-tauri/bin"
REPO="iOfficeAI/OfficeCLI"

pick_asset() {
  local os arch
  os="$(uname -s)"
  arch="$(uname -m)"
  case "$os" in
    Darwin)
      if [[ "$arch" == "arm64" || "$arch" == "aarch64" ]]; then
        echo "officecli-mac-arm64"
      else
        echo "officecli-mac-x64"
      fi
      ;;
    Linux)
      if [[ "$arch" == "aarch64" || "$arch" == "arm64" ]]; then
        echo "officecli-linux-arm64"
      else
        echo "officecli-linux-x64"
      fi
      ;;
    MINGW*|MSYS*|CYGWIN*)
      if [[ "$arch" == "aarch64" || "$arch" == "arm64" ]]; then
        echo "officecli-win-arm64.exe"
      else
        echo "officecli-win-x64.exe"
      fi
      ;;
    *)
      echo "Unsupported OS: $os" >&2
      exit 1
      ;;
  esac
}

ASSET="$(pick_asset)"
mkdir -p "$BIN_DIR"
DEST="$BIN_DIR/$ASSET"

if [[ -n "${OFFICECLI_VERSION:-}" ]]; then
  TAG="$OFFICECLI_VERSION"
else
  TAG="$(curl -fsSL "https://api.github.com/repos/$REPO/releases/latest" | grep '"tag_name"' | head -1 | sed 's/.*"tag_name": "\([^"]*\)".*/\1/')"
fi

URL="https://github.com/$REPO/releases/download/${TAG}/${ASSET}"
echo "Downloading OfficeCLI $TAG"
echo "  $URL"
echo "  -> $DEST"

curl -fsSL "$URL" -o "$DEST"
chmod +x "$DEST" 2>/dev/null || true

echo "Done. Verify: $DEST --version"
