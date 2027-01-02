/*
 * Copyright © 2026, duckaleuze
 *
 * This file is part of xmv, a work based on xcp
 * <https://github.com/tarka/xcp>, Copyright © 2018, Steve Smith.
 *
 * This program is free software: you can redistribute it and/or
 * modify it under the terms of the GNU General Public License version
 * 3 as published by the Free Software Foundation.
 *
 * This program is distributed in the hope that it will be useful, but
 * WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the GNU
 * General Public License for more details.
 *
 * You should have received a copy of the GNU General Public License
 * along with this program.  If not, see <https://www.gnu.org/licenses/>.
 */

//! The move engine.
//!
//! A move is a plain `rename(2)` whenever possible. Between filesystems it is:
//!
//! 1. scan the source and record what is there;
//! 2. build a complete copy in a private staging directory next to the target;
//! 3. flush it to disk;
//! 4. rename it into place;
//! 5. delete exactly the items recorded in step 1, if they are unchanged.
//!
//! Any failure before step 4 leaves both source and target as they were.
//! Paths below the source are resolved without following symlinks, so another
//! user cannot redirect a running move by swapping a directory for a link.

use std::collections::HashMap;
use std::collections::hash_map::RandomState;
use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::hash::{BuildHasher, Hasher};
use std::os::fd::OwnedFd;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::{FileExt as _, fchown};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use anyhow::{Context, Error, Result, anyhow, bail};
use indicatif::ProgressBar;
#[cfg(target_env = "musl")]
use libfs_musl as libfs;
use log::{debug, info, warn};
use rustix::fs::{
    self as rfs, Access, AtFlags, Dir, FileType, Gid, Mode, OFlags, RenameFlags, ResolveFlags,
    Stat, Timespec, Timestamps, Uid,
};
use rustix::io::Errno;
use xattr::FileExt as _;

use crate::options::{Backup, Driver, Opts, Reflink};
use crate::{parent_of, progress};

const MIN_BLOCK: u64 = 4 * 1024;
const MAX_BLOCK: u64 = 64 * 1024 * 1024;

pub struct Mover<'a> {
    opts: &'a Opts,
    block_size: u64,
    cancel: Arc<AtomicBool>,
    bar: ProgressBar,
    /// Count of attributes that the target could not store.
    lost_meta: AtomicUsize,
}

/// Something found in the source tree. `rel` is relative to the source's
/// parent directory, and so begins with the source's own name.
struct Entry {
    rel: PathBuf,
    stat: Stat,
}

impl Entry {
    fn kind(&self) -> FileType {
        kind(&self.stat)
    }
}

fn kind(stat: &Stat) -> FileType {
    FileType::from_raw_mode(stat.st_mode)
}

fn same_inode(a: &Stat, b: &Stat) -> bool {
    a.st_dev == b.st_dev && a.st_ino == b.st_ino
}

/// Whether a file is still the one that was scanned, with the same contents.
fn unchanged(a: &Stat, b: &Stat) -> bool {
    same_inode(a, b)
        && kind(a) == kind(b)
        && (kind(a) == FileType::Directory
            || (a.st_size == b.st_size
                && a.st_mtime == b.st_mtime
                && a.st_mtime_nsec == b.st_mtime_nsec))
}

fn times(stat: &Stat) -> Timestamps {
    Timestamps {
        last_access: Timespec {
            tv_sec: stat.st_atime as _,
            tv_nsec: stat.st_atime_nsec as _,
        },
        last_modification: Timespec {
            tv_sec: stat.st_mtime as _,
            tv_nsec: stat.st_mtime_nsec as _,
        },
    }
}

fn open_dir(path: &Path) -> Result<OwnedFd> {
    let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC;
    rfs::open(path, flags, Mode::empty()).with_context(|| format!("cannot open directory {path:?}"))
}

/// Open `rel` below `root`, refusing to pass through any symlink.
fn open_at(root: &OwnedFd, rel: &Path, flags: OFlags, mode: Mode) -> rustix::io::Result<OwnedFd> {
    let flags = flags | OFlags::CLOEXEC | OFlags::NOFOLLOW;
    rfs::openat2(root, rel, flags, mode, ResolveFlags::NO_SYMLINKS)
}

/// Open the directory containing `rel`, and return it with the last component.
fn parent_at<'p>(root: &OwnedFd, rel: &'p Path) -> Result<(OwnedFd, &'p OsStr)> {
    let name = rel.file_name().context("path has no name")?;
    let flags = OFlags::PATH | OFlags::DIRECTORY;
    let dir = open_at(root, parent_of(rel), flags, Mode::empty())
        .with_context(|| format!("cannot open the directory of {rel:?}"))?;
    Ok((dir, name))
}

fn stat_opt(dir: &OwnedFd, name: &OsStr) -> Result<Option<Stat>> {
    match rfs::statat(dir, name, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(stat) => Ok(Some(stat)),
        Err(Errno::NOENT) => Ok(None),
        Err(e) => Err(e).with_context(|| format!("cannot examine {name:?}")),
    }
}

fn list_dir(dir: &OwnedFd) -> Result<Vec<OsString>> {
    let mut names = Vec::new();
    for item in Dir::read_from(dir)? {
        let item = item?;
        let name = item.file_name().to_bytes();
        if name != b"." && name != b".." {
            names.push(OsStr::from_bytes(name).to_owned());
        }
    }
    Ok(names)
}

/// Rename that fails with `EXIST` rather than replacing the target.
fn rename_noreplace(
    from_dir: &OwnedFd,
    from: &OsStr,
    to_dir: &OwnedFd,
    to: &OsStr,
) -> rustix::io::Result<()> {
    match rfs::renameat_with(from_dir, from, to_dir, to, RenameFlags::NOREPLACE) {
        // Not every filesystem has this; the best alternative is to look first.
        Err(Errno::INVAL | Errno::NOSYS | Errno::OPNOTSUPP) => {
            match rfs::statat(to_dir, to, AtFlags::SYMLINK_NOFOLLOW) {
                Ok(_) => Err(Errno::EXIST),
                Err(Errno::NOENT) => rfs::renameat(from_dir, from, to_dir, to),
                Err(e) => Err(e),
            }
        }
        other => other,
    }
}

/// The highest existing N for backups named `<name>.~N~`.
fn last_backup(dir: &OwnedFd, name: &OsStr) -> Result<Option<u64>> {
    // `dir` may be used again, so list it through a separate descriptor.
    let fresh = open_at(
        dir,
        Path::new("."),
        OFlags::RDONLY | OFlags::DIRECTORY,
        Mode::empty(),
    )?;
    let number = |candidate: &OsString| -> Option<u64> {
        let rest = candidate.as_bytes().strip_prefix(name.as_bytes())?;
        let digits = rest.strip_prefix(b".~")?.strip_suffix(b"~")?;
        if !digits.iter().all(u8::is_ascii_digit) {
            return None;
        }
        std::str::from_utf8(digits).ok()?.parse().ok()
    };
    Ok(list_dir(&fresh)?.iter().filter_map(number).max())
}

/// A private directory beside the target, removed again when dropped.
struct Staging<'d> {
    parent: &'d OwnedFd,
    name: OsString,
    fd: OwnedFd,
}

impl<'d> Staging<'d> {
    fn new(parent: &'d OwnedFd) -> Result<Self> {
        for _ in 0..16 {
            // RandomState is randomly seeded; mkdir fails if the name is taken.
            let random = RandomState::new().build_hasher().finish();
            let name = OsString::from(format!(".xmv-{random:016x}"));
            match rfs::mkdirat(parent, &name, Mode::RWXU) {
                Err(Errno::EXIST) => continue,
                other => other.context("cannot write to the destination directory")?,
            }
            let flags = OFlags::RDONLY | OFlags::DIRECTORY;
            let fd = open_at(parent, Path::new(&name), flags, Mode::empty())?;
            // Drop anything inherited from the parent (a default ACL or the
            // setgid bit), so that it cannot leak onto the moved files.
            let _ = rfs::fremovexattr(&fd, "system.posix_acl_default");
            let _ = rfs::fremovexattr(&fd, "system.posix_acl_access");
            let _ = rfs::fchmod(&fd, Mode::RWXU);
            return Ok(Staging { parent, name, fd });
        }
        bail!("cannot create a staging directory")
    }

    /// Recursively empty a directory without ever following a symlink.
    fn clear(dir: &OwnedFd) -> Result<()> {
        for name in list_dir(dir)? {
            let stat = rfs::statat(dir, &name, AtFlags::SYMLINK_NOFOLLOW)?;
            if kind(&stat) == FileType::Directory {
                // The copy may have been given its final permissions already,
                // which can deny access even to its owner.
                let _ = rfs::chmodat(dir, &name, Mode::RWXU, AtFlags::empty());
                let flags = OFlags::RDONLY | OFlags::DIRECTORY;
                let sub = open_at(dir, Path::new(&name), flags, Mode::empty())?;
                Self::clear(&sub)?;
                rfs::unlinkat(dir, &name, AtFlags::REMOVEDIR)?;
            } else {
                rfs::unlinkat(dir, &name, AtFlags::empty())?;
            }
        }
        Ok(())
    }
}

impl Drop for Staging<'_> {
    fn drop(&mut self) {
        let result = Self::clear(&self.fd).and_then(|()| {
            rfs::unlinkat(self.parent, &self.name, AtFlags::REMOVEDIR).map_err(Error::from)
        });
        if let Err(e) = result {
            warn!(
                "Could not remove temporary directory {:?}: {e:#}",
                self.name
            );
        }
    }
}

impl<'a> Mover<'a> {
    pub fn new(opts: &'a Opts, cancel: Arc<AtomicBool>) -> Result<Self> {
        Ok(Mover {
            opts,
            block_size: opts.block_size.clamp(MIN_BLOCK, MAX_BLOCK),
            cancel,
            bar: progress::create_bar(!opts.no_progress)?,
            lost_meta: AtomicUsize::new(0),
        })
    }

    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    fn check_cancel(&self) -> Result<()> {
        if self.cancelled() {
            bail!("interrupted; the source was not changed");
        }
        Ok(())
    }

    pub fn finish(&self) {
        if self.bar.length().unwrap_or(0) > 0 {
            if self.cancelled() {
                self.bar.abandon();
            } else {
                self.bar.finish();
            }
        }
        let lost = self.lost_meta.load(Ordering::Relaxed);
        if lost > 0 {
            warn!(
                "{lost} attribute(s), such as owner or permissions, could not be kept on the \
                 destination. Use -v to list them."
            );
        }
    }

    /// Move `source` to `name` inside the directory `dest_dir`.
    pub fn move_path(&self, source: &Path, dest_dir: &Path, name: &OsStr) -> Result<()> {
        let src_name = source.file_name().context("source has no name")?;
        let src_dir = open_dir(parent_of(source))?;
        let dst_dir = open_dir(dest_dir)?;
        let target = dest_dir.join(name);

        let src = stat_opt(&src_dir, src_name)?.context("no such file or directory")?;
        let dst = stat_opt(&dst_dir, name)?;

        if let Some(dst) = &dst {
            let same_dir = same_inode(&rfs::fstat(&src_dir)?, &rfs::fstat(&dst_dir)?);
            // rename(2) silently does nothing for two hard links to one file.
            let hard_links = kind(&src) == FileType::RegularFile && src.st_nlink > 1;
            if same_inode(&src, dst) && ((same_dir && src_name == name) || hard_links) {
                bail!("source and {target:?} are the same file");
            }
            if self.opts.no_clobber {
                bail!("{target:?} exists and --no-clobber is set");
            }
            let src_is_dir = kind(&src) == FileType::Directory;
            let dst_is_dir = kind(dst) == FileType::Directory;
            if self.opts.backup == Backup::None && src_is_dir != dst_is_dir {
                if dst_is_dir {
                    bail!("cannot overwrite directory {target:?} with a non-directory");
                }
                bail!("cannot overwrite non-directory {target:?} with a directory");
            }
        }

        match self.install(&src_dir, src_name, &dst_dir, name) {
            Ok(()) => {
                info!("Renamed {source:?} to {target:?}");
                Ok(())
            }
            Err(Errno::XDEV) => {
                info!("{target:?} is on another filesystem; copying");
                self.move_across(&src_dir, src_name, &src, &dst_dir, name, dst.as_ref())?;
                info!("Moved {source:?} to {target:?}");
                Ok(())
            }
            Err(Errno::INVAL) if kind(&src) == FileType::Directory => {
                bail!("cannot move a directory into itself ({target:?})")
            }
            Err(e) => Err(e).with_context(|| format!("cannot move to {target:?}")),
        }
    }

    /// Rename into the final position, backing up the target if asked to.
    fn install(
        &self,
        from_dir: &OwnedFd,
        from: &OsStr,
        to_dir: &OwnedFd,
        to: &OsStr,
    ) -> rustix::io::Result<()> {
        let backup = self.make_backup(to_dir, to)?;
        let result = if self.opts.no_clobber || backup.is_some() {
            rename_noreplace(from_dir, from, to_dir, to)
        } else {
            rfs::renameat(from_dir, from, to_dir, to)
        };
        if let (Err(_), Some(backup)) = (&result, &backup)
            && let Err(e) = rename_noreplace(to_dir, backup, to_dir, to)
        {
            warn!("Could not restore {to:?} from its backup {backup:?}: {e}");
        }
        result
    }

    fn make_backup(&self, dir: &OwnedFd, name: &OsStr) -> rustix::io::Result<Option<OsString>> {
        if self.opts.backup == Backup::None {
            return Ok(None);
        }
        match rfs::statat(dir, name, AtFlags::SYMLINK_NOFOLLOW) {
            Err(Errno::NOENT) => return Ok(None),
            other => other?,
        };
        let last = last_backup(dir, name).map_err(|e| {
            warn!("Cannot look for backups of {name:?}: {e:#}");
            Errno::IO
        })?;
        if last.is_none() && self.opts.backup == Backup::Auto {
            return Ok(None);
        }
        let number = last.unwrap_or(0).checked_add(1).ok_or(Errno::OVERFLOW)?;
        let mut backup = name.to_owned();
        backup.push(format!(".~{number}~"));
        rename_noreplace(dir, name, dir, &backup)?;
        info!("Backed up {name:?} as {backup:?}");
        Ok(Some(backup))
    }

    fn move_across(
        &self,
        src_dir: &OwnedFd,
        src_name: &OsStr,
        src: &Stat,
        dst_dir: &OwnedFd,
        dst_name: &OsStr,
        dst: Option<&Stat>,
    ) -> Result<()> {
        if let Some(dst) = dst {
            // The same item, reached through two mounts. Going on would
            // replace it with its own copy and then delete that.
            if same_inode(src, dst) {
                bail!("source and destination are the same file");
            }
            if self.opts.backup == Backup::None && kind(dst) == FileType::Directory {
                let flags = OFlags::RDONLY | OFlags::DIRECTORY;
                let dir = open_at(dst_dir, Path::new(dst_name), flags, Mode::empty())?;
                if !list_dir(&dir)?.is_empty() {
                    bail!("destination directory is not empty");
                }
            }
        }

        let entries = self.scan(src_dir, src_name, &rfs::fstat(dst_dir)?)?;
        let staging = Staging::new(dst_dir)?;
        let top_dir = self.copy_tree(src_dir, &staging.fd, &entries)?;

        if !self.opts.no_fsync {
            debug!("Flushing to disk");
            rfs::syncfs(&staging.fd).context("cannot flush the copy to disk")?;
        }
        self.check_cancel()?;

        self.install(&staging.fd, src_name, dst_dir, dst_name)
            .context("cannot put the finished copy in place")?;

        // The copy is now live, so nothing below may undo it.
        if let Some(dir) = top_dir {
            // Moving a directory needs write permission on it, so its real
            // permissions could not be set any earlier.
            self.copy_meta(None, &dir, src, &entries[0].rel, None);
        }
        if !self.opts.no_fsync {
            rfs::fsync(dst_dir).context(
                "copied, but the destination could not be flushed, so the source was kept",
            )?;
        }
        drop(staging);
        self.remove_source(src_dir, &entries)
    }

    /// List the source tree, parents before children, checking that a move
    /// could be completed.
    fn scan(&self, root: &OwnedFd, name: &OsStr, dst_dir: &Stat) -> Result<Vec<Entry>> {
        let removable = |dir: &OwnedFd, name: &OsStr, shown: &Path| {
            let access = Access::WRITE_OK | Access::EXEC_OK;
            rfs::accessat(dir, name, access, AtFlags::EACCESS).with_context(|| {
                format!("cannot remove items from {shown:?} afterwards, so not moving")
            })
        };
        removable(root, OsStr::new("."), Path::new("the source's directory"))?;

        let mut entries = Vec::new();
        let mut pending = vec![PathBuf::from(name)];
        let mut bytes = 0;

        while let Some(rel) = pending.pop() {
            self.check_cancel()?;
            let (parent, base) = parent_at(root, &rel)?;
            let stat = rfs::statat(&parent, base, AtFlags::SYMLINK_NOFOLLOW)
                .with_context(|| format!("cannot examine {rel:?}"))?;

            match kind(&stat) {
                FileType::Directory => {
                    if same_inode(&stat, dst_dir) {
                        bail!("cannot move a directory into itself");
                    }
                    let flags = OFlags::RDONLY | OFlags::DIRECTORY;
                    let dir = open_at(root, &rel, flags, Mode::empty())
                        .with_context(|| format!("cannot open {rel:?}"))?;
                    let names = list_dir(&dir).with_context(|| format!("cannot read {rel:?}"))?;
                    if !names.is_empty() {
                        removable(&parent, base, &rel)?;
                    }
                    pending.extend(names.iter().map(|n| rel.join(n)));
                }
                FileType::RegularFile => bytes += stat.st_size as u64,
                FileType::Unknown => bail!("{rel:?} has an unsupported file type"),
                _ => {}
            }
            entries.push(Entry { rel, stat });
        }
        self.bar.inc_length(bytes);
        Ok(entries)
    }

    /// Copy everything into `to`. If the top level is a directory it is
    /// returned, still writable, for its permissions to be set later.
    fn copy_tree(&self, from: &OwnedFd, to: &OwnedFd, entries: &[Entry]) -> Result<Option<File>> {
        let mut files = Vec::new();
        let mut links = Vec::new();
        let mut seen: HashMap<(u64, u64), &Path> = HashMap::new();

        for entry in entries {
            self.check_cancel()?;
            let Entry { rel, stat } = entry;
            match entry.kind() {
                FileType::RegularFile => {
                    let id = (stat.st_dev, stat.st_ino);
                    match seen.get(&id) {
                        Some(first) if stat.st_nlink > 1 => {
                            links.push((*first, rel.as_path(), stat.st_size as u64));
                        }
                        _ => {
                            seen.insert(id, rel);
                            files.push(entry);
                        }
                    }
                }
                _ => self
                    .create_node(from, to, entry)
                    .with_context(|| format!("cannot copy {rel:?}"))?,
            }
        }

        let workers = self.opts.num_workers();
        let (file_workers, block_workers) = match self.opts.driver {
            Driver::Parfile => (workers.min(files.len()), 1),
            Driver::Parblock => (1, workers),
        };
        self.parallel(file_workers, files.into_iter(), |entry: &Entry| {
            self.copy_file(from, to, entry, block_workers)
                .with_context(|| format!("cannot copy {:?}", entry.rel))
        })?;

        for (first, rel, size) in links {
            let (old_dir, old) = parent_at(to, first)?;
            let (new_dir, new) = parent_at(to, rel)?;
            rfs::linkat(&old_dir, old, &new_dir, new, AtFlags::empty())
                .with_context(|| format!("cannot hard link {rel:?}"))?;
            self.bar.inc(size);
        }

        // Children first, as adding to a directory changes its timestamp and
        // needs it to be writable.
        let mut top = None;
        for (i, entry) in entries.iter().enumerate().rev() {
            if entry.kind() != FileType::Directory {
                continue;
            }
            let flags = OFlags::RDONLY | OFlags::DIRECTORY;
            let open = |root| {
                open_at(root, &entry.rel, flags, Mode::empty())
                    .map(File::from)
                    .with_context(|| format!("cannot open {:?}", entry.rel))
            };
            let (src, dst) = (open(from)?, open(to)?);
            let extra = (i == 0).then_some(Mode::RWXU);
            self.copy_meta(Some(&src), &dst, &entry.stat, &entry.rel, extra);
            if i == 0 {
                top = Some(dst);
            }
        }
        Ok(top)
    }

    /// Run `work` over all items on up to `n` threads, stopping at an error.
    fn parallel<T, I, F>(&self, n: usize, items: I, work: F) -> Result<()>
    where
        T: Send,
        I: Iterator<Item = T> + Send,
        F: Fn(T) -> Result<()> + Sync,
    {
        let items = Mutex::new(items);
        let failure: Mutex<Option<Error>> = Mutex::new(None);
        let stop = AtomicBool::new(false);

        let worker = || {
            while !stop.load(Ordering::Relaxed) {
                let Some(item) = items.lock().unwrap().next() else {
                    break;
                };
                if let Err(e) = self.check_cancel().and_then(|()| work(item)) {
                    stop.store(true, Ordering::Relaxed);
                    failure.lock().unwrap().get_or_insert(e);
                }
            }
        };
        if n <= 1 {
            worker();
        } else {
            // A panicking thread makes scope() panic too, so it can never be
            // mistaken for success.
            thread::scope(|s| {
                for _ in 0..n {
                    s.spawn(worker);
                }
            });
        }
        failure.into_inner().unwrap().map_or(Ok(()), Err)
    }

    fn copy_file(&self, from: &OwnedFd, to: &OwnedFd, entry: &Entry, workers: usize) -> Result<()> {
        // NONBLOCK so that a file swapped for a FIFO cannot make us hang.
        let flags = OFlags::RDONLY | OFlags::NONBLOCK | OFlags::NOCTTY;
        let src = File::from(open_at(from, &entry.rel, flags, Mode::empty())?);
        if !unchanged(&entry.stat, &rfs::fstat(&src)?) {
            bail!("the file changed while being moved");
        }

        let flags = OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL;
        let mode = Mode::RUSR | Mode::WUSR;
        let dst = File::from(open_at(to, &entry.rel, flags, mode)?);

        let size = entry.stat.st_size as u64;
        if self.try_reflink(&src, &dst)? {
            self.bar.inc(size);
        } else {
            self.copy_data(&src, &dst, size, workers)?;
        }

        let copied = rfs::fstat(&dst)?.st_size as u64;
        if copied != size || !unchanged(&entry.stat, &rfs::fstat(&src)?) {
            bail!("the file changed while being moved");
        }
        self.copy_meta(Some(&src), &dst, &entry.stat, &entry.rel, None);
        Ok(())
    }

    fn try_reflink(&self, src: &File, dst: &File) -> Result<bool> {
        match self.opts.reflink {
            Reflink::Never => Ok(false),
            Reflink::Auto => Ok(libfs::reflink(src, dst).unwrap_or(false)),
            Reflink::Always => match libfs::reflink(src, dst)? {
                true => Ok(true),
                false => bail!("reflink is not possible and --reflink=always is set"),
            },
        }
    }

    fn copy_data(&self, src: &File, dst: &File, size: u64, workers: usize) -> Result<()> {
        libfs::allocate_file(dst, size)?;

        let mut segments = Vec::new();
        if libfs::probably_sparse(src)? {
            let mut pos = 0;
            while pos < size {
                let (data, hole) = libfs::next_sparse_segments(src, dst, pos)?;
                if hole <= pos {
                    bail!("the file changed while being moved");
                }
                let (data, hole) = (data.min(size), hole.min(size));
                self.bar.inc(data - pos);
                segments.push((data, hole));
                pos = hole;
            }
        } else {
            segments.push((0, size));
        }

        let block = self.block_size;
        let blocks = segments.into_iter().flat_map(|(start, end)| {
            (start..end)
                .step_by(block as usize)
                .map(move |off| (off, block.min(end - off)))
        });
        self.parallel(workers, blocks, |(off, len)| {
            copy_block(src, dst, off, len)?;
            self.bar.inc(len);
            Ok(())
        })
    }

    /// Create a directory, symlink, FIFO, socket or device node.
    fn create_node(&self, from: &OwnedFd, to: &OwnedFd, entry: &Entry) -> Result<()> {
        let Entry { rel, stat } = entry;
        let (dst_dir, name) = parent_at(to, rel)?;
        match entry.kind() {
            FileType::Directory => {
                rfs::mkdirat(&dst_dir, name, Mode::RWXU)?;
                return Ok(());
            }
            FileType::Symlink => {
                let (src_dir, _) = parent_at(from, rel)?;
                let link = rfs::readlinkat(&src_dir, name, Vec::new())?;
                let link = OsString::from_vec(link.into_bytes());
                rfs::symlinkat(&link, &dst_dir, name)?;
            }
            other => {
                let mode = Mode::RUSR | Mode::WUSR;
                rfs::mknodat(&dst_dir, name, other, mode, stat.st_rdev)?;
            }
        }

        let nofollow = AtFlags::SYMLINK_NOFOLLOW;
        let (uid, gid) = (Uid::from_raw(stat.st_uid), Gid::from_raw(stat.st_gid));
        let made = rfs::statat(&dst_dir, name, nofollow)?;
        let mut owned = true;
        if (made.st_uid, made.st_gid) != (stat.st_uid, stat.st_gid) {
            let result = rfs::chownat(&dst_dir, name, Some(uid), Some(gid), nofollow);
            owned = result.is_ok();
            self.note_meta(rel, "owner", result);
        }
        if entry.kind() != FileType::Symlink {
            let mode = safe_mode(stat, owned, true);
            // The staging directory is private, so `name` is what we created.
            let result = rfs::chmodat(&dst_dir, name, mode, AtFlags::empty());
            self.note_meta(rel, "permissions", result);
        }
        let result = rfs::utimensat(&dst_dir, name, &times(stat), nofollow);
        self.note_meta(rel, "timestamps", result);
        Ok(())
    }

    /// Copy owner, extended attributes (with ACLs), permissions and times.
    ///
    /// As with `mv`, what the target cannot store is reported but does not
    /// stop the move; otherwise moving to a USB stick would be impossible.
    /// Access is never widened as a result, though.
    fn copy_meta(
        &self,
        src: Option<&File>,
        dst: &File,
        stat: &Stat,
        rel: &Path,
        extra: Option<Mode>,
    ) {
        // Changing owner clears setuid and capabilities, so it goes first.
        let is_owned =
            || rfs::fstat(dst).is_ok_and(|s| (s.st_uid, s.st_gid) == (stat.st_uid, stat.st_gid));
        if !is_owned() {
            let result = fchown(dst, Some(stat.st_uid), Some(stat.st_gid));
            if result.is_err() {
                // An ordinary user may still be able to set the group.
                let _ = fchown(dst, None, Some(stat.st_gid));
            }
            self.note_meta(rel, "owner", result);
        }

        let mut acl_ok = true;
        if let Some(src) = src {
            match src.list_xattr() {
                Ok(names) => {
                    for name in names {
                        let result = match src.get_xattr(&name) {
                            Ok(Some(value)) => dst.set_xattr(&name, &value),
                            Ok(None) => Ok(()),
                            Err(e) => Err(e),
                        };
                        if result.is_err() && name.as_bytes().starts_with(b"system.") {
                            acl_ok = false;
                        }
                        self.note_meta(rel, &name.to_string_lossy(), result);
                    }
                }
                Err(e) if e.raw_os_error() == Some(Errno::OPNOTSUPP.raw_os_error()) => {}
                Err(e) => {
                    acl_ok = false;
                    self.note_meta(rel, "extended attributes", Err::<(), _>(e));
                }
            }
        }

        let mode = safe_mode(stat, is_owned(), acl_ok) | extra.unwrap_or(Mode::empty());
        // On the second pass over a directory, keep earlier restrictions.
        let mode = match (src, rfs::fstat(dst)) {
            (None, Ok(now)) => mode & Mode::from_raw_mode(now.st_mode),
            _ => mode,
        };
        self.note_meta(rel, "permissions", rfs::fchmod(dst, mode));
        self.note_meta(rel, "timestamps", rfs::futimens(dst, &times(stat)));
    }

    fn note_meta<T, E: std::fmt::Display>(&self, rel: &Path, what: &str, result: Result<T, E>) {
        if let Err(e) = result {
            info!("Could not keep {what} of {rel:?}: {e}");
            self.lost_meta.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Delete what was copied, and only that. Anything which has changed or
    /// appeared since the scan is left alone and reported.
    fn remove_source(&self, root: &OwnedFd, entries: &[Entry]) -> Result<()> {
        let mut kept = 0;
        for entry in entries.iter().rev() {
            if let Err(e) = remove_entry(root, entry) {
                // One leftover also keeps every directory above it.
                if kept == 0 {
                    warn!("Did not remove {:?}: {e:#}", entry.rel);
                } else {
                    info!("Did not remove {:?}: {e:#}", entry.rel);
                }
                kept += 1;
            }
        }
        if kept > 0 {
            return Err(anyhow!(
                "copied completely, but {kept} item(s) were left in the source"
            ));
        }
        Ok(())
    }
}

fn remove_entry(root: &OwnedFd, entry: &Entry) -> Result<()> {
    let (dir, name) = parent_at(root, &entry.rel)?;
    let now = rfs::statat(&dir, name, AtFlags::SYMLINK_NOFOLLOW)?;
    if !unchanged(&entry.stat, &now) {
        bail!("it changed while being moved");
    }
    let flags = match entry.kind() {
        FileType::Directory => AtFlags::REMOVEDIR,
        _ => AtFlags::empty(),
    };
    Ok(rfs::unlinkat(&dir, name, flags)?)
}

/// The permissions to give a copy, reduced if its owner or ACL was not kept.
fn safe_mode(stat: &Stat, owned: bool, acl_ok: bool) -> Mode {
    let mut mode = stat.st_mode & 0o7777;
    if !owned {
        // Never create a setuid/setgid file for the wrong user or group.
        mode &= 0o777;
    }
    if !acl_ok {
        // With an ACL the group bits are only a mask, and could grant the
        // group access that the ACL denied.
        mode &= 0o7700;
    }
    Mode::from_raw_mode(mode)
}

/// Copy exactly `len` bytes at `off`, or fail.
fn copy_block(src: &File, dst: &File, mut off: u64, len: u64) -> Result<()> {
    let end = off + len;
    while off < end {
        match libfs::copy_file_offset(src, dst, end - off, off as i64) {
            Ok(n) if n > 0 => off += n as u64,
            // Either the file was cut short or the kernel can't copy between
            // these filesystems. Plain reads and writes will tell.
            _ => {
                let mut buf = vec![0; (end - off).min(1024 * 1024) as usize];
                while off < end {
                    let want = buf.len().min((end - off) as usize);
                    src.read_exact_at(&mut buf[..want], off)?;
                    dst.write_all_at(&buf[..want], off)?;
                    off += want as u64;
                }
            }
        }
    }
    Ok(())
}
