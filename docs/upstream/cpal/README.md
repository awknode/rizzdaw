# CPAL WASAPI — private draft submissions

Target: [RustAudio/cpal master at 7e5f262](https://github.com/RustAudio/cpal/tree/7e5f262ac0fd531dd0dadc6fcd53a92d155e0ed7)
(0.19.0 manifest). Each `git diff` patch applies independently to that commit.
These are review material, **uncompiled and unverified on Windows**. Nothing
was submitted. Check current maintainer guidance, rebase and run native tests
before considering either for submission. Do not apply to the 0.18.2 vendor.

1. [Worker-owned services](01-worker.md) · [patch](01-worker.patch)
2. [Capture startup and empty packets](02-capture.md) · [patch](02-capture.patch)

In a disposable clean checkout of the commit above, replace `PATH` with this
directory. Check each before applying either:

```sh
git apply --check --whitespace=error PATH/01-worker.patch
git apply --check --whitespace=error PATH/02-capture.patch
git apply --whitespace=error PATH/01-worker.patch PATH/02-capture.patch
git diff --check
rustfmt --edition 2024 --check src/host/wasapi/device.rs src/host/wasapi/stream.rs
```

The two changes deliberately omit downstream trace output, lint exemptions,
feature selection and a device-specific 100 ms capture workaround. For the
actual downstream delta see the [review](../../evidence/T-158-cpal-review.md)
and [reproduction](../../evidence/T-158-linux.md).
