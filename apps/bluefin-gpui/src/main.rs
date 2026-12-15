#[cfg(not(target_family = "wasm"))]
fn main() {
    bluefin_gpui::run();
}
#[cfg(target_family = "wasm")]
fn main() {}
