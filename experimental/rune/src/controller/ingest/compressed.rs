//! Fixed-size probes only. Never run an unverified decode to discover duration.
use super::{Format, Wave};
use anyhow::{Context, Result, ensure};
use std::io::{Read, Seek, SeekFrom};

fn be24(bytes: &[u8]) -> u32 {
    u32::from_be_bytes([0, bytes[0], bytes[1], bytes[2]])
}

pub(super) fn flac(mut input: impl Read + Seek, size: u64) -> Result<Wave> {
    let mut header = [0; 42];
    input.read_exact(&mut header)?;
    ensure!(
        header[4] & 127 == 0 && be24(&header[5..]) == 34,
        "Expected FLAC STREAMINFO"
    );
    let min = u16::from_be_bytes(header[8..10].try_into()?);
    let max = u16::from_be_bytes(header[10..12].try_into()?);
    ensure!(
        min >= 16 && min <= max && max <= 16384,
        "Unsupported FLAC block size"
    );
    let packed = u64::from_be_bytes(header[18..26].try_into()?);
    let rate = (packed >> 44) as u32;
    let channels = ((packed >> 41) & 7) as u16 + 1;
    let frames = packed & 0xf_ffff_ffff;
    ensure!(
        (1..=655_350).contains(&rate) && frames > 0,
        "Missing FLAC rate or sample count"
    );

    // Bound metadata independently of PCM. Reject artwork, application data,
    // duplicate stream info and oversized tags before the metadata reader runs.
    let mut last = header[4] & 128 != 0;
    let mut pos = 42;
    for _ in 0..32 {
        if last {
            ensure!(pos < size, "Missing FLAC frames");
            return Ok(Wave {
                format: Format::Flac,
                channels,
                rate,
                frames,
            });
        }
        let mut block = [0; 4];
        input.read_exact(&mut block)?;
        last = block[0] & 128 != 0;
        let len = u64::from(be24(&block[1..]));
        pos += 4 + len;
        ensure!(
            pos < size && pos <= 262144,
            "Invalid or large FLAC metadata"
        );
        match block[0] & 127 {
            1 => (),
            3 if len.is_multiple_of(18) => (),
            4 if len <= 16384 => comments(&mut input, len)?,
            _ => anyhow::bail!("Unsupported FLAC metadata"),
        }
        input.seek(SeekFrom::Start(pos))?;
    }
    anyhow::bail!("Too many FLAC metadata blocks")
}

fn comments(input: &mut impl Read, len: u64) -> Result<()> {
    let mut data = [0; 16384];
    input.read_exact(&mut data[..len as usize])?;
    let mut bytes = &data[..len as usize];
    let word = |bytes: &mut &[u8]| -> Result<usize> {
        let mut field = [0; 4];
        bytes.read_exact(&mut field)?;
        Ok(u32::from_le_bytes(field) as usize)
    };
    let vendor = word(&mut bytes)?;
    bytes = bytes.get(vendor..).context("Invalid FLAC vendor")?;
    let count = word(&mut bytes)?;
    ensure!(count <= 128, "Too many FLAC tags");
    for _ in 0..count {
        let n = word(&mut bytes)?;
        bytes = bytes.get(n..).context("Invalid FLAC comment")?;
    }
    ensure!(bytes.is_empty(), "Invalid FLAC comments");
    Ok(())
}

// Only ordinary, uncompressed ID3v2.3/4 text fields. Never let a tag supply
// a decompressed length or hide a different container before the first frame.
fn id3(input: &mut impl Read) -> Result<u64> {
    let mut header = [0; 10];
    input.read_exact(&mut header)?;
    let syncsafe = |field: &[u8]| -> Result<usize> {
        ensure!(field.iter().all(|&b| b < 128), "Invalid ID3 size");
        Ok(field.iter().fold(0, |n, &b| n * 128 + usize::from(b)))
    };
    ensure!(
        matches!(header[3], 3 | 4) && header[5] == 0,
        "Unsupported ID3 header"
    );
    let size = syncsafe(&header[6..])?;
    let mut data = [0; 16384];
    let mut tags = data.get_mut(..size).context("ID3 too large")?;
    input.read_exact(tags)?;
    while tags.first().is_some_and(|&v| v != 0) {
        ensure!(
            tags.len() >= 10 && tags[0] == b'T' && tags[8..10] == [0, 0],
            "Expected plain ID3 text"
        );
        let n = if header[3] == 4 {
            syncsafe(&tags[4..8])?
        } else {
            u32::from_be_bytes(tags[4..8].try_into()?) as usize
        };
        tags = tags[10..].get_mut(n..).context("Truncated ID3 text")?;
    }
    ensure!(tags.iter().all(|&b| b == 0), "Invalid ID3 padding");
    Ok(10 + size as u64)
}

pub(super) fn mp3(mut input: impl Read + Seek, size: u64) -> Result<Wave> {
    let mut magic = [0; 3];
    input.read_exact(&mut magic)?;
    input.rewind()?;
    let mut pos = if &magic == b"ID3" {
        id3(&mut input)?
    } else {
        0
    };
    let mut geometry = None;
    let mut count = 0u64;
    let mut gapless = None;
    let mut packet = [0; 1441];
    while pos < size {
        input.read_exact(&mut packet[..4])?;
        ensure!(
            packet[0] == 255 && packet[1] & 254 == 250,
            "Expected MPEG-1 Layer III"
        );
        let kbps = [
            0u32, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 0,
        ][usize::from(packet[2] >> 4)];
        let rate = [44100, 48000, 32000, 0][usize::from(packet[2] >> 2 & 3)];
        let channels = if packet[3] >> 6 == 3 { 1 } else { 2 };
        ensure!(
            rate > 0 && kbps > 0 && *geometry.get_or_insert((channels, rate)) == (channels, rate),
            "Invalid or changing MP3 geometry"
        );
        let len = (144000 * kbps / rate + u32::from(packet[2] >> 1 & 1)) as usize;
        pos += len as u64;
        ensure!(pos <= size, "Truncated MP3 frame");
        input.read_exact(&mut packet[4..len])?;
        let info = &packet[if channels == 1 { 21 } else { 36 }..len];
        if matches!(&info[..4], b"Info" | b"Xing") {
            ensure!(
                count == 0 && gapless.is_none() && info.len() >= 12,
                "Invalid MP3 index"
            );
            let flags = u32::from_be_bytes(info[4..8].try_into()?);
            ensure!(flags & 1 != 0 && flags <= 15, "Missing MP3 frame count");
            let declared = u32::from_be_bytes(info[8..12].try_into()?);
            let offset = 12 + 4 * ((flags >> 1 & 1) + (flags >> 3 & 1)) + 100 * (flags >> 2 & 1);
            let ext = info.get(offset as usize..).context("Short MP3 index")?;
            let trim = if ext.len() >= 24 && matches!(&ext[..4], b"LAME" | b"Lavc" | b"Lavf") {
                let pair = be24(&ext[21..]);
                (pair >> 12) + (pair & 4095).max(529)
            } else {
                0
            };
            gapless = Some((u64::from(declared), u64::from(trim)));
        } else {
            count += 1;
        }
    }
    let (channels, rate) = geometry.context("No MP3 frames")?;
    let (declared, trim) = gapless.unwrap_or((count, 0));
    ensure!(
        declared == count && count * 1152 > trim,
        "Invalid MP3 duration"
    );
    Ok(Wave {
        format: Format::Mp3,
        channels,
        rate,
        frames: count * 1152 - trim,
    })
}
