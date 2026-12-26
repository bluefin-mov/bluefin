# Games in Bluefin

On the web, [open Games directly](https://bluefin.mov/#games) and unlock as usual. Open **Games** in the sidebar. On a default Apple TV or wide desktop layout it follows Sports. When upgrading a saved layout, Games joins the first seven sections unless you have already moved it. On a compact screen, open **More → Games**. Use the existing reordering controls to move Games to any preferred position. The media Search screen does not list game titles or personal imports. All four included games work offline after the app has loaded. None requires a Bluetooth controller.

| Game | How to play | Progress |
| --- | --- | --- |
| Lightwell | Rotate the pipe tiles until every tile connects to the gold lamp. | The current board and turn count resume on this device. |
| Tide Pairs | Pass the controls between two players. Match two cards to earn a point and keep the turn. Select again after a miss to pass. | One match |
| Soundings | Choose an answer, wait for the other players and reveal. Play eight rounds. | One point per correct answer, by seat |
| Reef Run | Press Start and steer through the nearest gap. The gates get faster. | Local best score |

The games use the shared GPUI renderer. The rules run separately from layout and hit testing. Lightwell builds a connected tree and rotates it to make a solvable board. No commercial games, third-party game assets, soundtracks, ROMs, firmware or store credentials ship in this feature. Desktop builds link one upstream emulator core as described below.

## Controls

- On Apple TV, use the remote directions and Select, or a paired controller through the tvOS focus system. Back opens the game menu. Back again returns to the shelf. UIKit owns navigation so a gamepad press is delivered once.
- On a phone or tablet, tap tiles and buttons. On a keyboard, use the arrows and Enter or Space. Escape opens the menu. The browser can also read standard mapped gamepads after user interaction. Android WebView directs physical buttons through Android key events.
- Desktop builds look for a local SDL2 runtime for controller input. Keyboard and mouse work independently. Connect and pair Bluetooth hardware in system settings.
- On iOS, the app observes screen capture, which can include mirroring or recording. On other screens, turn on mirroring tips under Games when using AirPlay or casting. The shared-screen setting slows Reef Run and leaves control on the source device. It does not initiate a cast, estimate network delay, or turn a video receiver into a controller.

## Game night and remote play

For a hosted session use a native desktop, Apple TV, or the static website. The packaged phone WebViews have the local games and can use the public guest page in the system browser. They do not host rooms. The guest page must be served by the matching static release. The desktop and TV QR destination is the official Bluefin web origin. A web host uses its own secure origin. Installing a development build does not publish that page.

1. In Soundings, open **Menu → Invite phones**. Up to four guests can scan the code and choose **Join game**. They look at the shared screen and answer A–D. The host can change their own answer with the directions, reveal the result and move to the next round.
2. In a local CHIP-8 game, **Menu → Invite phones** lets one guest see the game and press hex keys. The program keeps running on the original device.
3. **Play from a phone** reverses the arrangement. The guest chooses a local CHIP-8 file after joining. The browser runs the interpreter and sends a monochrome 64 × 32 framebuffer to the TV or computer. The host sends keypad states back. Keep the phone page open.
4. Close the room or exit the game to disconnect everyone. Restart issues no new invitation automatically. Keep the QR private. Anyone with the link can occupy a free seat while the room is open. Scores belong to seats, including if another person joins a vacated seat.

Connect uses temporary endpoints, the configured relays, a separate game service and a private invitation in the URL fragment. The guest page removes the fragment on arrival. No Bluefin sign-in or library pairing is needed. The service exchanges game state and bounded inputs. Guests and hosts signal changes immediately, with one pending notification per connection and a one-second idle heartbeat. A four-millisecond minimum interval bounds successive sends. The phone advances its virtual machine on the display clock and retains only the latest screen. Reliable transport can still incur head-of-line delay on a congested link. It has no library, filesystem, install, shell, store, or device-control operations. Network infrastructure can see connection metadata. No executable or game file travels over this protocol. Remote play here uses one consenting device per program. It does not schedule arbitrary workloads or pool GPUs.

## Add personal games

Use **Add games** on desktop and web. On desktop **Add a folder** scans up to 4,096 immediate entries in a selected directory, skips symlinks and imports up to 64 games per session. Select the steamapps directory to import installed Steam manifests in bulk. Select only files you have permission to use. Individual files stay in this session. To reload one folder automatically on this desktop, choose **Remember this folder** after adding it. Bluefin stores the folder location on this device only and scans it when you first open Games. **Forget remembered folder** stops future scans and keeps this session playable. The puzzle and high-score preference contains numerical game state, never filenames. The static version stores that preference inside the unlocked profile.

- Classic CHIP-8 programs use the .ch8 extension, with 2 to 3,584 bytes. The interpreter runs locally, with a hex keypad, 60 Hz timers, a bounded instruction budget, clipped sprites and a visual sound indicator. Unsupported instructions or invalid memory access stop the game. No SCHIP or XO-CHIP extensions or BIOS are included.
- On desktop, supported iNES files (.nes) can play directly in Bluefin. The core accepts a bounded subset of standard headers for mappers 0, 1, 2, 3, 4 and 7. Other .nes files can still be opened by the system emulator. Individual titles may need special accessories, timing or hardware.
- On desktop, choose Steam appmanifest files (.acf) or Steam game shortcuts (.url). Bluefin parses only a numeric application ID for launch. Confirm **Open** to hand off to the Steam client. Steam handles accounts, installation, entitlement and game-specific controls.
- For a desktop emulator, associate the file type with your emulator in the operating system. Select .gb, .gbc, .gba, .nes, .sfc, .smc, .n64, .z64, .gen, .sms, .gg, .nds or .pce files. Confirm **Open** to use that association. Bluefin cannot verify an external application's controller requirements, save format or compatibility.

## Desktop NES player

Use the arrow keys to move, X for A, Z for B, Enter for Start, Space for Select and Escape for the menu. A mapped controller uses the D-pad or left stick, south and east face buttons, Start and Select. The north button opens the menu. Use **Menu → Open in emulator** and confirm the handoff to use the system association instead. Exiting suspends the last console in memory until another console replaces it or the app exits. Use your external emulator for persistent saves. The built-in console does not read or overwrite save files.

Bluefin uses [TetaNES core 1.0.0](https://docs.rs/tetanes-core/1.0.0/tetanes_core/) from [upstream revision 515b40f](https://github.com/lukexor/tetanes/tree/515b40f50af02a0399aac0efc02f86c80e7bf015/tetanes-core) under its [MIT license](src/games/TETANES-LICENSE-MIT). The pause screen includes the license notice. Only the runtime library is linked. The application supplies local bytes through an in-memory reader, with the core’s SRAM directory disabled. A bounded clock advances up to two frames per draw. SDL2 queues mono 48 kHz audio when available. The player continues silently if the optional audio device cannot open.

## Play from a PC

On desktop choose **Play from a PC**. Confirm to open the installed [Moonlight](https://moonlight-stream.org/) client and choose a paired computer or set up a new pairing. Install [Sunshine](https://docs.lizardbyte.dev/projects/sunshine/latest/) separately on an authorized host. Moonlight handles pairing, streaming, codec negotiation and controller delivery. Bluefin does not start a streaming server, publish a machine or open a firewall port.

To add a direct shortcut, save a small UTF-8 JSON file with the .bluefin-game extension. Choose **Add games** and select the file. Check the displayed host and application before choosing **Open**.

```json
{"version":1,"runtime":"moonlight","title":"My gaming PC","host":"gaming-pc.local","app":"Desktop"}
```

The host must be an IP address or DNS name. The app must match the host's published application. A profile cannot specify a program path, shell command, credentials or options. Bluefin uses the [Moonlight Qt command line](https://github.com/moonlight-stream/moonlight-qt/blob/f36f2c671d82c29e26283870eeb883ae8cdd4371/app/cli/commandlineparser.cpp) at standard installation paths on Linux, macOS or Windows, including the default user and system Flatpak locations on Linux. An installed client does not prove that a particular host is online or paired. Moonlight is a separate application and is not redistributed here.

The app offers no acquisition service, license checks for user imports, DRM workarounds, Steam account sync or embedded PC game streaming. Distribution and store review for a particular release remain separate from testing the code. Any future bundled title needs a documented grant covering its code, media, trademarks, target stores and redistribution model.

## Verification

Run the GPUI suite and exercise a staged static release with a disposable browser profile.

```sh
cargo test --locked --features render-tests --lib
./build-web.sh /path/to/new/output --static-site
node tests/static-browser.mjs /path/to/new/output
node tests/game-room.mjs /path/to/new/output
node --test tests/game-controls.mjs
```

The browser room test uses a simulated peer and the built WebAssembly interpreter. Test the real transport separately from the repository root.

```sh
cargo test --locked -p mesh-connect --lib --features mesh-protocols,native-account game_room_on_loopback
cargo test --locked -p mesh-connect --lib --features mesh-protocols,native-account game_room_loopback_latency -- --ignored --nocapture --test-threads=1
```

The timing test compares identical synthetic input arrivals with 50 ms polling, 25 ms polling and event-driven delivery. It measures local software input to framebuffer acknowledgement over a direct connection. It excludes host simulation, pairing, hardware input, display, video codecs and relay latency.

Before rollout, test the invitation on two real devices through the intended relays. Exercise four simultaneous guests, reconnection, host exit, backgrounding, controller removal, screen mirroring and a slow network. Verify external application launches with an authorized local collection. Simulated inputs cannot establish Bluetooth behavior, physical remote ergonomics or AirPlay latency.
