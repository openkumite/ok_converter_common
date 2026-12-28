//! A `.gdi`: a Dreamcast GD-ROM as a sheet and one file per track. Its first line is the number of tracks; each
//! next line is `number lba type sector-size file offset`, type 4 for data and 0 for audio, the file name in quotes
//! when it has spaces. Track 3 starts the high-density area at LBA 45000, where the game's files are.

use super::sheet::words;
use super::{Folder, Region, Stored, Track, find, size};
use anyhow::{Context, Result, bail, ensure};

/// The tracks of the `.gdi` `text` (named `gdi`), its files in `folder`.
pub fn tracks(folder: &dyn Folder, text: &str, gdi: &str) -> Result<Vec<Track>> {
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    let count: usize = lines
        .next()
        .and_then(|l| l.parse().ok())
        .with_context(|| format!("{gdi} is not a GD-ROM sheet: its first line is not the number of tracks"))?;
    ensure!((1..=99).contains(&count), "{gdi} lists {count} tracks");
    let mut tracks = Vec::new();
    for line in lines.take(count) {
        let w = words(line);
        let num = |i: usize| -> Result<u64> {
            w.get(i).and_then(|v| v.parse().ok()).with_context(|| format!("{gdi}: the line {line:?}"))
        };
        ensure!(w.len() >= 5, "{gdi}: the line {line:?} is short");
        let (number, lba, kind, sector) = (num(0)?, num(1)?, num(2)?, num(3)?);
        let offset = if w.len() > 5 { num(5)? } else { 0 };
        let audio = match kind {
            0 => true,
            4 => false,
            other => bail!("{gdi}: track {number} has type {other}"),
        };
        let stored = match (audio, sector) {
            (_, 2352) => Stored::Raw,
            (false, 2336) => Stored::Mode2,
            (false, 2048) => Stored::Data,
            _ => bail!("{gdi}: track {number} has {sector}-byte sectors"),
        };
        let file = find(folder, &w[4])?.with_context(|| format!("{gdi} names {}, which is not beside it", w[4]))?;
        let bytes = size(file.as_ref())?.saturating_sub(offset);
        tracks.push(Track {
            number: u8::try_from(number).with_context(|| format!("{gdi}: track {number}"))?,
            audio,
            lba,
            silence: 0,
            sectors: bytes / sector,
            name: file.name(),
            region: Region { file, offset, stride: sector, stored, swap: false },
        });
    }
    ensure!(tracks.len() == count, "{gdi} lists {} of its {count} tracks", tracks.len());
    tracks.sort_by_key(|t| t.number);
    Ok(tracks)
}
