#!/bin/sh
# Make the web site from site/ and the signed apt and dnf repository from the packages in dist/,
# in target/linux-repo.
# Needs Docker. With --publish, put it on GitHub Pages (branch gh-pages of
# shohei/RocketCraft, which holds only the latest version).
# With --publish-site, put only the web site there, for the version that is already published.
# That needs neither Docker, the packages nor the signing key.
# The signing key is made on the first run and kept outside the project:
# back it up, because installed copies accept updates only from this key.
set -eu
cd "$(dirname "$0")/.."
remote=git@github.com:shohei/RocketCraft.git
commit() {
    git -c user.name='Shohei Aoki' -c user.email=855816+shohei@users.noreply.github.com commit -q -m "$1"
}
# The download links carry the version, so make its GitHub release first.
make_site() {
    cp -R site/. "$1/"
    sed "s/@VERSION@/$version/g" site/index.html > "$1/index.html"
    sed "s/@DATE@/$(date -u +%F)/" site/sitemap.xml > "$1/sitemap.xml"
}

case "${1:-}" in
''|--publish) ;;
--publish-site)
    out=target/site
    rm -rf "$out"
    # Leave out the packages: they stay as they are and need no download.
    git clone -q --depth 1 --filter=blob:none --no-checkout -b gh-pages "$remote" "$out"
    git -C "$out" sparse-checkout set --no-cone '/*' '!/apt/' '!/rpm/'
    git -C "$out" checkout -q
    version=$(git -C "$out" ls-tree --name-only HEAD apt/pool/ | sed -n 's|.*/rocketcraft_\(.*\)-[^-]*_amd64\.deb$|\1|p')
    [ -n "$version" ] || { echo "No published version in the apt repository" >&2; exit 1; }
    git -C "$out" rm -rq -- . ':!apt' ':!rpm' ':!rocketcraft.*' ':!.nojekyll'
    make_site "$out"
    cd "$out"
    git add -A
    if git diff --cached --quiet; then
        echo "The web site is already up to date"
        exit
    fi
    git diff --cached --stat
    commit "RocketCraft $version site"
    git push -q origin gh-pages
    echo "Published the web site for $version"
    exit
    ;;
*) echo "Usage: $0 [--publish | --publish-site]" >&2; exit 2 ;;
esac

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
grep -qx "version: $version" CITATION.cff || { echo "Set the version and date in CITATION.cff to $version" >&2; exit 1; }
keys="${ROCKETCRAFT_KEYS:-$HOME/.config/rocketcraft}"
url=https://shohei.github.io/RocketCraft
out=target/linux-repo
umask 077
mkdir -p "$keys"
umask 022
rm -rf "$out"
mkdir -p "$out/apt/pool" "$out/rpm"
cp dist/rocketcraft_"$version"-*.deb "$out/apt/pool/"
cp dist/rocketcraft-"$version"-*.rpm "$out/rpm/"
touch "$out/.nojekyll"
make_site "$out"
cat > "$out/rocketcraft.repo" <<R
[rocketcraft]
name=RocketCraft
baseurl=$url/rpm
enabled=1
# dnf would otherwise look for new versions only every 48 hours.
metadata_expire=1h
# The signed metadata holds the SHA-256 of each package.
repo_gpgcheck=1
gpgcheck=0
gpgkey=$url/rocketcraft.asc
R

docker run --rm -i -v "$PWD/$out:/repo" -v "$keys:/keys" debian:12 sh -eu <<'S'
export DEBIAN_FRONTEND=noninteractive GNUPGHOME=/tmp/gnupg
apt-get update -qq
apt-get install -y -qq --no-install-recommends apt-utils createrepo-c gnupg rpm-common >/dev/null 2>&1
mkdir -m 700 "$GNUPGHOME"
key=/keys/signing-key.asc
if [ ! -e "$key" ]; then
    gpg --batch --quiet --passphrase '' --quick-gen-key 'RocketCraft packages' rsa4096 sign never
    (umask 077; gpg --batch --armor --export-secret-keys > "$key")
else
    gpg --batch --quiet --import "$key"
fi
gpg --export > /repo/rocketcraft.gpg
gpg --armor --export > /repo/rocketcraft.asc

cd /repo/apt
for a in amd64 arm64; do
    d=dists/stable/main/binary-$a
    mkdir -p "$d"
    apt-ftparchive --arch "$a" packages pool > "$d/Packages"
    gzip -9nk "$d/Packages"
done
r=APT::FTPArchive::Release
apt-ftparchive -o $r::Origin=RocketCraft -o $r::Label=RocketCraft -o $r::Suite=stable -o $r::Codename=stable \
    -o $r::Components=main -o $r::Architectures='amd64 arm64' release dists/stable > /tmp/Release
mv /tmp/Release dists/stable/Release
gpg --batch --yes --clearsign -o dists/stable/InRelease dists/stable/Release
gpg --batch --yes --armor --detach-sign -o dists/stable/Release.gpg dists/stable/Release

createrepo_c --quiet /repo/rpm
gpg --batch --yes --armor --detach-sign /repo/rpm/repodata/repomd.xml
gpg --fingerprint
S
find "$out" -type f

if [ "${1:-}" = --publish ]; then
    cd "$out"
    git init -q -b gh-pages
    git add -A
    commit "RocketCraft $version site, apt and dnf"
    git push -q --force "$remote" gh-pages
    rm -rf .git
fi
