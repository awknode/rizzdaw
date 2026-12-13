# Draft: WASAPI — don't consume the first-packet exception on empty capture

## Problem

`IAudioCaptureClient::GetBuffer` can report `AUDCLNT_S_BUFFER_EMPTY`.
This is [success with zero frames][buffer], not an error, and the data pointer
is not written. The Windows binding maps success to `Ok(())`. The existing
`Err` arm can't detect that result. `GetNextPacketSize` normally filters empty
reads, but if the later call returns empty, we should neither use its outputs
nor consume the first-packet exception.

## Proposed change

Propagate failed calls and stop draining on zero frames before reading flags,
converting samples or invoking a callback. Preserve master's existing first
packet rule across starts. Add a regression test for a flagged first packet,
an immediate second gap, a clean first packet after restart and combined flags.

Unlike a device-position check, this works for nonzero initial positions in
loopback. A broader time window would hide genuine early losses: [discontinuity][flags]
may indicate a state change **or** a glitch. No new heuristic or API is proposed.

## Validation

**Unverified on Windows.** Linux: patch application and Rust formatting only.
Run `cargo test --lib suppress_only_the_first_packet_after_each_start` on
Windows. The unit test covers flag policy, not the Windows binding. With an
API double, return positive packet size then empty success, then two flagged
packets. Expect no callback or ReleaseBuffer for empty, then `xrun=false`,
`xrun=true` and one release per packet. Check failed HRESULT propagation and
repeat with microphone and loopback across pause/restart; collect raw packet
positions and flags to distinguish real gaps from startup behavior.

[buffer]: https://learn.microsoft.com/en-us/windows/win32/api/audioclient/nf-audioclient-iaudiocaptureclient-getbuffer
[flags]: https://learn.microsoft.com/en-us/windows/win32/api/audioclient/ne-audioclient-_audclnt_bufferflags
