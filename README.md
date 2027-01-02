<div align="center">

# xmv

**Like `mv`, but with a progress bar, and careful with your files.**

<a href="#install"><img src="assets/button-install.svg" height="44" alt="Install"></a>&nbsp;
<a href="https://github.com/duckaleuze/xmv/releases/latest"><img src="assets/button-download.svg" height="44" alt="Download"></a>

<br>

<p><img src="assets/demo.webp" alt="Moving two folders to another disk with xmv photos/ videos/ /mnt/backup/, with a progress bar that shows the amount, percentage, speed and time left"></p>

</div>

> [!WARNING]
> This is new software that deletes files as part of its job. It has tests, but little real-world use so far.
> Keep backups of anything important.

## What you get

- **A progress bar** with speed and time left
- **Fast moves between disks:** it copies several files at once
- **Nothing half done:** if copying fails or you press Ctrl-C, your files stay as they were
- **Keeps the details:** owners, permissions, dates, hard links and sparse files
- **Backups** of files it would overwrite, if you want them

On the same disk, a move is instant, as with `mv`.

## How it keeps your files safe

<img src="assets/steps.svg" alt="1. Check that the source can be removed. 2. Copy into a hidden folder. 3. Flush everything to the disk. 4. Rename the copy into place. 5. Delete the originals, if unchanged.">

If anything goes wrong before step 4, the originals and any existing target are untouched.
[More about how it works](docs/usage.md#how-it-works)

## Install

```sh
curl -fsSL https://raw.githubusercontent.com/duckaleuze/xmv/main/install.sh | sh
```

Run it again to update. There's also a [plain program](docs/install.md#2-binary) to download, and
[how to uninstall](docs/install.md#1-install-script-recommended). For Linux, on normal PCs and
[ARM](docs/install.md#arm-users-please-help-test).

## Use it

```sh
xmv file.txt new-name.txt
xmv photos/ videos/ /mnt/usb/
xmv --backup=numbered report.pdf ~/Documents/
```

See `xmv --help` for all options, and [how it differs from mv](docs/usage.md#differences-from-mv).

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

---

<div align="center">

[What's new](CHANGELOG.md) · [Using xmv](docs/usage.md) · [Build](docs/build.md) · [Security](SECURITY.md) · [Report a problem](https://github.com/duckaleuze/xmv/issues)

</div>
