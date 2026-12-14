# Plugin library · 0.8.0

## Find and insert an effect

For a first exercise without a scan, [insert a built-in filter](flow.md#insert-a-filter)
on the Lanterns track in Night Market.

1. Add trusted plugin folders in **Settings → Plugins**. In the library,
   **Scan & quarantine → Rescan plugins** refreshes the local index. Allow
   scanning to finish before inserting an external effect.
2. Choose **Destination**. This selects a track or Master in the project too.
   **Browse** combines built-ins and scanned CLAP and VST3 classes. Try
   `delay`, a vendor, or several words together. Every word must match the
   name, ID, vendor, format or tags, ignoring case. Combine format, vendor,
   category, favourites and **Stereo effects** filters. Sort by name, vendor,
   format or favourites first. **Clear** resets the filters and order.
3. **+ Fav** saves a class ID in your local profile. Click **Saved** to remove
   it. A favourite survives a name change and does not grant permission to run
   code. Hover over an entry to check its identity and installation path.
4. **Insert** appends to the destination. For external effects review the
   actual module, vendor and class ID. **Cancel** leaves the project alone.
   Choose **Trust and continue** only for trusted code and settings. Undo
   removes the insert. Adjust it in Plugin controls or the device chain.

Stereo effects need one stereo input and one stereo output. Unsupported or
ambiguous rows remain visible. For instruments use **Live plugins** in the
piano roll, where session authorisation and note routing are handled. Category
detail depends on the scanner: CLAP may report several feature tags; VST3
currently reports broad effect/instrument roles. See [VST3 hosting](vst3.md).

## Compare and reuse settings

- In **Chain & presets**, select **Capture A**, adjust the effect, wait for
  the change to settle and **Capture B**. Recall either on a matching effect.
  A and B are shared across destinations. Capturing overwrites that letter
  only on success. Recall preserves identity and bypass. A changed setting is
  one undo step. Plugin recall may briefly interrupt processing during reload.
- **Save preset** writes a new `.rizzpreset` file. Choose an unused filename.
  **Load preset** targets an existing matching device. A preset contains
  settings, not an installation. Opaque state may contain private data or
  references to local resources. Only share and load presets you trust.
- **Copy chain** captures 1–32 effects including order and bypass. Choose
  another destination and **Append copy**. New instances have independent
  IDs; Undo removes the whole group. Instruments and unavailable devices
  prevent copying the chain. Use the existing FX chains menu for portable
  built-in chain files.
- Copies and A/B stay in memory until **Clear A/B & copy**, project replacement
  or close. The library accepts at most 8 MiB of state per effect, 32 MiB
  per chain and 12 MiB per preset file. Finish pending edits first. Unfreeze
  tracks and use a writable project before transferring settings.

## Resolve problems

**Scan & quarantine** shows failed files and the scanner's reasons. Check
the installation, then use **Retry scan** on that file. This schedules a
normal background scan with that failure marked for retry. Unchanged failures
are otherwise skipped. Scanning uses child processes for crash containment;
it is not a security sandbox. The scanner needs the companion `rizzdaw-cli`.

For a missing project effect or rejected state, keep a project copy, install
the matching version, remove duplicate IDs and rescan. Check **Chain &
presets → Retry restore** if it is still unavailable. This retries the
original project bytes without editing them. A failed restore leaves a
pass-through placeholder. Rejected states cannot be captured as new defaults.

The library checks the scan identity (path, size and modification time) at
review and confirmation. This does not authenticate a binary. Live effects
and preset checks run inside RizzDAW. Existing project-open, undo/redo and
other insert paths keep their existing host behaviour; use trusted projects.
