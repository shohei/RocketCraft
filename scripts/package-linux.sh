#!/bin/sh
# Build the Linux .deb and .rpm packages (x86_64 and arm64) into dist/. Needs Docker, or Podman on Linux.
# The binaries run on glibc 2.28 or later.
# To build on another machine, put its SSH name in LINUX_HOST or ~/.config/rocketcraft/linux-host.
# It needs rsync and Podman or Docker; the build stays in ~/.cache/rocketcraft-build there.
set -eu
cd "$(dirname "$0")/.."
host="${LINUX_HOST-$(cat "$HOME/.config/rocketcraft/linux-host" 2>/dev/null || true)}"
if [ -n "$host" ]; then
    there=.cache/rocketcraft-build
    echo "Building on $host"
    ssh "$host" "mkdir -p $there && rm -rf $there/dist"
    rsync -a --delete --exclude=/target --exclude=/dist --exclude='/.*' ./ "$host:$there/"
    ssh "$host" "cd $there && LINUX_HOST= nice sh scripts/package-linux.sh"
    mkdir -p dist
    rsync -a "$host:$there/dist/" dist/
    exit
fi
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
mkdir -p dist target/linux-registry

# On Linux, Podman without root is preferred: it keeps the images in the home folder, where Docker
# fills /var, and the files made in a container belong to the user. Docker's belong to root, so
# they are handed over. The images are public: an empty login keeps an expired one from failing.
# The linker opens over 1000 files at once.
mkdir -p target/login
echo '{}' > target/login/config.json
if [ "$(uname)" = Linux ] && command -v podman >/dev/null; then
    export REGISTRY_AUTH_FILE="$PWD/target/login/config.json" TMPDIR="$PWD/target/login"
    engine=podman owner=0:0
else
    [ "$(uname)" != Linux ] || export DOCKER_CONFIG="$PWD/target/login"
    engine=docker owner="$(id -u):$(id -g)"
fi
run() {
    "$engine" run --rm --ulimit nofile=65536:65536 --security-opt label=disable -e OWNER="$owner" -v "$PWD:/io" -w /io "$@"
}

run -v "$PWD/target/linux-registry:/usr/local/cargo/registry" \
    -e CARGO_TARGET_DIR=/io/target/linux docker.io/messense/cargo-zigbuild:latest sh -euc '
    for t in x86_64-unknown-linux-gnu aarch64-unknown-linux-gnu; do
        rustup target add "$t"
        cargo zigbuild --release --locked --config "profile.release.strip=true" --target "$t.2.28" -p rocketcraft -p rocketcraft-cli
    done
    chown -R "$OWNER" target/linux target/linux-registry'

for pair in amd64:x86_64-unknown-linux-gnu arm64:aarch64-unknown-linux-gnu; do
    for format in deb rpm; do
        run --user "$owner" -e ARCH="${pair%%:*}" -e TARGET="${pair#*:}" -e VERSION="$version" \
            docker.io/goreleaser/nfpm:latest package --config packaging/linux/nfpm.yaml --packager "$format" --target dist/
    done
done

ls -lh dist
