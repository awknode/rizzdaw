# Rune production browser plan

## Audit summary

The existing Rune browser (`experimental/rune/src/studio/browser.rs`) is a
project-media picker, not a production browser:

- it lists only `MediaRef`s already present in the open project;
- it cannot navigate the filesystem, add persistent sample locations, index
  external libraries, or remember favourites/recent locations;
- its row paging is not a virtualized large-list implementation;
- selecting unplaced project audio can synchronously decode/build peaks on the
  UI thread;
- it can place already-resident project media, but cannot import an arbitrary
  browser file without blocking the UI in `controller/ingest.rs`; and
- it has no independent audition stream, seekable playback position, audition
  volume, or bounded/cancellable background decode.

Useful production architecture to mirror conceptually:

- `apps/rizzdaw/src/app/library.rs` uses generation-bound latest-wins workers,
  cancellation atoms, incremental batches, hard scan bounds, and stale-result
  rejection.
- `apps/rizzdaw/src/capture/preview.rs` auditions independently of the project
  transport through the default output device, with allocation-free cursor
  playback after setup.
- `rizz-media` already owns symphonia decode, resampling, peak pyramids, media
  cache, and asynchronous import primitives. The browser must reuse those
  mechanisms rather than duplicating DSP or decode policy.

## Implementation shape

### Controller-owned modules

- `controller/browser_index.rs` — framework-free filesystem locations,
  persisted preferences, recursive scanning, filename metadata extraction,
  sorting/filtering/search primitives, latest-wins directory listing and scan
  workers, scan cancellation, generation checks, and bounded results.
- `controller/browser_preview.rs` — bounded/cancellable preview decode,
  peak-cache use, small bounded decoded-preview cache, independent CPAL
  audition with start/stop/seek/loop/volume, RT-safe playback cursor, and
  graceful error state.
- `controller/browser.rs` — keeps project-media placement and gains the
  document-facing asynchronous browser import state machine. Heavy capture,
  verification, decode, and resampling happen off the UI thread;
  cache publication, document mutation, validation, undo publication and
  engine rebuild happen only on the controller thread in one undo entry.

### Rune-owned module

- `studio/browser.rs` — layout and interaction only: location sidebar,
  breadcrumbs/navigation, virtualized result rows, search/sort/filter
  controls, preview waveform and transport, scan/import progress, drag payload
  rows, and non-blocking status reporting.

### Integration

- The arrangement root accepts a typed browser-file drag payload. Drop
  coordinates map through the existing arrangement viewport to a track row and
  tick. Dropping below the last track creates a track in the same undoable
  import gesture.
- The sampler page accepts the same payload as an explicit architecture
  fallback: it imports the sample onto the arrangement and selects the
  resulting clip as sampler source material. Drum pads in the current Rune
  document are procedural sound recipes (`kick`, `snare`, `hat`, `clap`,
  `perc`, or sampler `slice:N` prints), not arbitrary media slots; there is no
  document contract for assigning an external sample directly to a drum pad.
  That gap will remain documented rather than inventing a contract here.

## Functional stages

1. Preferences and navigation
   - persist sample directories, favourite folders/files, recent folders,
     sort/filter state, and the last folder atomically under the Rune local
     app-data directory;
   - enumerate Windows drive roots or Unix home/root locations;
   - list directories on a latest-wins worker, never in `view`;
   - breadcrumb/up navigation, add/remove sample folders, favourite toggle,
     and recents.

2. Incremental indexing and query
   - scan configured sample folders recursively on a cancellable worker;
   - emit batches incrementally, reject stale generations, and mark partial
     indexes when depth/file/entry bounds are hit;
   - identify WAV/AIFF/FLAC/MP3/OGG audio plus useful browser file kinds;
   - extract filename BPM/key/token metadata and filesystem size/mtime without
     decoding the library;
   - search normalized names/paths/tags; sort name/path/size/type/length/BPM;
     filter type/category/length/BPM/key where metadata exists.

3. Preview and audition
   - selection changes cancel the previous preview generation;
   - a bounded decoder reads at most a fixed frame/packet budget, off-thread;
   - complete bounded files use `.rizzpeaks` through `rizz_media::PeakCache`;
     truncated previews build in-memory peaks only and are clearly labelled;
   - keep only a small byte-bounded decoded-preview cache, never the library;
   - audition uses an independent default-output CPAL stream, never the
     project engine/transport. Playback cursor code performs no allocation,
     locks, I/O, or panics. Volume and seek use atomics. In silent/null mode
     the waveform remains inspectable but audible playback is not started.

4. Drag/import
   - rows carry a typed `BrowserFileDrag` payload and a compact preview label;
   - arrangement/sampler targets map drops and start a single pending import;
   - worker preflights and captures verified bytes for WAV/FLAC/MP3 using the
     existing ingest rules, decodes/resamples/publishes cache entries off the
     UI thread, then returns immutable output;
   - completion revalidates the current document, applies optional
     `AddTrack` + `AddMedia` + `AddClip` as one undo entry, rebuilds audio,
     enforces the resident budget, selects the clip, and reports errors in
     place. Unsupported/corrupt files never panic or leave partial document
     edits.

5. Validation
   - framework-free unit tests for scan bounds/cancellation, normalized query,
   sort/filter behaviour, filename metadata, preferences round-trip, stale
   generations, bounded decode, audition cursor sanitization/volume/seek, and
   import completion validation;
   - generated WAV/FLAC/MP3/OGG/corrupt fixture smoke coverage where encoder
   availability permits, plus real-library manual smoke on Windows;
   - cargo fmt, clippy, tests, native screenshot captures, and a handoff with
   exact commands and unverified items.

## Bounds

- Scan depth: 12; indexed files: 10,000; visited entries: 50,000.
- Directory listing: 10,000 entries.
- Preview decode: at most 1,411,200 source frames per channel and 2,048
  packets per preview (about 32 seconds at 44.1 kHz; less at higher rates).
  This bounds planar stereo preview memory to roughly 11 MiB before rate
  conversion.
- Decoded preview memory cache: 32 MiB total.
- Import: one browser import at a time; existing ingest cap of 64 MiB per
  source file and the project resident-media budget remain in force.

## Known architectural gaps

- Drum pads have no arbitrary-file media contract; direct sample-to-pad drag
  is intentionally out of scope until the document/engine contract exists.
- Browser waveform peaks for truncated long files are session/memory cached
  only. Writing them into `.rizzpeaks` would incorrectly represent the full
  source. Complete files use the persistent peak cache.
- Browser import initially follows the existing verified ingest format set
  (PCM/float WAV, native FLAC, MPEG-1 Layer III MP3). OGG/AIFF files can be
  browsed/auditioned when symphonia decodes them, but arrangement import will
  report the ingest unsupported-format error rather than weakening verified
  import semantics.
