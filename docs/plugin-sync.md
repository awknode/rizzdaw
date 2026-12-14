# Native plugin timing (T-171)

Track and master effects and live instruments receive the project clock at
sample zero of each process call. A plan with plugins splits the graph at
the loop end and the end of a stop fade. The last sample before a wrap
belongs to the old segment; the next call starts at the loop start. A seek
or tempo edit takes effect with the engine command or installed plan, even
when the processor is carried over. The stopped cursor stays fixed while
keyboard monitoring and tails run. Very short loops cost more process calls.

Timing uses the engine sample rate and constant project BPM. Beats are
fractional quarter notes computed directly from samples, with 4/4 bars
(SPEC D-9). The reported position is the transport head, not a separate
latency-adjusted cursor for each signal path. `OfflineRenderer` shares this
path. Standalone instrument prints start at zero, playing at the supplied
rate and tempo without a loop, and advance through latency and release.
VST3 keeps the processing mode negotiated at setup, including for fast
renders; the host does not switch plugin quality modes mid-activation.

- [VST3 ProcessContext](https://github.com/steinbergmedia/vst3_pluginterfaces/blob/master/vst/ivstprocesscontext.h):
  sample rate and project sample position, musical position, last bar start,
  tempo, signature, playing and active cycle bounds. Note event PPQ includes
  the event offset. Clock, SMPTE, chord, continuous and system time are not
  declared valid.
- [CLAP process](https://github.com/free-audio/clap/blob/main/include/clap/process.h)
  and [transport event](https://github.com/free-audio/clap/blob/main/include/clap/events.h):
  fixed-point seconds and beats, bar number (zero-based), bar start, tempo,
  signature, playing and loop bounds. Sample rate comes from activation.
  The steady sample counter advances independently of seeks and loops.
  Out-of-range fixed-point timelines lose their availability flag.

Both hosts leave recording and pre-roll unasserted. Legacy calls through
the frozen `PluginProcessor` API and untimed `ManagedProcessor::play` have
no project clock and pass null context/transport. Custom providers without
a native host retain that interface. Native engine checkouts preserve the
managed processor and supply timing explicitly, with no shared global
clock or callback-side allocation. See [Linux evidence](evidence/T-171-linux.md).
