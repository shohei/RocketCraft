#!/bin/sh
# Build all packages into dist/: macOS and Windows here, Linux at the same time on the machine
# named for package-linux.sh (in Docker here without one). Run on macOS.
set -eu
cd "$(dirname "$0")/.."
mkdir -p target
sh scripts/package-linux.sh > target/package-linux.log 2>&1 &
linux=$!
trap 'kill $linux 2>/dev/null || true' INT TERM
failed=0
sh scripts/package.sh || { echo "The macOS and Windows build failed." >&2; failed=1; }
wait $linux || { tail -20 target/package-linux.log >&2; echo "The Linux build failed: target/package-linux.log" >&2; failed=1; }
[ $failed = 0 ] && ls -lh dist
exit $failed
