# T-214 · Linux soak instrumentation

**Partial: report generation verified, numeric gate failed.** Linux x86_64,
debug binary from `20c6107` under concurrent development load; isolated
settings. The [unmodified report](soak/linux-null-20c6107.json) covers
33.013 seconds of wall time and 27.963 seconds of audio (5,243 callbacks
of 256 frames, 48 kHz). The backend added 526 xrun counts, the engine
237, with 237 bridge deadline misses. Counts may overlap. Do not interpret
the short-window 75.83 MiB/h estimate as a long-term memory trend.

* `cargo fmt --check` exited 0. `cargo test --locked -p rizzdaw --lib
  audio::soak::` passed both tests (343 filtered). `cargo clippy --locked
  -p rizzdaw --all-targets -- -D warnings` and `cargo build --locked -p
  rizzdaw --bin rizzdaw` exited 0. Sources matched `20c6107` on either
  side of the build.
* `rizzdaw --soak examples/afterglow/Afterglow-Mix.rizz.json --null-audio
  --minutes 0.55 --report-to docs/evidence/soak/linux-null-20c6107.json`
  exited 0, created the directory and wrote the report.
* `python3 -B tools/test_check_soak.py` passed 7 tests.
  `python3 -B tools/check-soak.py docs/evidence/soak/linux-null-20c6107.json`
  exited 1 as required: physical device required, less than 600 s of measured
  playback, backend/engine xruns, bridge misses and nonzero aggregate counter.

Run the physical WASAPI gate on Windows with the required workload, duration
and a fresh report path. The debug run only establishes data collection and
failure reporting. Windows metrics and the full milestone gate remain open.
No contract or dependency changes requested. I did not access forbidden
sources (§0.2).
