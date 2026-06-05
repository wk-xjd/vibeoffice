#!/usr/bin/env bash
# Build vibe-agent / vibe-executor / vibe-preview child process binaries.
set -euo pipefail

PROFILE="${1:-debug}"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"

case "$PROFILE" in
  debug|release) ;;
  *)
    echo "Usage: $0 [debug|release]" >&2
    exit 1
    ;;
esac

cd "$ROOT"
echo "Building child crates ($PROFILE)..."
if [[ "$PROFILE" == "release" ]]; then
  cargo build --release -p vibe-agent -p vibe-executor -p vibe-preview
else
  cargo build -p vibe-agent -p vibe-executor -p vibe-preview
fi
# Sign child processes only (officecli lives under src-tauri/bin — signing it triggers tauri dev reload).
bash "$(dirname "$0")/codesign.sh" "$PROFILE" children
echo "Child crates built ($PROFILE)."
