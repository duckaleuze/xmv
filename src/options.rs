/*
 * Copyright © 2018, Steve Smith <tarkasteve@gmail.com>
 * Copyright © 2026, duckaleuze
 *
 * This file is based on part of xcp <https://github.com/tarka/xcp> and was
 * modified for xmv in December 2026.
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

use std::path::PathBuf;

use clap::{ArgAction, Parser, ValueEnum};
use log::LevelFilter;
use unbytify::unbytify;

#[derive(Clone, Copy, Debug, PartialEq, ValueEnum)]
pub enum Driver {
    /// Copy several files at once.
    Parfile,
    /// Copy one file at a time, several blocks at once.
    Parblock,
}

#[derive(Clone, Copy, Debug, PartialEq, ValueEnum)]
pub enum Reflink {
    Auto,
    Always,
    Never,
}

#[derive(Clone, Copy, Debug, PartialEq, ValueEnum)]
pub enum Backup {
    #[value(alias = "off")]
    None,
    Auto,
    Numbered,
}

#[derive(Clone, Debug, Parser)]
#[command(
    name = "xmv",
    about = "An extended `mv` with progress and safe, parallel moves between filesystems.",
    after_help = "Based on xcp by Steve Smith <https://github.com/tarka/xcp>.\n\
                  Licensed under GPL-3.0-only. This program comes with NO WARRANTY.",
    version
)]
pub struct Opts {
    /// Verbosity. Can be specified multiple times to increase logging.
    #[arg(short, long, action = ArgAction::Count)]
    pub verbose: u8,

    /// Number of parallel workers; 0 means one per logical CPU.
    #[arg(short, long, default_value = "4")]
    pub workers: usize,

    /// Block size for copies between filesystems, e.g. "4MB".
    #[arg(long, default_value = "1MB", value_parser = unbytify)]
    pub block_size: u64,

    /// Do not overwrite an existing file; report an error instead.
    #[arg(short, long, conflicts_with = "force")]
    pub no_clobber: bool,

    /// Overwrite files. This is the default; for `mv` compatibility only.
    #[arg(short, long)]
    pub force: bool,

    /// Expand file patterns natively (the shell may still do so first).
    #[arg(short, long)]
    pub glob: bool,

    /// Disable the progress bar.
    #[arg(long)]
    pub no_progress: bool,

    /// How to parallelise copies between filesystems.
    #[arg(long, value_enum, default_value = "parfile")]
    pub driver: Driver,

    /// Treat the destination as the new name, never as a directory to move into.
    #[arg(short = 'T', long, conflicts_with = "target_directory")]
    pub no_target_directory: bool,

    /// Move all sources into this directory.
    #[arg(short, long, value_name = "DIR")]
    pub target_directory: Option<PathBuf>,

    /// Do not flush copies to disk before deleting the originals.
    ///
    /// Faster, but a crash or power cut right after a move between
    /// filesystems can then lose data.
    #[arg(long)]
    pub no_fsync: bool,

    /// Whether to share data blocks when copying between subvolumes.
    ///
    /// 'always' fails if it is not possible. With 'never' the kernel may
    /// still choose to share blocks.
    #[arg(long, value_enum, default_value = "auto")]
    pub reflink: Reflink,

    /// Whether to keep a numbered backup (`file.txt.~1~`) of overwritten files.
    ///
    /// 'auto' only makes one if a numbered backup already exists.
    #[arg(long, value_enum, default_value = "none")]
    pub backup: Backup,

    /// Source(s), followed by the destination unless -t is used.
    #[arg(required = true)]
    pub paths: Vec<PathBuf>,
}

impl Opts {
    pub fn log_level(&self) -> LevelFilter {
        match self.verbose {
            0 => LevelFilter::Warn,
            1 => LevelFilter::Info,
            2 => LevelFilter::Debug,
            _ => LevelFilter::Trace,
        }
    }

    pub fn num_workers(&self) -> usize {
        match self.workers {
            0 => std::thread::available_parallelism().map_or(1, |n| n.get()),
            n => n,
        }
    }
}
