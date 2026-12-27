# Bluefin desktop player

Extract the entire ZIP. Keep Bluefin.player and the launchers together.
Open Bluefin.exe on Windows x64, Bluefin-macOS on an Apple silicon or Intel
Mac, or Bluefin-linux on Linux x64. On Linux you may need to allow executing
the file in its properties. Keep the terminal open while watching. Close it
or press Ctrl+C to stop. If a browser does not open, go to the local address
shown in the terminal. Only run a copy from bluefin.mov.

This is a portable preview. It has no publisher certificate or notarization.
If your computer blocks it, use the web app at https://bluefin.mov instead.
Install the web app in your normal browser to keep your existing web profile.

The launcher serves the bundled web player only on IPv4 loopback at
http://localhost:48327/. It cannot serve arbitrary files, manage a media
server or make a library available to other devices. Settings belong to a
separate local browser profile. Create a passkey for this local player.
This passkey is separate from bluefin.mov. Browsers and passkey managers
must support WebAuthn on localhost. Catalog features
that require the hosted Bluefin service are available on bluefin.mov.
Internet media and connected libraries require a network connection.

## Reproduce the package

See SOURCE.txt for this release's source. From apps/bluefin-gpui compile
desktop/launcher.rs using rustc --edition 2024 -O -C strip=symbols
-C panic=abort with --remap-path-prefix "$(rustc --print sysroot)=/rust" and
--target x86_64-unknown-linux-musl for Bluefin-linux
or --target x86_64-pc-windows-gnu with MinGW for Bluefin.exe. Build for
aarch64-apple-darwin and x86_64-apple-darwin, combine with lipo -create
and ad hoc sign the universal Bluefin-macOS binary. Set BLUEFIN_DESKTOP_DIR
to the directory containing those three binaries when running the static
web build. The packager uses only these named files.

## Optional Bluefin Remote host

The Remote folder contains the native host source, setup instructions and
a local browser extension. See Remote/README.md. The host preview requires
a local build and explicit approval for each session at https://bluefin.mov/.
The portable player does not install it or register permissions.
