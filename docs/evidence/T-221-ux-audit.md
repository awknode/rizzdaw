# T-221 · Night Market Linux UX audit

Native debug build `b2c81b3`, Linux X11/Xvfb, Vulkan, separate empty settings
and plugin paths per run. `cargo build --locked -p rizzdaw --bin rizzdaw`
then `rizzdaw --null-audio "examples/night-market/Night Market.rizz.json"`.
Two runs, 1280×720 and 1024×720. Focus the root, leave the pointer over the
arrangement. Capture open, Space, Space then I, Tab, Tab then F1, Escape,
Ctrl+K, then dismiss the palette and close. Both exited normally. Fourteen
source images and contact sheet: `/tmp/opencode/nl1-8894eaf/audit-b2c81b3-evidence`.
Image names below omit width and extension. The first four seconds included
decoding. The two Space presses did not produce identical states across
widths; only the compact run clearly showed moving time and meter activity.
No audible test. Null output was correctly indicated throughout.

H = risks a wrong edit or blocks a task; M = detour; L = legibility cost.
These are observed usability risks. The rightmost column proposes a recovery
or a testable improvement, not a claim that an edit was lost. Rows 1–3
include controller or component probes separate from the two app runs.

|#|Severity|Evidence and friction|Recovery / next check|
|---|---|---|---|
|1|H|Tab changed dock visibility in the shell. A Filter tooltip advertised Tab for focus, which cannot reliably use that binding.|U7: distinguish navigation from dock switching. U0 now describes focus without promising Tab.|
|2|H|An active Filter drag could survive hiding Devices; the next discrete edit could become part of that undo.|U0: end the owner when hidden. Test graph and knob, release elsewhere, undo twice.|
|3|H|The bypassed Peak graph accepted input while the knob was inactive (prior bypass regression).|U0: hover-only bypass plus VM rejection; drag must emit zero actions.|
|4|H|1024 inspector: a partial Answer strip directly touches the pinned Master. Its readout is visible without both bottom switches.|U7: scroll to show the whole target or snap to whole strips before editing.|
|5|M|1024 inspector: After… and Arca… replace full send destinations while values remain editable.|B6: show full names on focus and confirm the target in routing.|
|6|M|Both open captures showed a partial index with 83 files. No next step on the message explains what is missing.|U2: connect the status to Refresh and show progress.|
|7|M|Open: unpopulated clips and loaded clips share the same frame colors. The decode message is in the opposite corner.|U6: show a loading indicator on affected lanes.|
|8|M|Open and play: transport stayed at the origin during early loading on the compact run. The transport didn't explain readiness.|U6: show when playback can start; retest after indexing.|
|9|M|1024 inspector: the ruler spans only about 12 bars after the inspector opens. Selection help takes the width even with no selection.|U7: close with I or collapse the empty inspector.|
|10|M|1024 inspector: the open dock exposes just three full arrangement lanes.|U7: Tab recovers vertical space; put that hint in the header.|
|11|M|1024 inspector: the Underpass hover card covers overview content and part of the mixer header.|U3: reposition hover help away from the active dock.|
|12|M|Dock: the same tooltip obscures adjacent clip names and events under the pointer.|U3: dismiss immediately on keyboard input.|
|13|M|Inspector: clip hover says how to open or drag but not how to extend selection. Shift-click is explained only inside the inspector.|U3: include the selection modifier on hover and focus.|
|14|M|1024 toolbar: the inspector icon disappears compared with 1280. I still opened it.|U7: expose the compact shortcut via overflow.|
|15|M|1024 toolbar: the CPU scope also disappears; high load is shown as one percentage.|U8: give the compact meter a per-device drill-down.|
|16|M|Files and bottom panel both have a Devices tab; one finds processors, the other edits the chain.|U2: name the browser tab “Find devices” for assistive technology.|
|17|M|Browser Search and top Search are nearby with different search scopes. The palette reveals its scope only after opening.|U2: differentiate library search and commands.|
|18|M|1280 palette: seven transport/loop choices precede the first Studio command. Finding a device relies on knowing a name.|U2: offer category entry points and recently used devices.|
|19|M|Palette offers Loop Selection with no clip selected; the inline Selection button is dim.|U6: keep availability and disabled reasons consistent.|
|20|M|F1 produced no visible contextual help card in either captured workspace.|U7: show the active help binding on focus; test the Ideas conflict separately.|
|21|M|1024 mixer: the highlighted Master is prominent while the inspector asks for a selection. Focus, master styling and selection can be confused.|U7: use a separate selection marker and explicit owner.|
|22|L|Mixer strip labels such as Glass c… and Midnigh… lose detail available in the arrangement.|B6: expose full identity on hover/focus or switch to Expanded.|
|23|L|Narrow strips use C and 24L without a visible unit or parameter label.|U3: give pan an accessible description and readout help.|
|24|L|Open: master latency is displayed in samples; the bottom bar shows buffer samples and ms together.|U3: show latency time next to the sample count.|
|25|L|Palette shows Esc in the input but lacks a visible distinction between a search result and a runnable action beyond the glyph.|U7: state Enter to run and Escape to dismiss.|

At `4adba94`, `cargo test --locked -p rizz-ui --lib -- vm::filter
views::devices app_shell::docks` passed 24 tests; `cargo test --locked -p
rizz-ui --test t21_views -- --test-threads=1` passed 11. The latter includes
hidden-panel undo, bypass, accessible mode descriptions and ArrowUp on an
explicitly focused Frequency knob. `cargo clippy --locked -p rizz-ui
--all-targets -- -D warnings` passed. Full keyboard traversal, assistive
technology, native scaling and real audio remain separate checks.
