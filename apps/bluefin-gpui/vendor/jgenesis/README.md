# jgenesis cartridge cores in Bluefin

Bluefin vendors a Rust subset of [jsgroth/jgenesis at 0c8b052428efc1567d902694ca8e70481edf4bf8](https://github.com/jsgroth/jgenesis/tree/0c8b052428efc1567d902694ca8e70481edf4bf8), version 0.15.1, under [GPL version 3](LICENSE). Credit belongs to the upstream contributors. The corresponding source is part of the Bluefin source distribution.

Bluefin contributors made the following changes on 2026-12-27.

- Copied the source directories for backend/smsgg-core, backend/pce-core, backend/ti-sn76489, backend/ym-opll, config/smsgg-config, config/pce-config, cpu/huc6280-emu, cpu/z80-emu, common/dsp, common/jgenesis-common, common/jgenesis-proc-macros and common/cdrom into sibling crates. Expanded inherited Cargo workspace declarations, removed development-only dependencies and workspace lints, and included the upstream license in each crate.
- Removed the CHD module, dependency and reader paths from cdrom. The PC Engine core uses the remaining CD types at compile time. Bluefin passes no disc or firmware and exposes only HuCards.
- Supplied a separate [Bluefin frontend](../../src/games/cartridge.rs) for input, timing, audio, frame delivery and local battery saves. It creates the selected machine on demand. The upstream desktop UI, web UI, other machines, boot ROMs, artwork and game data are excluded.

The packaged client notice manifest records upstream locations and file digests. Regenerate it with `python3 scripts/game-runtime-notices.py --write` from the repository root after reviewing source updates.
