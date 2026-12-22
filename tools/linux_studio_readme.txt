RizzDAW Studio 0.9.2 | Linux x86-64 | private preview 1
For the invited recipient only. Do not redistribute.

Extract the whole archive to a new writable directory under your home folder.
Keep studio, rizzdaw-cli and examples together. No root access is needed.
From the extracted directory:

    sha256sum --strict --check SHA256SUMS
    ./studio

Requires a GNU/Linux x86-64 desktop with glibc symbols through @GLIBC@,
ALSA (libasound.so.2), an X11/XWayland or Wayland session, keyboard layout
libraries, a working Vulkan or EGL graphics driver, and a desktop file portal.
See manifest.json for this build's direct linked libraries. The glibc symbol
floor alone does not certify a distribution. Check missing dependencies with
ldd ./studio and ldd ./rizzdaw-cli after verifying the trusted archive.
Use the distribution's packages; do not copy libc or graphics drivers here.

On the welcome screen, try Afterglow first, then Night Market. Use Save As
or work on a copy. Keep project media beside the project. Select an output
in Settings and press Space. ALSA is the built-in backend; PipeWire or a
sound server may provide an ALSA default. Check device availability and
permissions if silent. For a launch diagnostic only: RIZZ_AUDIO=0 ./studio
uses silent output. It does not establish hardware playback or recording.

Test offline export to a new file:
    ./rizzdaw-cli render 'examples/afterglow/Afterglow-Mix.rizz.json' "$HOME/Afterglow-preview.wav" --pcm24

To remove, close Studio and move your projects, media, recordings and
exports to safety before removing the extracted directory. Preferences and
recovery data under the user profile are separate; keep them for rollback.
