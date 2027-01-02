# Using xmv

[Back to xmv](../README.md)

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
  Linux build uses [a copy](../vendor/libfs) with two lines changed, so that it compiles there.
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
