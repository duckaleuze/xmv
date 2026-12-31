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

mod engine;
mod options;
mod progress;

use std::collections::HashSet;
use std::ffi::OsString;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use anyhow::{Context, Result, bail};
use clap::Parser;
use log::error;
use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};

use crate::engine::Mover;
use crate::options::Opts;

fn init_logging(opts: &Opts) -> Result<()> {
    use simplelog::{ColorChoice, Config, SimpleLogger, TermLogger, TerminalMode};

    TermLogger::init(
        opts.log_level(),
        Config::default(),
        TerminalMode::Stderr,
        ColorChoice::Auto,
    )
    .or_else(|_| SimpleLogger::init(opts.log_level(), Config::default()))?;
    Ok(())
}

/// The first signal asks for a clean stop; a second one quits immediately.
fn init_signals() -> Result<Arc<AtomicBool>> {
    let cancel = Arc::new(AtomicBool::new(false));
    for sig in [SIGINT, SIGTERM, SIGHUP] {
        signal_hook::flag::register_conditional_shutdown(sig, 128 + sig, cancel.clone())?;
        signal_hook::flag::register(sig, cancel.clone())?;
    }
    Ok(cancel)
}

fn expand_globs(patterns: &[PathBuf]) -> Result<Vec<PathBuf>> {
    let mut paths = Vec::new();
    for pattern in patterns {
        let text = pattern
            .to_str()
            .with_context(|| format!("{pattern:?}: --glob needs valid UTF-8"))?;
        let before = paths.len();
        for path in glob::glob(text)? {
            paths.push(path?);
        }
        if paths.len() == before {
            bail!("{pattern:?}: no files match");
        }
    }
    Ok(paths)
}

fn run(opts: &Opts) -> Result<bool> {
    let (dest, sources) = match &opts.target_directory {
        Some(dir) => (dir, opts.paths.as_slice()),
        None => opts.paths.split_last().context("missing arguments")?,
    };
    if sources.is_empty() {
        bail!("missing destination after {dest:?}");
    }
    let sources = if opts.glob {
        expand_globs(sources)?
    } else {
        sources.to_vec()
    };

    let into_dir = !opts.no_target_directory && dest.is_dir();
    if !into_dir {
        if opts.target_directory.is_some() {
            bail!("{dest:?} is not a directory");
        }
        if sources.len() > 1 {
            bail!("multiple sources given, but {dest:?} is not a directory");
        }
        let slash = dest.as_os_str().as_bytes().ends_with(b"/");
        if slash && !sources[0].is_dir() {
            bail!("{dest:?} is not a directory");
        }
    }

    let mover = Mover::new(opts, init_signals()?)?;
    let mut used: HashSet<OsString> = HashSet::new();
    let mut all_ok = true;

    // Like `mv`, a problem with one source does not stop the others.
    for source in &sources {
        let result = match source.file_name() {
            None => Err(anyhow::anyhow!("refusing to move '.', '..' or '/'")),
            Some(name) if into_dir && !used.insert(name.to_owned()) => Err(anyhow::anyhow!(
                "another source with the same name was already moved there"
            )),
            Some(name) if into_dir => mover.move_path(source, dest, name),
            Some(_) => match dest.file_name() {
                Some(name) => mover.move_path(source, parent_of(dest), name),
                None => Err(anyhow::anyhow!("invalid destination {dest:?}")),
            },
        };
        if let Err(e) = result {
            error!("{source:?}: {e:#}");
            all_ok = false;
        }
        if mover.cancelled() {
            all_ok = false;
            break;
        }
    }
    mover.finish();
    Ok(all_ok)
}

pub fn parent_of(path: &Path) -> &Path {
    match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    }
}

fn main() -> ExitCode {
    let opts = Opts::parse();
    if let Err(e) = init_logging(&opts) {
        eprintln!("xmv: cannot start logging: {e}");
    }
    match run(&opts) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            error!("{e:#}");
            ExitCode::FAILURE
        }
    }
}
