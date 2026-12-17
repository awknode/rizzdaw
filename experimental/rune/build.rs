fn main() {
    // The rune framework evaluates views recursively inside native
    // window-creation callbacks. In debug builds the depth marginally exceeds
    // the Windows default 1 MB main-thread stack: floating any panel
    // reproduced a deterministic stack overflow (thread 'main' has overflowed
    // its stack, exit 0xC000041D). Measured headroom: two simultaneous floats
    // fit in 2 MB unoptimized, so 8 MB is a generous margin for deeper
    // documents rather than a borderline one. Linux/macOS keep their larger
    // defaults; this only rewrites the Windows PE header value.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rustc-link-arg=/STACK:8388608");
    }
}
