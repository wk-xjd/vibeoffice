#!/usr/bin/env bash
# Back-compat wrapper — signs bundled OfficeCLI only.
exec "$(dirname "$0")/codesign.sh" debug officecli "$@"
