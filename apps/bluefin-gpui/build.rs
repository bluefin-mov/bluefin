fn main() {
    // The cartridge cores construct frame buffers on the stack before
    // moving them to the heap. Reserve space only on the Wasm client.
    if std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("wasm32") {
        println!("cargo:rustc-link-arg-cdylib=-zstack-size=8388608");
    }
}
