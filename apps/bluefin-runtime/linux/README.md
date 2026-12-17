# Bluefin desktop for Linux

This is an unsigned preview for x86-64 Linux. It includes the GPUI client and
a private Ferrofin library. Use a regular desktop account. No root access is
needed to install the archive.

## Requirements

* Linux 6.1 or newer, glibc 2.44 or newer, libgcc and OpenSSL 3.
  Run `getconf GNU_LIBC_VERSION` to check glibc. On older systems, build
  Bluefin from source using the revisions in `SOURCE.txt`.
* X11 or XWayland, libxcb, xkbcommon, xkbcommon-x11, fontconfig and a
  Vulkan-capable graphics driver.
* Bubblewrap (`bwrap`) with permission to create a network namespace.
* For playback and transcoding, install libmpv (`libmpv.so.2`) and a
  matching pair of `ffmpeg` and `ffprobe` on PATH from your distribution.

## Install and run

From the folder containing both the download and its checksum, run

```sh
sha256sum -c Bluefin-linux-x86_64.tar.xz.sha256 &&
mkdir -p "$HOME/.local/opt" &&
tar -xJf Bluefin-linux-x86_64.tar.xz -C "$HOME/.local/opt" --keep-old-files &&
"$HOME/.local/opt/Bluefin/bluefin"
```

For a portable launch, extract the archive to an empty folder and open
`Bluefin/bluefin`. Keep the folder contents together. The default launch
isolates the app's network interfaces to loopback. The library listens on a
random local port. The app can still read your files and use desktop services.
A link opened in a separate browser uses that browser's network access.

To use **Bluefin Connect**, sign in to a remote library, or load online
catalogs, quit the app and opt in for one launch with

```sh
"$HOME/.local/opt/Bluefin/bluefin" --online
```

This permits normal Internet and LAN access, including automatic artwork
requests and connections to previously linked services. The library HTTP
listener stays on loopback. Append `--television` for TV controls.

To uninstall, remove the extracted Bluefin folder. Your library stays in
`${XDG_DATA_HOME:-$HOME/.local/share}/Bluefin/Ferrofin`. Keep this directory
private. It holds your local account key and database.

Bluefin is licensed under GPL-3.0-only. See `LICENSE`, `SOURCE.txt` and
`legal/` for source, credits, copyright and third-party notices.
