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

use anyhow::Result;
use indicatif::{ProgressBar, ProgressStyle};
use terminal_size::Width;

/// Nothing is drawn until the first update, so plain renames stay silent.
pub fn create_bar(enabled: bool) -> Result<ProgressBar> {
    if !enabled {
        return Ok(ProgressBar::hidden());
    }
    let template = match terminal_size::terminal_size() {
        Some((Width(width), _)) if width < 160 => {
            "[{wide_bar:.cyan/blue}]\n{bytes:>11} / {total_bytes:<11} | {percent:>3}% | {bytes_per_sec:^13} | {eta_precise} remaining"
        }
        _ => {
            "[{wide_bar:.cyan/blue}] {bytes:>11} / {total_bytes:<11} | {percent:>3}% | {bytes_per_sec:^13} | {eta_precise} remaining"
        }
    };
    let style = ProgressStyle::default_bar()
        .template(template)?
        .progress_chars("#>-");
    Ok(ProgressBar::new(0).with_style(style))
}
