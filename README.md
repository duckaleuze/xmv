# xmv: an extended mv

`xmv` is a (partial) clone of the Unix `mv` command, with a progress bar and
fast, careful moves between filesystems. It is to `mv` what
[`xcp`](https://github.com/tarka/xcp) is to `cp`, and is based on it.

*Warning*: this is new software that deletes files as part of its job. It has
tests, but little real-world use so far. Keep backups of anything important.

## Installation

Needs Linux 5.8 or later and Rust 1.88 or later.

```
cargo install --locked --git https://github.com/duckaleuze/xmv
```

Or, from a copy of the source code: `cargo install --locked --path .`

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
  The low-level copying is done by xcp's `libfs` crate, unmodified.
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
