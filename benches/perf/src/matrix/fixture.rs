//! Synthetic in-memory sessions. One source per project; stable, disjoint IDs.
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use anyhow::{Result, anyhow, bail};
use rizz_core::{
    BuiltinKind, Clip, ClipId, Db, DeviceId, DeviceKind, DeviceSlot, Document, MediaId, MediaRef,
    ProjectId, ProjectMeta, Rgb, Samples, Ticks, Track, TrackId,
};
use rizz_engine::mix::{Patch, Role};
use rizz_engine::{MediaBuffer, MediaProvider};

use crate::fixture::RATE;

pub const SEED: usize = 188;
const BASE: u128 = 0xeb91c49e_0124_431a_a7cd_000000000000;

pub struct Source {
    pcm: Vec<f32>,
    pub reads: AtomicUsize,
}

impl MediaBuffer for Source {
    fn channel_count(&self) -> usize {
        1
    }
    fn frames(&self) -> usize {
        self.pcm.len()
    }
    fn channel(&self, _: usize) -> &[f32] {
        // One read per surviving, exact-overlap mono clip per segment.
        self.reads.fetch_add(1, Relaxed);
        &self.pcm
    }
}

pub struct Session {
    pub doc: Document,
    pub source: Arc<Source>,
}

impl MediaProvider for Session {
    fn decoded(&self, _: &MediaRef, _: u32) -> Option<Arc<dyn MediaBuffer>> {
        Some(self.source.clone())
    }
}

fn track(i: usize) -> Result<Track> {
    Ok(Track::new(
        TrackId::from_u128(BASE + 100 + i as u128),
        format!("lane {i}"),
        Rgb::new(21, 102, 153),
    )
    .with_pan(-1.)?)
}

fn clip(i: usize, start: i64, ticks: i64, offset: i64) -> Result<Arc<Clip>> {
    Ok(Arc::new(
        Clip::new(
            ClipId::from_u128(BASE + 10000 + i as u128),
            MediaId::from_u128(BASE + 1),
            Ticks(start),
            Ticks(ticks),
        )?
        .with_source_offset(Samples(offset))?,
    ))
}

fn timeline(case: &str) -> Result<Track> {
    // One tick = 25 frames. Nested includes one continuous bed over *all* 10k cuts.
    let mut cuts = vec![];
    if matches!(case, "sparse" | "nested") {
        if case == "nested" {
            cuts.push(clip(10000, 0, 200000, 0)?);
        }
        for i in 0..10000 {
            cuts.push(clip(i, i as i64 * 20, 8, i as i64 * 17)?);
        }
    } else {
        for i in 0..256 {
            cuts.push(clip(i, 0, 12000, i as i64 * 17)?);
        }
        if case == "near-dense" {
            // One disjoint outlier defeats the common-intersection bypass.
            cuts.push(clip(256, 12001, 8, 0)?);
        }
    }
    Ok(track(0)?.with_clips(cuts))
}

fn strips(mut doc: Document, width: usize, depth: usize) -> Result<Document> {
    for i in 0..width {
        let devices = (0..depth)
            .map(|j| {
                let kind = if j % 2 == 0 {
                    BuiltinKind::Filter
                } else {
                    BuiltinKind::Compressor
                };
                Arc::new(DeviceSlot::new(
                    DeviceId::from_u128(BASE + 1000 + (64 * i + j) as u128),
                    DeviceKind::Builtin(kind),
                ))
            })
            .collect();
        let t = track(i)?
            .with_pan(0.)?
            .with_volume_db(Db::new(-36.).unwrap())?
            .with_clip(clip(i, 0, 12000, (i * 113) as i64)?)
            .with_devices(devices);
        doc = doc.with_track(Arc::new(t));
    }
    Ok(doc)
}

fn routing(mut doc: Document) -> Result<Document> {
    // Four impulses through one group, one control-only edge, one wet send,
    // and a muted fifth sender. Dry at 24k, first wet repeat at 36k.
    let group = track(0)?;
    let echo = track(1)?;
    let key = track(2)?.with_clip(clip(2, 960, 40, 0)?);
    let add = |doc: Document, t: &Track, p: Patch| -> Result<Document> {
        Ok(doc.with_track(Arc::new(p.apply(t).map_err(|e| anyhow!(e))?)))
    };
    doc = add(
        doc,
        &group,
        Patch {
            role: Role::Group,
            ..Patch::default()
        },
    )?;
    doc = add(
        doc,
        &echo,
        Patch {
            role: Role::Echo,
            ..Patch::default()
        },
    )?;
    for i in 2..=6 {
        let t = if i == 2 {
            key.clone()
        } else {
            track(i)?.with_clip(clip(i, 960, 40, 0)?).with_mute(i == 6)
        };
        doc = add(
            doc,
            &t,
            Patch {
                output: Some(group.id()),
                send: matches!(i, 2 | 6).then_some(echo.id()),
                send_db: 0.,
                duck_from: (i == 3).then_some(key.id()),
                duck_db: 0.,
                ..Patch::default()
            },
        )?;
    }
    Ok(doc)
}

pub fn build(case: &str) -> Result<Session> {
    let frames = match case {
        "nested" | "offsets" => 5_000_000,
        _ => 320_000,
    };
    let mut hash = blake3::Hasher::new();
    let pcm = (0..frames)
        .map(|i| {
            let x = if case == "routing" {
                if i == 0 { 0.125_f32 } else { 0. }
            } else {
                (((i * 73 + SEED) % 1009) as f32 - 504.) / 1024.
            };
            hash.update(&x.to_le_bytes());
            x
        })
        .collect();
    let media = MediaRef::new(
        MediaId::from_u128(BASE + 1),
        "synthetic.wav",
        rizz_media::to_hex(&hash.finalize()),
        1,
        RATE,
        frames as u64,
    )?;
    let doc = Document::new(ProjectMeta::new(
        ProjectId::from_u128(BASE),
        "Matrix",
        "2026-01-01T00:00:00Z",
        "1",
    ))
    .with_media(Arc::new(media));
    let doc = match case {
        "sparse" | "nested" | "dense" | "near-dense" => doc.with_track(Arc::new(timeline(case)?)),
        "wide1" | "edits" | "retire-full" => strips(doc, 1, 4)?,
        "wide8" => strips(doc, 8, 4)?,
        "wide32" => strips(doc, 32, 4)?,
        "wide64" => strips(doc, 64, 4)?,
        "deep" => strips(doc, 1, 32)?,
        "routing" => routing(doc)?,
        "offsets" => doc
            .with_loop(Some((Ticks(0), Ticks(7))), true)?
            .with_track(Arc::new(track(0)?.with_clip(clip(0, 0, 7, 11)?)))
            .with_track(Arc::new(track(1)?.with_clip(clip(1, 0, 7, 4_999_825)?))),
        _ => bail!("unknown case {case}"),
    };
    Ok(Session {
        doc,
        source: Arc::new(Source {
            pcm,
            reads: AtomicUsize::new(0),
        }),
    })
}
