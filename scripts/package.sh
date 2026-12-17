#!/bin/sh
# Build the macOS (universal) and Windows (x64) packages into dist/. Run on macOS.
#   rustup target add aarch64-apple-darwin x86_64-apple-darwin x86_64-pc-windows-gnu
#   brew install mingw-w64
set -eu
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
grep -qx "version: $version" CITATION.cff || { echo "Set the version and date in CITATION.cff to $version" >&2; exit 1; }
export MACOSX_DEPLOYMENT_TARGET=11.0
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p dist

for target in aarch64-apple-darwin x86_64-apple-darwin x86_64-pc-windows-gnu; do
    cargo build --release --locked --target "$target" -p rocketcraft -p rocketcraft-cli
done

# macOS
dmg="$work/dmg"
contents="$dmg/RocketCraft.app/Contents"
mkdir -p "$contents/MacOS" "$contents/Resources"
for bin in RocketCraft rocketcraft-cli; do
    lipo -create "target/aarch64-apple-darwin/release/$bin" "target/x86_64-apple-darwin/release/$bin" -output "$work/$bin"
done
mv "$work/RocketCraft" "$contents/MacOS/"
mv "$work/rocketcraft-cli" "$dmg/"
sed "s/@VERSION@/$version/" crates/app/assets/Info.plist > "$contents/Info.plist"
cp crates/app/assets/icon.icns LICENSE "$contents/Resources/"
cp LICENSE "$dmg/LICENSE.txt"
ln -s /Applications "$dmg/Applications"
# Ad-hoc by default; set SIGN_ID to a Developer ID for distribution.
codesign --force --options runtime --sign "${SIGN_ID:--}" "$dmg/rocketcraft-cli"
codesign --force --options runtime --sign "${SIGN_ID:--}" "$dmg/RocketCraft.app"
hdiutil create -quiet -ov -volname RocketCraft -srcfolder "$dmg" -format UDZO "dist/RocketCraft-$version-macos-universal.dmg"

# Windows
name="RocketCraft-$version-windows-x64"
mkdir "$work/$name"
cp target/x86_64-pc-windows-gnu/release/RocketCraft.exe target/x86_64-pc-windows-gnu/release/rocketcraft-cli.exe "$work/$name/"
cp LICENSE "$work/$name/LICENSE.txt"
rm -f "dist/$name.zip"
(cd "$work" && zip -qr - "$name") > "dist/$name.zip"

ls -lh dist
