//! DiscJuggler's `.cdi`: the tracks' sectors one after another from the file's start, each track's pregap kept,
//! then a descriptor of the sessions and tracks; the file's last 8 bytes give its version and where the descriptor
//! is. Dreamcast self-boot discs come this way: an audio track in the first session, the data track (from about
//! LBA 11702) in the second. The layout is the one cdirip and libmirage read (versions 2, 3 and 3.5).

use super::{Region, Stored, Track, size};
use crate::io::DiscFile;
use anyhow::{Context, Result, bail, ensure};
use std::io::{Read, Seek, SeekFrom};
use std::sync::Arc;

const V2: u32 = 0x8000_0004;
const V3: u32 = 0x8000_0005;
const V35: u32 = 0x8000_0006;
const TRACK_MARK: [u8; 10] = [0, 0, 1, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0xFF];

/// The descriptor's bytes, read in order.
struct Cursor<'a> {
    d: &'a [u8],
    at: usize,
}

impl Cursor<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8]> {
        let r = self.d.get(self.at..self.at + n).context("the CDI descriptor ends early")?;
        self.at += n;
        Ok(r)
    }
    fn skip(&mut self, n: usize) -> Result<()> {
        self.take(n).map(|_| ())
    }
    fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }
    fn u32(&mut self) -> Result<u32> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
}

/// A track as the descriptor gives it.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct CdiTrack {
    /// 0 audio, 1 Mode 1, 2 Mode 2
    pub mode: u32,
    pub pregap: u64,
    /// the sectors after the pregap
    pub length: u64,
    /// the disc address of the sector after the pregap (INDEX 01)
    pub start: u64,
    /// pregap and length
    pub total: u64,
    pub sector: u64,
}

/// The tracks the descriptor `d` (of a file of version `version`) lists, in order.
pub(super) fn parse(d: &[u8], version: u32) -> Result<Vec<CdiTrack>> {
    let mut c = Cursor { d, at: 0 };
    let mut out = Vec::new();
    let sessions = c.u16()?;
    ensure!(sessions <= 99, "the CDI descriptor lists {sessions} sessions");
    for _ in 0..sessions {
        let tracks = c.u16()?;
        ensure!(tracks <= 99, "a CDI session lists {tracks} tracks");
        for _ in 0..tracks {
            // (DiscJuggler 3.00.780 and later: 8 more bytes)
            if c.u32()? != 0 {
                c.skip(8)?;
            }
            ensure!(c.take(10)? == TRACK_MARK && c.take(10)? == TRACK_MARK, "a CDI track has no start mark");
            c.skip(4)?;
            let name = c.u8()? as usize;
            c.skip(name + 11 + 4 + 4)?;
            // (DiscJuggler 4)
            if c.u32()? == 0x8000_0000 {
                c.skip(8)?;
            }
            c.skip(2)?;
            let pregap = c.u32()? as u64;
            let length = c.u32()? as u64;
            c.skip(6)?;
            let mode = c.u32()?;
            c.skip(12)?;
            let start = c.u32()? as u64;
            let total = c.u32()? as u64;
            c.skip(16)?;
            let sector = match c.u32()? {
                0 => 2048,
                1 => 2336,
                2 => 2352,
                4 => 2448,
                other => bail!("a CDI track has sector size code {other}"),
            };
            ensure!(mode <= 2, "a CDI track has mode {mode}");
            ensure!(pregap + length <= total, "a CDI track's pregap and length are more than its sectors");
            c.skip(29)?;
            if version != V2 {
                c.skip(5)?;
                // (DiscJuggler 3.00.780 and later)
                if c.u32()? == 0xFFFF_FFFF {
                    c.skip(78)?;
                }
            }
            out.push(CdiTrack { mode, pregap, length, start, total, sector });
        }
        c.skip(12)?;
        if version != V2 {
            c.skip(1)?;
        }
    }
    ensure!(!out.is_empty(), "the CDI lists no tracks");
    Ok(out)
}

/// The tracks of the `.cdi` `file`.
pub fn tracks(file: Arc<dyn DiscFile>, name: &str) -> Result<Vec<Track>> {
    let len = size(file.as_ref())?;
    ensure!(len >= 8, "{name} is too short for a CDI image");
    let mut f = file.open()?;
    let mut tail = [0; 8];
    f.seek(SeekFrom::Start(len - 8))?;
    f.read_exact(&mut tail)?;
    let version = u32::from_le_bytes([tail[0], tail[1], tail[2], tail[3]]);
    let offset = u32::from_le_bytes([tail[4], tail[5], tail[6], tail[7]]) as u64;
    let at = match version {
        V35 => len.checked_sub(offset),
        V2 | V3 => Some(offset),
        _ => None,
    };
    let Some(at) = at.filter(|&a| a < len - 8) else {
        bail!("{name} is not a DiscJuggler image this reads (version {version:#x})")
    };
    let mut d = Vec::new();
    f.seek(SeekFrom::Start(at))?;
    f.take(len - 8 - at).read_to_end(&mut d)?;
    let found = parse(&d, version).with_context(|| format!("{name}: its track list"))?;
    let mut tracks = Vec::new();
    let mut pos = 0u64;
    for (i, t) in found.iter().enumerate() {
        let number = u8::try_from(i + 1).context("too many tracks")?;
        let audio = t.mode == 0;
        let (stored, stride) = match t.sector {
            2048 => (Stored::Data, 2048),
            2336 => (Stored::Mode2, 2336),
            2352 => (Stored::Raw, 2352),
            _ => (Stored::Raw, 2448),
        };
        ensure!(!(audio && stored != Stored::Raw), "{name}: audio track {number} keeps {} bytes a sector", t.sector);
        ensure!(pos + t.total * stride <= at, "{name}: track {number} runs past the image's sectors");
        // an audio track from its pregap, a data track from INDEX 01 (as a split .bin holds them)
        let (offset, first, sectors) = if audio {
            (pos, t.start.saturating_sub(t.pregap), t.total)
        } else {
            (pos + t.pregap * stride, t.start, t.length)
        };
        tracks.push(Track {
            number,
            audio,
            lba: first,
            silence: 0,
            sectors,
            name: format!("{name} (Track {number})"),
            region: Region { file: file.clone(), offset, stride, stored, swap: false },
        });
        pos += t.total * stride;
    }
    Ok(tracks)
}
