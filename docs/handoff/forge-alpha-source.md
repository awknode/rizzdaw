# Forge VST3: private 0.1.0 alpha source ledger

Both platform archives use **58928671b545c8c96e45cdf6520fa29d80f4881e**
(tree `a374d41deba2bcd25266a59138254666bf4d4023`). This immutable source,
not a moving branch, is the rebuild target. The host-visible version is
0.1.0. The alpha suffix only identifies the distribution. Do not substitute
a later build, combined archive or Desktop's built-in instrument. The
standalone and Studio products have different source histories.

The recipient can check either original file without running it:

```sh
python3 -B tools/forge_alpha_receipt.py Forge-vst3-0.1.0-alpha-windows-x64.zip
python3 -B tools/forge_alpha_receipt.py Forge-vst3-0.1.0-alpha-linux-x86_64.tar.gz
```

The receipt pins the outer bytes before reading archive members, then checks
platform isolation, inner module, notices, module metadata and report origin.
The supplied parity report is not a platform-specific listening test.
[Build and host evidence](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7931779053),
[separate archive receipts](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7931871056),
[independent Linux reproduction](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7931950014).

## Candidate for future convergence

`22be0bb7e35e979c021c9c2a0f30863b452a36f8` (tree
`0b56091ec161692739fbd45119a3b400fffebe10`) is the isolated reconciliation
of the alpha and `3dcc0c70aff133f6c48bfb591c3ea5a9e7e7cd02`. Relative to
the latter, only the X11 implementation/test, alpha packaging and its guide
change. The package conflict retains the Plugin README and notes and adds
Mac instructions only for Mac output. Synthetic Windows, Linux and combined
inputs produced 40/40 identical files against the alpha packager. Actual
archives remain pinned to the alpha above. Keep the active Mac checkout at
its native-test baseline and use the handoff at `e2ce5f7d`, not the old
bootstrap notes inherited here.

Before selecting a new common release source, review native fixes as a diff
against the Mac baseline (including optional `fff58f37`), port only reviewed
changes, and freeze a new commit/tree. Repeat release parity, host harnesses,
allocator checks and platform packaging against each exact module. Compare the
129 portable captures exactly. Investigate mismatches numerically, spectrally
and by listening; no tolerance promotion. Keep class, parameter, factory,
state and automation identities. Re-qualify any changed bytes independently.

Public qualification remains open: manual instrument use and listening,
Windows host discovery through removal, wider host coverage, version and
license review, and a full-length original performance fixture. Never expose
private transfer URLs in receipts or on the download site.
