# Bluefin Remote desktop host preview

This optional Rust helper lets a device you select in Bluefin Connect operate
your keyboard and mouse while you share your full display. Use it only on
your own trusted desktop while present. The viewer can act with your current
desktop permissions, including opening applications, changing settings and
deleting files. Stop sharing before entering passwords or opening private
information. A library invitation cannot authorize a Remote session.

## Optional browser extension setup

In Bluefin's install menu, expand **Host this desktop with Bluefin Remote**
for the ready-to-use Rust packages. Follow the included README.txt. These
packages run with Chrome or Chromium and do not require Electron.

The steps below are for building the extension and helper from source.

Use the official Bluefin desktop download's Remote folder or the matching
source tree in apps/bluefin-gpui/desktop/host. Keep it in a private directory
you control. This preview requires a current Rust toolchain, Python 3.9+
and a desktop Chrome or Chromium installation that permits local extensions.
Use one active display. Linux requires X11 with XTest, XKB, RandR 1.5 and
a confirmation prompt. Bluefin can draw its own prompt without Zenity or
xmessage. On macOS the helper needs permission to post events in
Accessibility settings. Windows respects application privilege boundaries.
Wayland, multiple monitors and mobile hosts are unsupported.

1. Review the source. In this folder run `cargo build --locked --release --target-dir target`.
2. Run `python3 install.py chrome` or `python3 install.py chromium`. On Windows
   use `py -3` in place of `python3`. Run as your normal desktop user.
3. Open the browser's Extensions page. If your policies allow it, enable
   developer mode, choose **Load unpacked** and select this folder's
   **extension** directory. Check the ID is `jdchbbamjeagdfobblpbcnpfapoicmbg`.
   Keep the files in place. Reload Bluefin.

## Use Bluefin

Open https://bluefin.mov/ on both devices, including the sharing computer.
The portable localhost player uses a separate passkey and cannot start this
helper. Unlock with the same personal passkey on each device. Under **More →
Remote**, use Bluefin Connect to link the devices if needed. Choose **View**
on the other device. The visible, unlocked Bluefin window answers and
shows a notice. The viewer can navigate Bluefin and toggle playback.
Sharing a picture and granting desktop control are separate decisions.

Check **Allow keyboard and mouse**, select the entire display and approve the
local confirmation for this session. Choosing a window or tab cannot grant
control. The viewer chooses **Take control** and keeps the picture focused.
Escape or leaving the picture releases input. Use **Send Esc** to send that
key to the sharing computer. The host can stop sharing in Bluefin or with
the browser's sharing indicator. Stop sharing to revoke access completely.
Switching the host to another application leaves sharing active.

The extension accepts the top-level Bluefin home page only. The native helper
has no network listener, stored pairing, clipboard or file transfer. The
browser owns capture and encoding. Bluefin Connect and both passkey
proofs precede media delivery. The Rust client checks the route on each
input. The helper requires approval each time and releases held inputs on
normal shutdown, loss of the stream or a five-second timeout. Force-killing
the process or OS failures can prevent cleanup. A trusted browser, extension,
first-party code and local OS are required. No control is available on a
locked profile. Some shortcuts stay local to the browser or operating system.

To remove, stop sharing and remove the extension in the browser. Run
`python3 install.py chrome --remove` (or use `chromium`) before moving or
deleting this directory. Remove any separate OS permission you granted.
