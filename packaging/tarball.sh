#!/bin/sh
# Build the download for this kind of computer and its checksum into target/dist.
# It runs on systems with the same or a newer glibc than this one, so build it on
# an old distribution. Alpine Linux has another C library (musl), and so its own
# download: run this on Alpine to make that.
set -eu
cd "$(dirname "$0")/.."

musl=
[ ! -e /etc/alpine-release ] || musl=-musl
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
name=xmv-$version-$(uname -m)$musl
out=target/dist

rm -rf "$out"
mkdir -p "$out/$name"
cargo build --locked --release
cp target/release/xmv LICENSE README.md "$out/$name/"
python3 packaging/licenses.py > "$out/$name/THIRD-PARTY-LICENSES"

tar -czf "$out/$name.tar.gz" -C "$out" "$name"
cd "$out"
sha256sum "$name.tar.gz" | tee "$name.tar.gz.sha256"
