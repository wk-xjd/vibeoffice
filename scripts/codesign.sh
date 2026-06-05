#!/usr/bin/env bash
# Sign macOS binaries with an Apple Development (or custom) certificate.
#
# Usage:
#   bash scripts/codesign.sh                    # officecli + child crates (debug)
#   bash scripts/codesign.sh release            # officecli + child crates (release)
#   bash scripts/codesign.sh debug officecli    # officecli only
#   bash scripts/codesign.sh release staged     # staged externalBin copies only
#
# Environment:
#   VIBE_CODESIGN_IDENTITY  — full identity name or SHA-1 hash
#   VIBE_SKIP_CODESIGN=1    — skip signing (CI / Linux)

set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
PROFILE="${1:-debug}"
TARGET="${2:-all}"

case "$PROFILE" in
  debug|release|officecli|staged|all)
    # Allow: codesign.sh officecli  OR  codesign.sh debug all
    if [[ "$PROFILE" == "officecli" || "$PROFILE" == "staged" || "$PROFILE" == "all" ]]; then
      TARGET="$PROFILE"
      PROFILE="debug"
    fi
    ;;
  *)
    echo "Usage: $0 [debug|release] [all|officecli|children|staged]" >&2
    exit 1
    ;;
esac

case "$TARGET" in
  all|officecli|children|staged) ;;
  *)
    echo "Unknown target: $TARGET" >&2
    exit 1
    ;;
esac

if [[ "${VIBE_SKIP_CODESIGN:-}" == "1" ]]; then
  echo "codesign: skipped (VIBE_SKIP_CODESIGN=1)"
  exit 0
fi

if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "codesign: skipped (macOS only)"
  exit 0
fi

pick_identity() {
  if [[ -n "${VIBE_CODESIGN_IDENTITY:-}" ]]; then
    echo "$VIBE_CODESIGN_IDENTITY"
    return
  fi
  local id
  id="$(security find-identity -v -p codesigning 2>/dev/null \
    | awk -F'"' '/Apple Development/ { print $2; exit }')"
  if [[ -z "$id" ]]; then
    id="$(security find-identity -v -p codesigning 2>/dev/null \
      | awk -F'"' '/Developer ID Application/ { print $2; exit }')"
  fi
  if [[ -z "$id" ]]; then
    echo "No codesign identity found. Set VIBE_CODESIGN_IDENTITY or install a cert." >&2
    exit 1
  fi
  echo "$id"
}

sign_file() {
  local file="$1"
  local identity="$2"
  [[ -f "$file" ]] || return 0
  [[ -x "$file" || "$file" == *.dylib ]] || return 0
  if codesign --verify --verbose=0 "$file" 2>/dev/null; then
    echo "  ✓ $(basename "$file") (already signed)"
    return 0
  fi
  echo "  → $(basename "$file")"
  xattr -cr "$file" 2>/dev/null || true
  codesign --force --sign "$identity" --timestamp "$file"
  codesign --verify --verbose=2 "$file" >/dev/null
}

sign_glob() {
  local identity="$1"
  shift
  local pattern
  for pattern in "$@"; do
    shopt -s nullglob
    local files=($pattern)
    shopt -u nullglob
    local f
    for f in "${files[@]}"; do
      sign_file "$f" "$identity"
    done
  done
}

IDENTITY="$(pick_identity)"
echo "codesign ($PROFILE / $TARGET)"
echo "Identity: $IDENTITY"

signed=0

if [[ "$TARGET" == "all" || "$TARGET" == "officecli" ]]; then
  bin_dir="$ROOT/src-tauri/bin"
  if [[ -d "$bin_dir" ]]; then
    echo "OfficeCLI ($bin_dir):"
    sign_glob "$IDENTITY" "$bin_dir"/officecli-*
    signed=1
  fi
fi

if [[ "$TARGET" == "all" || "$TARGET" == "children" ]]; then
  target_dir="$ROOT/target/$PROFILE"
  echo "Child crates ($target_dir):"
  sign_glob "$IDENTITY" \
    "$target_dir"/vibe-agent \
    "$target_dir"/vibe-executor \
    "$target_dir"/vibe-preview
  signed=1
fi

if [[ "$TARGET" == "all" || "$TARGET" == "staged" ]]; then
  staged_dir="$ROOT/src-tauri/binaries"
  if [[ -d "$staged_dir" ]]; then
    echo "Staged externalBin ($staged_dir):"
    sign_glob "$IDENTITY" "$staged_dir"/vibe-*
    signed=1
  fi
fi

if [[ "$signed" -eq 0 ]]; then
  echo "Nothing to sign."
else
  echo "codesign: done."
fi
