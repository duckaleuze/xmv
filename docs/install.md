# Install xmv

[Back to xmv](../README.md)

| | Best for |
| --- | --- |
| [1. Install script](#1-install-script-recommended) | Most people. Installs and updates with one command. |
| [2. Binary](#2-binary) | Putting the program where you want it, or read-only systems such as SteamOS. |
| [Build](build.md) | Compiling it yourself. |

The downloads are for normal 64-bit PCs (`x86_64`, Intel and AMD) and 64-bit
[ARM](#arm-users-please-help-test) (`aarch64`), with a distribution from 2022 or later
(glibc 2.35) or [Alpine Linux](#alpine-linux). xmv needs Linux 5.8 or newer, which these have.

## 1. Install script (recommended)

    curl -fsSL https://raw.githubusercontent.com/duckaleuze/xmv/main/install.sh | sh

It downloads the latest release, checks it and installs it to `/usr/local`, so it asks for
your password. **To update, run the same command again.** To uninstall:

    curl -fsSL https://raw.githubusercontent.com/duckaleuze/xmv/main/install.sh | sh -s -- --remove

## 2. Binary

Get the `xmv-*.tar.gz` for your computer from the
[latest release](https://github.com/duckaleuze/xmv/releases/latest), unpack it and put `xmv`
somewhere in your `PATH`, such as `~/.local/bin`.

## Alpine Linux

Alpine has its own builds, because it uses musl instead of glibc. The install script picks the
right one; it needs `curl` and `libgcc` (`doas apk add curl libgcc`). If you download the binary
yourself, take the one ending in `-musl`.

## ARM users: please help test

The ARM version passes all automatic tests on an ARM server, but nobody has used it on
their own device yet, such as a Raspberry Pi. If you do, please
[open an issue](https://github.com/duckaleuze/xmv/issues) and say whether it works, even if
everything is fine.

## Checking a download

GitHub builds and signs the releases from the code here ([how](../.github/workflows/release.yml)).
To check a file you downloaded:

    gh attestation verify FILE --repo duckaleuze/xmv
