This is the MIT-licensed vibe-emu-core 0.1.0 library from
https://github.com/vulcandth/vibeEmu/tree/bfc97d9c36a8dff017ac1f71a12100d0c59c312f/crates/vibe-emu-core
(crates.io archive SHA-256 eacf46e09fbbd47fb45229995fb44c9ade8a260ae45d5b3699e64a1a7142c505).
Only the library, two documentation examples and license files are included.
Bluefin uses a minimal, separately named manifest without the state store.
In cartridge.rs the constructor uses the Unix epoch as the initial reference
for emulated time. Browser Wasm lacks std::time::SystemTime::now().
The browser client runs the clock from emulated cycles and has no wall-clock
save restoration. Native clients use the unmodified upstream crate.
