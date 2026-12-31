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

//! End-to-end tests. Moves between filesystems go from /dev/shm to the
//! build directory, which must therefore be on different filesystems.

use std::ffi::OsStr;
use std::fs::{self, File, Permissions};
use std::io::Write;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{FileExt, FileTypeExt, MetadataExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{Duration, SystemTime};

use tempfile::{TempDir, tempdir_in};

struct Dirs {
    src: TempDir,
    dst: TempDir,
}

impl Dirs {
    fn across() -> Self {
        let src = tempdir_in("/dev/shm").unwrap();
        let dst = tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
        let dev = |d: &TempDir| d.path().metadata().unwrap().dev();
        assert_ne!(dev(&src), dev(&dst), "tests need two filesystems");
        Dirs { src, dst }
    }

    fn same() -> Self {
        let dir = || tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
        Dirs {
            src: dir(),
            dst: dir(),
        }
    }

    fn src(&self, name: &str) -> PathBuf {
        self.src.path().join(name)
    }

    fn dst(&self, name: &str) -> PathBuf {
        self.dst.path().join(name)
    }

    fn assert_no_staging(&self) {
        for item in fs::read_dir(self.dst.path()).unwrap() {
            let name = item.unwrap().file_name();
            assert!(!name.as_bytes().starts_with(b".xmv-"), "left {name:?}");
        }
    }
}

fn xmv<S: AsRef<OsStr>>(args: &[S]) -> Output {
    let out = Command::new(env!("CARGO_BIN_EXE_xmv"))
        .args(args)
        .output()
        .unwrap();
    println!("{}", String::from_utf8_lossy(&out.stderr));
    out
}

fn ok<S: AsRef<OsStr>>(args: &[S]) {
    assert!(xmv(args).status.success());
}

fn fails<S: AsRef<OsStr>>(args: &[S], message: &str) {
    let out = xmv(args);
    assert_eq!(out.status.code(), Some(1));
    let err = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(err.contains(message), "expected {message:?}");
}

fn exists(path: &Path) -> bool {
    path.symlink_metadata().is_ok()
}

fn mode(path: &Path) -> u32 {
    path.metadata().unwrap().mode() & 0o7777
}

fn chmod(path: &Path, mode: u32) {
    fs::set_permissions(path, Permissions::from_mode(mode)).unwrap();
}

fn is_root() -> bool {
    rustix::process::geteuid().is_root()
}

/// Data with no repeating blocks, so that misplaced ones are noticed.
fn pattern(len: usize) -> Vec<u8> {
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    let mut data = Vec::with_capacity(len + 8);
    while data.len() < len {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        data.extend_from_slice(&state.to_le_bytes());
    }
    data.truncate(len);
    data
}

#[test]
fn rename_keeps_inode() {
    let d = Dirs::same();
    fs::write(d.src("a"), "data").unwrap();
    let ino = d.src("a").metadata().unwrap().ino();
    ok(&[d.src("a"), d.dst("b")]);
    assert_eq!(d.dst("b").metadata().unwrap().ino(), ino);
    assert!(!exists(&d.src("a")));
}

#[test]
fn moves_into_directory() {
    for d in [Dirs::same(), Dirs::across()] {
        fs::write(d.src("a"), "1").unwrap();
        fs::write(d.src("b"), "2").unwrap();
        ok(&[&d.src("a"), &d.src("b"), &d.dst.path().to_path_buf()]);
        assert_eq!(fs::read(d.dst("a")).unwrap(), b"1");
        assert_eq!(fs::read(d.dst("b")).unwrap(), b"2");
        assert!(!exists(&d.src("a")) && !exists(&d.src("b")));
        d.assert_no_staging();
    }
}

#[test]
fn target_directory_and_glob() {
    let d = Dirs::across();
    fs::write(d.src("a.txt"), "1").unwrap();
    fs::write(d.src("b.txt"), "2").unwrap();
    fs::write(d.src("c.bin"), "3").unwrap();
    let dst = d.dst.path().as_os_str();
    ok(&[
        OsStr::new("-g"),
        OsStr::new("-t"),
        dst,
        d.src("*.txt").as_os_str(),
    ]);
    assert!(exists(&d.dst("a.txt")) && exists(&d.dst("b.txt")));
    assert!(exists(&d.src("c.bin")));
    fails(
        &[OsStr::new("-g"), d.src("*.zip").as_os_str(), dst],
        "no files match",
    );
}

#[test]
fn across_keeps_metadata() {
    let d = Dirs::across();
    let file = d.src("a");
    fs::write(&file, "data").unwrap();
    chmod(&file, 0o4751);
    let past = SystemTime::now() - Duration::from_secs(86400 * 365);
    File::open(&file).unwrap().set_modified(past).unwrap();
    let has_xattr = xattr::set(&file, "user.test", b"value").is_ok();

    ok(&[&file, &d.dst("a")]);
    assert_eq!(mode(&d.dst("a")), 0o4751);
    assert_eq!(d.dst("a").metadata().unwrap().modified().unwrap(), past);
    if has_xattr {
        assert_eq!(
            xattr::get(d.dst("a"), "user.test").unwrap().unwrap(),
            b"value"
        );
    }
    assert!(!exists(&file));
}

#[test]
fn across_large_file_with_both_drivers() {
    let data = pattern(10 * 1024 * 1024 + 123);
    for driver in ["parfile", "parblock"] {
        let d = Dirs::across();
        fs::write(d.src("a"), &data).unwrap();
        let (src, dst) = (d.src("a"), d.dst("a"));
        ok(&[
            "--driver",
            driver,
            src.to_str().unwrap(),
            dst.to_str().unwrap(),
        ]);
        assert!(
            fs::read(d.dst("a")).unwrap() == data,
            "{driver} corrupted data"
        );
        assert!(!exists(&d.src("a")));
    }
}

#[test]
fn across_sparse_file() {
    for driver in ["parfile", "parblock"] {
        let d = Dirs::across();
        let len = 64 * 1024 * 1024;
        let file = File::create(d.src("a")).unwrap();
        file.set_len(len).unwrap();
        file.write_all_at(b"middle", 20_000_000).unwrap();
        file.write_all_at(b"later", 40_000_001).unwrap();
        let expected = fs::read(d.src("a")).unwrap();

        let (src, dst) = (d.src("a"), d.dst("a"));
        ok(&[
            "--driver",
            driver,
            src.to_str().unwrap(),
            dst.to_str().unwrap(),
        ]);
        assert!(fs::read(&dst).unwrap() == expected);
        assert!(
            dst.metadata().unwrap().blocks() * 512 < len / 4,
            "not sparse"
        );
    }
}

#[test]
fn across_tree() {
    let d = Dirs::across();
    let top = d.src("top");
    fs::create_dir_all(top.join("sub/empty")).unwrap();
    for i in 0..200 {
        fs::write(top.join(format!("sub/{i}")), format!("file {i}")).unwrap();
    }
    fs::write(top.join("one"), "linked").unwrap();
    fs::hard_link(top.join("one"), top.join("sub/two")).unwrap();
    symlink("does/not/exist", top.join("dangling")).unwrap();
    symlink("/etc", top.join("dirlink")).unwrap();
    let weird = OsStr::from_bytes(b"not\xffutf8\n");
    fs::write(top.join(weird), "weird").unwrap();
    assert!(
        Command::new("mkfifo")
            .arg(top.join("fifo"))
            .status()
            .unwrap()
            .success()
    );
    chmod(&top.join("sub"), 0o750);
    let past = SystemTime::now() - Duration::from_secs(86400 * 30);
    File::open(top.join("sub"))
        .unwrap()
        .set_modified(past)
        .unwrap();
    File::open(&top).unwrap().set_modified(past).unwrap();

    ok(&[&top, &d.dst("new")]);
    let new = d.dst("new");
    for i in 0..200 {
        let text = fs::read_to_string(new.join(format!("sub/{i}"))).unwrap();
        assert_eq!(text, format!("file {i}"));
    }
    assert!(new.join("sub/empty").is_dir());
    let ino = |p: &str| new.join(p).metadata().unwrap().ino();
    assert_eq!(ino("one"), ino("sub/two"));
    assert_eq!(
        fs::read_link(new.join("dangling")).unwrap(),
        Path::new("does/not/exist")
    );
    assert_eq!(
        fs::read_link(new.join("dirlink")).unwrap(),
        Path::new("/etc")
    );
    assert_eq!(fs::read(new.join(weird)).unwrap(), b"weird");
    assert!(
        new.join("fifo")
            .symlink_metadata()
            .unwrap()
            .file_type()
            .is_fifo()
    );
    assert_eq!(mode(&new.join("sub")), 0o750);
    assert_eq!(
        new.join("sub").metadata().unwrap().modified().unwrap(),
        past
    );
    assert_eq!(new.metadata().unwrap().modified().unwrap(), past);
    assert!(!exists(&top));
    d.assert_no_staging();
}

#[test]
fn across_symlink_is_not_followed() {
    let d = Dirs::across();
    fs::write(d.src("real"), "keep").unwrap();
    symlink(d.src("real"), d.src("link")).unwrap();
    ok(&[d.src("link"), d.dst("link")]);
    assert_eq!(fs::read_link(d.dst("link")).unwrap(), d.src("real"));
    assert_eq!(fs::read(d.src("real")).unwrap(), b"keep");
}

#[test]
fn across_read_only_empty_directory() {
    let d = Dirs::across();
    fs::create_dir(d.src("ro")).unwrap();
    chmod(&d.src("ro"), 0o555);
    ok(&[d.src("ro"), d.dst("ro")]);
    assert_eq!(mode(&d.dst("ro")), 0o555);
    assert!(!exists(&d.src("ro")));
}

#[test]
fn overwrites_by_default() {
    for d in [Dirs::same(), Dirs::across()] {
        fs::write(d.src("a"), "new").unwrap();
        fs::write(d.dst("a"), "old and longer").unwrap();
        ok(&[d.src("a"), d.dst("a")]);
        assert_eq!(fs::read(d.dst("a")).unwrap(), b"new");
    }
}

#[test]
fn overwriting_a_symlink_leaves_its_target() {
    for d in [Dirs::same(), Dirs::across()] {
        fs::write(d.src("a"), "new").unwrap();
        fs::write(d.dst("victim"), "safe").unwrap();
        symlink("victim", d.dst("a")).unwrap();
        ok(&[d.src("a"), d.dst("a")]);
        assert_eq!(fs::read(d.dst("a")).unwrap(), b"new");
        assert_eq!(fs::read(d.dst("victim")).unwrap(), b"safe");
    }
}

#[test]
fn no_clobber() {
    for d in [Dirs::same(), Dirs::across()] {
        fs::write(d.src("a"), "new").unwrap();
        fs::write(d.dst("a"), "old").unwrap();
        let (src, dst) = (d.src("a"), d.dst("a"));
        fails(
            &[OsStr::new("-n"), src.as_os_str(), dst.as_os_str()],
            "--no-clobber",
        );
        assert_eq!(fs::read(&src).unwrap(), b"new");
        assert_eq!(fs::read(&dst).unwrap(), b"old");
    }
}

#[test]
fn numbered_backups() {
    for d in [Dirs::same(), Dirs::across()] {
        fs::write(d.dst("a"), "0").unwrap();
        for i in 1..=11 {
            fs::write(d.src("a"), i.to_string()).unwrap();
            let (src, dst) = (d.src("a"), d.dst("a"));
            ok(&[
                "--backup=numbered",
                src.to_str().unwrap(),
                dst.to_str().unwrap(),
            ]);
        }
        assert_eq!(fs::read(d.dst("a")).unwrap(), b"11");
        assert_eq!(fs::read(d.dst("a.~1~")).unwrap(), b"0");
        assert_eq!(fs::read(d.dst("a.~11~")).unwrap(), b"10");
    }
}

#[test]
fn directory_conflicts_change_nothing() {
    for d in [Dirs::same(), Dirs::across()] {
        fs::create_dir(d.src("x")).unwrap();
        fs::write(d.src("x/new"), "new").unwrap();
        fs::write(d.src("file"), "file").unwrap();
        fs::create_dir(d.dst("x")).unwrap();
        fs::write(d.dst("x/old"), "old").unwrap();
        fs::write(d.dst("plain"), "plain").unwrap();

        // Onto a directory that is not empty, both ways of naming it.
        fails(&[d.src("x"), d.dst.path().to_path_buf()], "not empty");
        let (src, dst) = (d.src("x"), d.dst("x"));
        fails(
            &[OsStr::new("-T"), src.as_os_str(), dst.as_os_str()],
            "not empty",
        );
        // Type mismatches.
        fails(
            &[d.src("x"), d.dst("plain")],
            "cannot overwrite non-directory",
        );
        let file = d.src("file");
        fails(
            &[OsStr::new("-T"), file.as_os_str(), dst.as_os_str()],
            "cannot overwrite directory",
        );

        assert_eq!(fs::read(d.src("x/new")).unwrap(), b"new");
        assert_eq!(fs::read(d.src("file")).unwrap(), b"file");
        assert_eq!(fs::read(d.dst("x/old")).unwrap(), b"old");
        assert_eq!(fs::read(d.dst("plain")).unwrap(), b"plain");
        d.assert_no_staging();
    }
}

#[test]
fn same_file_is_refused() {
    let d = Dirs::same();
    fs::write(d.src("a"), "data").unwrap();
    fs::hard_link(d.src("a"), d.src("b")).unwrap();
    fails(&[d.src("a"), d.src("a")], "same file");
    fails(&[d.src("a"), d.src("b")], "same file");
    symlink(d.src.path(), d.dst("alias")).unwrap();
    fails(&[d.src("a"), d.dst("alias")], "same file");
    assert_eq!(fs::read(d.src("a")).unwrap(), b"data");
    assert_eq!(fs::read(d.src("b")).unwrap(), b"data");
}

#[test]
fn directory_into_itself_is_refused() {
    let d = Dirs::same();
    fs::create_dir_all(d.src("x/y")).unwrap();
    fails(&[d.src("x"), d.src("x/y")], "into itself");
    assert!(d.src("x/y").is_dir());
}

#[test]
fn same_name_twice_does_not_overwrite() {
    let d = Dirs::across();
    fs::create_dir(d.src("1")).unwrap();
    fs::create_dir(d.src("2")).unwrap();
    fs::write(d.src("1/a"), "first").unwrap();
    fs::write(d.src("2/a"), "second").unwrap();
    fails(
        &[d.src("1/a"), d.src("2/a"), d.dst.path().to_path_buf()],
        "same name",
    );
    assert_eq!(fs::read(d.dst("a")).unwrap(), b"first");
    assert_eq!(fs::read(d.src("2/a")).unwrap(), b"second");
}

#[test]
fn bad_arguments() {
    let d = Dirs::same();
    fs::write(d.src("a"), "1").unwrap();
    fs::write(d.src("b"), "2").unwrap();
    fails(&[d.src("a")], "missing destination");
    fails(&[d.src("missing"), d.dst("x")], "no such file");
    fails(&[d.src("a"), d.src("b"), d.dst("x")], "not a directory");
    fails(&[d.src("a"), d.dst("x/")], "not a directory");
    fails(&[Path::new("/"), d.dst.path()], "refusing");
    assert!(exists(&d.src("a")) && exists(&d.src("b")));
}

#[test]
fn one_failure_does_not_stop_the_rest() {
    let d = Dirs::across();
    fs::write(d.src("b"), "2").unwrap();
    fails(
        &[d.src("missing"), d.src("b"), d.dst.path().to_path_buf()],
        "no such file",
    );
    assert_eq!(fs::read(d.dst("b")).unwrap(), b"2");
}

#[test]
fn unreadable_file_leaves_everything() {
    if is_root() {
        return;
    }
    let d = Dirs::across();
    fs::create_dir_all(d.src("x/locked")).unwrap();
    for i in 0..50 {
        fs::write(d.src(&format!("x/{i}")), "data").unwrap();
    }
    fs::write(d.src("x/secret"), "secret").unwrap();
    chmod(&d.src("x/secret"), 0o000);
    fails(&[d.src("x"), d.dst("x")], "cannot copy");
    assert_eq!(fs::read_dir(d.src("x")).unwrap().count(), 52);
    assert!(!exists(&d.dst("x")));
    d.assert_no_staging();
}

#[test]
fn unremovable_source_is_not_copied() {
    if is_root() {
        return;
    }
    let d = Dirs::across();
    fs::create_dir_all(d.src("x/ro")).unwrap();
    fs::write(d.src("x/ro/a"), "data").unwrap();
    chmod(&d.src("x/ro"), 0o555);
    fails(&[d.src("x"), d.dst("x")], "not moving");
    assert_eq!(fs::read(d.src("x/ro/a")).unwrap(), b"data");
    assert!(!exists(&d.dst("x")));
    chmod(&d.src("x/ro"), 0o755);
}

#[test]
fn file_written_during_move_is_not_lost() {
    let d = Dirs::across();
    fs::write(d.src("log"), pattern(64 * 1024 * 1024)).unwrap();
    let mut log = File::options().append(true).open(d.src("log")).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_xmv"))
        .args([d.src("log"), d.dst("log")])
        .spawn()
        .unwrap();
    let mut written = 0;
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        // Stop once unlinked: later writes could not be saved by anyone.
        if exists(&d.src("log")) {
            log.write_all(b"x").unwrap();
            written += 1;
        }
    };
    assert!(written > 0);
    assert!(!status.success());
    let size = d.src("log").metadata().unwrap().len();
    assert_eq!(size, 64 * 1024 * 1024 + written);
}
