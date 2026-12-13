# Draft: WASAPI — acquire and release stream services on the run thread

## Problem

On master `Device::build_{input,output,loopback}_stream_raw` builds an inner
stream before spawning its worker. The worker drops interfaces acquired on
the caller, even if the stream was never started. Microsoft requires Release
on the GetService thread for [capture][capture], [render][render] and
[clock][clock], and [on the thread releasing the audio client][service].
Joining the worker does not change the releasing thread.

## Proposed change

Build the inner stream and default monitor inside one shared worker startup
path. Only publish period and control atomics after setup; join on failure.
Keep the existing readiness latch. Borrow flow services on each wake and drop
services before the client. Use owned command and audio events so failed
construction and concurrent shutdown don't leak or prematurely close them.

Reopen pinned endpoints by ID. For virtual defaults keep activation initiation
on the caller because capture [may require UI consent][activation]. Return an
[agile reference][agile] from completion and resolve it in the target apartment.
Don't reuse a client from capability probing. No public API change intended.

## Review questions and validation

- Is the Windows 8.1+ agile-reference API acceptable for supported targets?
  Confirm marshaling support for the returned client, including capability
  queries. Exercise first-use privacy prompts, denial, timeout and late completion.
- Existing notification lookups, COM apartment/message pumping, unregister
  failure and shutdown deadlines require independent review. This only targets
  stream service ownership. The startup channel adds a synchronous wait.
- **Unverified on Windows.** Linux: patch application and Rust formatting only.
  Run `cargo test --lib` and `cargo test --lib --features realtime` on Windows,
  including `initialization_runs_on_worker_and_propagates_failure`.
  Trace OS thread IDs and pointer identities at every GetService and Release,
  including clock and partial opens. Test default and pinned input/output,
  loopback, drop before start, callback drop, pause/stop/restart, default
  change, unplug and repeated failed opens. Check handle counts and join time.

[capture]: https://learn.microsoft.com/en-us/windows/win32/api/audioclient/nn-audioclient-iaudiocaptureclient
[render]: https://learn.microsoft.com/en-us/windows/win32/api/audioclient/nn-audioclient-iaudiorenderclient
[clock]: https://learn.microsoft.com/en-us/windows/win32/api/audioclient/nn-audioclient-iaudioclock
[service]: https://learn.microsoft.com/en-us/windows/win32/api/audioclient/nf-audioclient-iaudioclient-getservice
[activation]: https://learn.microsoft.com/en-us/windows/win32/api/mmdeviceapi/nf-mmdeviceapi-activateaudiointerfaceasync
[agile]: https://learn.microsoft.com/en-us/windows/win32/api/combaseapi/nf-combaseapi-rogetagilereference
