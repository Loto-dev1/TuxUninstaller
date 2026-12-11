#!/bin/sh
# Run TuxUninstaller from source (development helper).
set -eu
cd "$(dirname "$0")"
exec cargo run --release -- "$@"
