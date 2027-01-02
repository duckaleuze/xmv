#!/bin/sh
# Install xmv as /usr/local/bin/xmv, or update it to the latest release:
#
#   curl -fsSL https://raw.githubusercontent.com/duckaleuze/xmv/main/install.sh | sh
#
#   ... | sh -s -- --remove    uninstall
#   ./install.sh --build       build from this source code instead of downloading
set -eu

releases=https://github.com/duckaleuze/xmv/releases
bin=/usr/local/bin/xmv

fail() {
    echo "$1" >&2
    exit 1
}

root() {
    if [ "$(id -u)" = 0 ]; then "$@"
    elif command -v sudo >/dev/null; then sudo "$@"
    else doas "$@"; fi
}

# The version of an installed or downloaded program, if it is xmv.
version() {
    "$1" --version 2>/dev/null </dev/null | sed -n 's/^xmv //p'
}

# Leaves the program to install in $from.
download() {
    arch=$(uname -m)
    case $arch in
    x86_64 | aarch64) ;;
    *) fail "There is no download for $arch. Get the source code and run ./install.sh --build" ;;
    esac
    libc=$(getconf GNU_LIBC_VERSION 2>/dev/null | cut -d' ' -f2) || true
    if [ -z "$libc" ] && [ -e "/lib/ld-musl-$arch.so.1" ]; then
        musl=-musl # Alpine Linux, which has its own download.
    elif [ -z "$libc" ] || [ "$(printf '%s\n' 2.35 "$libc" | sort -V | head -n 1)" != 2.35 ]; then
        fail "The download needs glibc 2.35 or newer (distributions from 2022 on). This system has ${libc:-another C library}.
Get the source code and run ./install.sh --build"
    fi

    new=$(curl -fsSLI -o /dev/null -w '%{url_effective}' "$releases/latest" | sed -n 's|.*/v||p')
    [ -n "$new" ] || fail "Could not find the latest version."
    if [ "$old" = "$new" ]; then
        echo "xmv $old is already the latest version."
        exit
    fi

    name="xmv-$new-$arch$musl"
    echo "Downloading xmv $new..."
    cd "$tmp"
    curl -fsSLO "$releases/download/v$new/$name.tar.gz"
    curl -fsSLO "$releases/download/v$new/$name.tar.gz.sha256"
    sha256sum -c "$name.tar.gz.sha256" >/dev/null || fail "The download is damaged. Please try again."
    tar -xozf "$name.tar.gz"
    from="$tmp/$name/xmv"
}

build() {
    cd "$(dirname "$0")"
    [ -f Cargo.toml ] || fail "--build only works from the source code."
    cargo build --release --locked
    from="${CARGO_TARGET_DIR:-target}/release/xmv"
}

# Everything is in functions, so nothing runs if only part of this arrives.
main() {
    case ${1:-} in
    "" | --build | --remove) ;;
    *) fail "Unknown option: $1. There are --build and --remove." ;;
    esac
    [ "$(id -u)" = 0 ] || command -v sudo >/dev/null || command -v doas >/dev/null || fail "This needs sudo or doas."
    old=
    if [ -e "$bin" ]; then
        old=$(version "$bin")
        [ -n "$old" ] || fail "$bin belongs to another program. Nothing was changed."
    fi
    if [ "${1:-}" = --remove ]; then
        [ -n "$old" ] || fail "xmv is not installed in /usr/local."
        root rm -f "$bin" </dev/null
        echo "Removed xmv $old."
        exit
    fi

    musl=
    tmp=$(mktemp -d)
    trap 'rm -rf "$tmp"' EXIT
    if [ "${1:-}" = --build ]; then build; else download; fi
    new=$(version "$from")
    if [ -n "$musl" ] && [ -z "$new" ]; then
        fail "Nothing was installed, because xmv needs a library first. To get it:

    doas apk add libgcc"
    fi
    [ -n "$new" ] || fail "xmv does not run on this system. Nothing was installed."

    root install -Dm755 "$from" "$bin" </dev/null ||
        fail "Could not write to /usr/local. If this system is read-only, get the binary and put it in ~/.local/bin: $releases/latest"

    if [ -n "$old" ] && [ "$old" != "$new" ]; then
        echo "Updated xmv from $old to $new."
    else
        echo "Installed xmv $new. To see what it can do, run: xmv --help"
    fi
    # A copy from "cargo install" may come first in PATH.
    other=$(command -v xmv) || true
    if [ "$other" != "$bin" ]; then
        echo "Note: ${other:-"/usr/local/bin is not in your PATH, so nothing"} is what runs when you type xmv, not $bin."
    fi
}

main "$@"
