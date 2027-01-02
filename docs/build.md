# Build xmv

[Back to xmv](../README.md)

Building needs Rust 1.88 or newer and a C compiler:

| | |
| --- | --- |
| Arch, CachyOS | `sudo pacman -S --needed git base-devel rust` |
| Debian 13, Ubuntu 24.04 | `sudo apt install git gcc libc6-dev rustup && rustup default stable` |
| Fedora | `sudo dnf install git gcc cargo` |
| Alpine Linux 3.25 | `doas apk add git build-base cargo` |

Then get the source code:

    git clone https://github.com/duckaleuze/xmv
    cd xmv

And in it:

    cargo run --release -- --help    try it without installing
    ./install.sh --build             build it and install that
    packaging/tarball.sh             make the download (also needs Python)

Or let Cargo do everything, which installs it only for you, in `~/.cargo/bin`:

    cargo install --locked --git https://github.com/duckaleuze/xmv
