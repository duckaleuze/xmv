# xmv: an extended mv

`xmv` is a (partial) clone of the Unix `mv` command, with a progress bar and
fast, careful moves between filesystems. It is to `mv` what
[`xcp`](https://github.com/tarka/xcp) is to `cp`, and is based on it.

*Warning*: this is new software that deletes files as part of its job. It has
tests, but little real-world use so far. Keep backups of anything important.

**[Install](#install)** · **[Build](#build)** · **[Usage](#usage)** ·
**[How it works](#how-it-works)** · **[Differences from mv](#differences-from-mv)** ·
**[License](#credits-and-license)** · **[Changelog](CHANGELOG.md)**

## Install

| | Best for |
| --- | --- |
| [1. Install script](#1-install-script-recommended) | Most people. Installs and updates with one command. |
| [2. Binary](#2-binary) | Putting the program where you want it, or read-only systems such as SteamOS. |
| [Build](#build) | Compiling it yourself. |

The downloads are for normal 64-bit PCs (`x86_64`, Intel and AMD) and 64-bit
[ARM](#arm-users-please-help-test) (`aarch64`), with a distribution from 2022 or later
(glibc 2.35) or [Alpine Linux](#alpine-linux). xmv needs Linux 5.8 or newer, which these have.

### 1. Install script (recommended)

    curl -fsSL https://raw.githubusercontent.com/duckaleuze/xmv/main/install.sh | sh

It downloads the latest release, checks it and installs it to `/usr/local`, so it asks for
your password. **To update, run the same command again.** To uninstall:

    curl -fsSL https://raw.githubusercontent.com/duckaleuze/xmv/main/install.sh | sh -s -- --remove

### 2. Binary

Get the `xmv-*.tar.gz` for your computer from the
[latest release](https://github.com/duckaleuze/xmv/releases/latest), unpack it and put `xmv`
somewhere in your `PATH`, such as `~/.local/bin`.

### Alpine Linux

Alpine has its own builds, because it uses musl instead of glibc. The install script picks the
right one; it needs `curl` and `libgcc` (`doas apk add curl libgcc`). If you download the binary
yourself, take the one ending in `-musl`.

### ARM users: please help test

The ARM version passes all automatic tests on an ARM server, but nobody has used it on
their own device yet, such as a Raspberry Pi. If you do, please
[open an issue](https://github.com/duckaleuze/xmv/issues) and say whether it works, even if
everything is fine.

### Checking a download

GitHub builds and signs the releases from the code here ([how](.github/workflows/release.yml)).
To check a file you downloaded:

    gh attestation verify FILE --repo duckaleuze/xmv

## Build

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

## Usage

```
xmv file.txt new-name.txt
xmv photos/ videos/ /mnt/usb/
xmv -t /mnt/usb photos/ videos/
xmv --backup=numbered report.pdf ~/Documents/
```

See `xmv --help` for all options.

## How it works

Within a filesystem, a move is a single instant rename, as with `mv`.

Between filesystems, the data has to be copied. `xmv` then:

1. checks that the source could be removed afterwards;
2. copies everything into a hidden, private `.xmv-*` directory beside the target;
3. flushes the copy to disk (skip this with `--no-fsync`);
4. renames it into place;
5. deletes the items it copied, and only if they have not changed since.

If anything fails before step 4, or you press Ctrl-C, the source and any existing
target are left as they were. If `xmv` is killed outright or the power fails, a
`.xmv-*` directory may be left behind. If the source is still there, it is safe
to delete.

## Features from xcp

* Progress bar (`--no-progress` to disable).
* Parallel copying, by file (`--driver=parfile`, the default) or by block
  (`--driver=parblock`); see `--workers` and `--block-size`.
* `copy_file_range`, reflinks and sparse files.
* Numbered backups (`--backup`), `--no-clobber` and native globbing (`--glob`).

## Differences from xcp

* The copy engine is new, as deleting the source needs stricter error handling.
  The low-level copying is done by xcp's `libfs` crate, unmodified. Only the Alpine
  Linux build uses [a copy](vendor/libfs) with two lines changed, so that it compiles there.
* Ownership, directory permissions and timestamps, and hard links within a source
  are kept.
* Flushing to disk is on by default.
* Options that make no sense for a move are gone: `--recursive`, `--dereference`,
  `--gitignore`, `--no-perms`, `--no-timestamps`, `--ownership`.
* Linux only.

## Differences from mv

* `--no-clobber` reports an error instead of silently skipping the file.
* Two hard links to the same file are refused, rather than removing one.
* `-i`, `-u` and "simple" (`file~`) backups are not supported.
* Hard links between *separate* source arguments are not kept when moving between
  filesystems.

Attributes that the destination cannot store, such as Unix permissions on a FAT
USB stick, are dropped with a warning, as `mv` does.

## Credits and license

`xmv` is based on [xcp](https://github.com/tarka/xcp), Copyright © 2018 Steve
Smith. The command-line options, progress bar and general structure were adapted
from xcp at commit `f7bf32a` in December 2026; each adapted file says so at the
top. `xmv` is a separate project, and is not affiliated with or endorsed by xcp's
author. Please do not report `xmv` problems to them.

Like xcp, `xmv` is licensed under the GNU General Public License, version 3 only.
See [LICENSE](LICENSE). It comes with no warranty.

The code was written by an AI (Claude) at the direction of duckaleuze. xcp does
not accept AI-generated runtime code, so please do not submit code from here to
that project.
