# J8 — Detached Mixer Multi-Monitor Evidence (pin a505d58a, Windows 11 26300, release build)

## Display topology
- DISPLAY1 (primary): 2048x1280 at 0,0 — 100% scaling
- DISPLAY5: 3840x2160 at -3840,-287 (negative origin) — 100% scaling
- NOTE: both displays at 100%; 125%/150% mixed-DPI matrix NOT covered (documented partial coverage)

## Results (human-assisted, user = owner)
| check | result | evidence |
|---|---|---|
| Ctrl+Shift+M pop-out + dock placeholder | PASS | user, no defects |
| drag to negative-origin 4K display | PASS | transient mixed-screen visual disturbance, graceful recovery (user report; noteworthy, not failure) |
| maximize/restore/resize on 4K | PASS | user, no defects |
| Space/Ctrl+Z with mixer focus | PASS | user, no defects |
| re-dock | PASS | user, no defects |
| quit with mixer detached — single prompt semantics | PASS (no prompt — correct: view interactions don't dirty document) | verified: clean exit, no dialog |
| relaunch geometry, pref OFF | PASS | re-pop appears at parked 4K position (user); memory file confirms |
| relaunch geometry, pref ON | PASS | mixer opens detached automatically at -2331,180 on DISPLAY5 (window enum + user) |
| negative-coordinate persistence | PASS | detached-windows.json: monitor \.\DISPLAY5, bounds [-3840,-287,3840,2160] |
| monitor power-off recovery | PASS | mixer relocated to 188,0 on DISPLAY1 within seconds; prefs updated to new monitor; no limbo |
| text crispness on 4K | PASS (no blur complaints) | user |
| UI CPU docked-vs-detached vs 35% ceiling | PENDING | automated, post-soak |
| monitor power-ON return behavior | PASS (stays on primary � matches Windows shell semantics; DISPLAY5 geometry overwritten by rescue, accepted behavior) | user report |

## Device-loss side-effect evidence (unplanned, valuable)
- Soak rendering through default endpoint (NVIDIA HD Audio on the 4K monitor) was interrupted at minute 22 by monitor power-off
- rizzdaw --soak exited cleanly: `Error: "Soak interrupted: stream, format or engine changed"`, exit code 1, no panic/hang � correct measurement-invalidating behavior on endpoint loss
- Soak restarted 22:39 for full uninterrupted 60 minutes; user committed to keeping monitor powered

## Mechanism notes
- Persistence: %LOCALAPPDATA%\rizzdaw\detached-windows.json (atomic temp+rename write)
- open_mixer_detached_on_launch gates auto-detach on startup; geometry memory independent of pref
- Recovery rewrites remembered monitor/origin to the rescue display (same as Windows shell behavior)
