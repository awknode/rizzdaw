# Opening a project with Forge instruments

Use ordinary **Open** for a project you received from someone else or when
you just want to hear the saved mix. Each Forge part plays its printed audio.
Keep the backing files with the project. Missing media can leave a part silent.

## Play a trusted local instrument live

1. Save the current project and finish any pending edits or dialogs.
2. In the project menu choose **Open trusted Forge project…**. Select a local
   `.rizz` or JSON project whose source and referenced files you trust.
3. Leave the current project unchanged while verification runs. Opening a
   modal or editing can cancel the request. If cancelled, let the previous
   check finish before trying again.

The check compares the saved instrument, score and backing audio. It cannot
establish who authored the files. A successful open plays each enabled,
verified instrument instead of mixing it with its print. Disabled parts use
the print. If verification fails, the current session stays open. Restore
the matching files or use ordinary **Open** to hear the available prints.

Trust applies to this open only. Recents, startup, recovery and ordinary
agent edits do not enable live Forge. Choose the trusted command again
after reopening if you want live playback.

## Editing and saving

You can mix the track, edit its supported built-in effects, and freeze or
thaw a verified part. Freeze keeps the source with its print. The backing
clip represents the whole part; editing it does not edit the embedded notes
or synth patch. This command provides no patch editor or Forge parameter
automation. Keep the matching print even when playing live: a changed or
missing backing can prevent verified playback or saving.
