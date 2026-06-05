#!/usr/bin/env bash
# Copy release child binaries into src-tauri/binaries/ for Tauri externalBin bundling.
set -euo pipefail

PROFILE="${1:-release}"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
TARGET_DIR="$ROOT/target/$PROFILE"

case "$PROFILE" in
  release) ;;
  *)
    echo "Usage: $0 [release]" >&2
    exit 1
    ;;
esac

TARGET_TRIPLE="$(rustc --print host-tuple)"
EXT=""
if [[ "$OSTYPE" == "msys"* || "$OSTYPE" == "win32" || "$OSTYPE" == "cygwin" ]]; then
  EXT=".exe"
fi

BINARIES_DIR="$ROOT/src-tauri/binaries"
mkdir -p "$BINARIES_DIR"

for name in vibe-agent vibe-executor vibe-preview; do
  src="$TARGET_DIR/$name$EXT"
  dest="$BINARIES_DIR/$name-$TARGET_TRIPLE$EXT"

  if [[ ! -f "$src" ]]; then
    echo "Missing binary: $src (run build-child-crates.sh $PROFILE first)" >&2
    exit 1
  fi

  cp "$src" "$dest"
  chmod +x "$dest" 2>/dev/null || true
  echo "Staged $dest"
done

bash "$(dirname "$0")/codesign.sh" "$PROFILE" staged

echo "Child binaries staged for externalBin ($TARGET_TRIPLE)."
