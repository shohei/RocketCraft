#!/bin/sh
# Build the Linux .deb and .rpm packages (x86_64 and arm64) into dist/. Needs only Docker.
# The binaries run on glibc 2.28 or later.
set -eu
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
mkdir -p dist target/linux-registry

docker run --rm -v "$PWD:/io" -v "$PWD/target/linux-registry:/usr/local/cargo/registry" -w /io \
    -e CARGO_TARGET_DIR=/io/target/linux messense/cargo-zigbuild:latest sh -euc '
    for t in x86_64-unknown-linux-gnu aarch64-unknown-linux-gnu; do
        rustup target add "$t"
        cargo zigbuild --release --locked --config "profile.release.strip=true" --target "$t.2.28" -p rocketcraft -p rocketcraft-cli
    done'

for pair in amd64:x86_64-unknown-linux-gnu arm64:aarch64-unknown-linux-gnu; do
    for format in deb rpm; do
        docker run --rm -v "$PWD:/io" -w /io -e ARCH="${pair%%:*}" -e TARGET="${pair#*:}" -e VERSION="$version" \
            goreleaser/nfpm:latest package --config packaging/linux/nfpm.yaml --packager "$format" --target dist/
    done
done

ls -lh dist
