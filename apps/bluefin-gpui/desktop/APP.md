# Bluefin desktop app preview

Use this download on the computer you want to share. Extract the whole
folder and open Bluefin, Bluefin.exe or Bluefin.app. The preview bundles its
browser engine and Rust input support. There is no extension to register, no
Moonlight gateway and no separate Remote pairing code. The older portable
player uses localhost and a separate passkey. Its download is different.

## Share a desktop

1. Use the same personal Bluefin passkey in this app and in Bluefin on
   the viewing device. Each app has its own profile. Open **More → Remote**
   or **Settings → Remote** and use **Link a device** once if needed.
2. Select the computer by name on the viewing device. The unlocked, visible desktop
   answers automatically. The viewer can now navigate Home, Movies, Series
   and Music and toggle playback in Bluefin. Check the device name.
   Disconnect if you do not recognize it. Sharing the desktop is optional.
3. To grant input for this session, check **Allow keyboard and mouse**.
   Choose a screen. Check for private information before sharing. Approve
   control locally, then choose **Take control** on the viewer.
4. Use Escape on the viewer to release held input. A viewer can take control
   again until sharing ends. Choose **Stop sharing** or **Disconnect** to
   end the session. The desktop app's **Remote** menu can also stop sharing
   and reload the app. Switching to another application keeps sharing.

The viewer can operate applications, change settings and delete files as
the current desktop user. **Keyboard focus can move outside the shared
display.** Stay present and stop sharing before entering passwords or
opening private information. The app cannot grant access to protected video
or override the permissions of the operating system.

## Return to an approved desktop

Select **Host this desktop** in Remote on the installed computer. Choose the
display and approve control locally while present. The hosting indicator
counts down the remaining time. Your linked devices can connect one at a time
for one hour by default. For longer sessions, select eight hours before
choosing the display. Every connection uses a fresh personal passkey proof.
No system audio goes to these viewers. The app retains local capture and the
input helper while waiting. Disconnecting a viewer releases held input and
stops transmitting. Choose **Stop hosting** to release the display and end
reconnection. Locking or quitting ends hosting too. The display selection
and approval are never saved for a later launch.

## Requirements and limits

* Use a supported desktop with an Internet connection to https://bluefin.mov/.
  Bluefin Connect carries the authenticated session setup. The linked peer
  and the same personal passkey are both required. A library share grants
  no desktop rights. The screen v4 test player carries encoded media and
  approved input through Connect. Browser iroh uses a relay. Both devices
  must use the same protocol. Opening the released player can still select
  the earlier WebRTC protocol, so check the actual player build.
* Your platform must make the same user-verified passkey and WebAuthn PRF
  available inside the app. Passkey providers available in your browser
  may be absent in its embedded engine. The preview does not import an
  existing browser profile or export your passkey. In particular, the
  [Electron platform passkey API](https://www.electronjs.org/docs/latest/api/app)
  on macOS lacks PRF. Do not create a replacement passkey to access a desktop
  signed in with another one.
* The app asks which whole screen to share. Windows can include system
  audio when requested. Windows privilege boundaries apply. macOS requires
  screen recording and Accessibility permissions. Check the selected
  display before approving. The host refuses ambiguous monitor mappings.
* X11 uses the XTest, XKB and RandR extensions of the display server.
  Wayland control requires one output, a screen-only capture and a separate
  local RemoteDesktop portal permission for that same output. The portal
  must report the monitor type, origin and size. Additional displays,
  missing metadata or changes can prevent or end control.
* The ZIPs cover x64 and ARM64 desktop systems. The previews lack trusted
  publisher signatures. Mac signing is ad hoc. If blocked, keep system
  protections enabled. Mobile and TV operating systems have different
  capture, input and passkey restrictions. These desktop builds do not
  enable them to host or provide unattended access.

## Technical checks

The app loads the hosted GPUI player using the existing WebAuthn origin.
The isolated preload adapts the deployed player's two Bluefin-specific
operations. It exposes no general IPC or native messaging API. The main
process checks the top-level frame, selected display and a single-use,
expiring picker ticket before starting its bundled helper over private
pipes. The remote viewer cannot supply the executable, screen coordinates
for display selection or a shell command. The web player checks the current
Connect route and passkey grant on every frame. Rust validates native input
and owns pressed keys and buttons until release or session retirement.
The native helper trusts the bundled app and the first-party player for
authentication. Protect the installation and keep the runtime updated.

See [build instructions](distribution/README.md). From apps/bluefin-gpui,
run the transport tests and native suites with the following commands.

```sh
node --test tests/desktop-app.test.mjs tests/desktop-host.test.mjs
cargo test --locked --manifest-path desktop/host/Cargo.toml
cargo test --locked --manifest-path desktop/wayland/Cargo.toml
```

Run the Wayland suite on Linux. Its tests/portal.py exercises a private
D-Bus service and simulated compositor. For the desktop JavaScript type
check, make TypeScript 6.0.3 and Electron 45.8.2 declarations available in
a build directory above the source tree, then run the following command.

```sh
tsc --noEmit --checkJs --allowJs --strict --skipLibCheck --module node16 --target es2023 --types node desktop/app/*.cjs
```

The opt-in tests/remote-static.mjs --live --app-control test must run on
two disposable X11 desktops in an environment with no access to user
displays or input devices. It launches the extracted Bluefin executable
as the host. The viewer uses Chromium with a mobile viewport and reduced
motion. Its test passkeys use virtual WebAuthn devices and synchronized
test PRF material. A successful test does not qualify a physical device
or a personal passkey provider.
