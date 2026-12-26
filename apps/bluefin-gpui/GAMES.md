# Games in Bluefin

[Open Games](https://bluefin.mov/#games) and unlock your profile as usual. On a compact screen use **More → Games**. The default TV sidebar puts Games after Sports. Existing explicit reordering is preserved. Games and personal imports stay out of media Search.

Choose **All**, **2 players**, **Party**, **Retro**, **My games** or **PC play**. On TV or with a keyboard, Right cycles through these categories, Up and Down move between titles, and Select or Enter opens one. Left goes back to the sidebar. During play, Back or Escape opens the game menu. A second Back exits. On a touch screen use the buttons or tap a square.

## Included games

The TV, native desktop and public web hosts include all 20 titles. Eighteen can run without an internet connection after loading. The two party rooms need Bluefin Connect and two to four guest phones. On a packaged phone or NAS client, choose **Party → Host a party on the web** to open the web host.

| Game | How to play |
| --- | --- |
| Lightwell | Rotate pipes until all tiles connect to the lamp. The board resumes locally. |
| Beacon Sprint | Carry the mail to 12 lighthouses. Pick Left or Right to keep running and Down to stop. Use Select, Jump, Up or Space to leap. Jump against a wall to kick away, or collect a blue updraft to jump again in midair. Avoid red drones. Press Jump after finishing to advance. Your next route saves locally. |
| Prism Break | Move or drag the paddle to bounce the ball through bricks. Catch powerups and clear the board. |
| Chess | Select a piece and its destination. Castle by choosing the king's destination. Choose among four promotions. |
| Checkers | Capture whenever possible. Continue jumps with the same piece. Reach the last rank to become a king. |
| Signal Siege | Pass the controls and look away during the other player's turn. Capture the beacon while avoiding reefs. A scout can beat an admiral. |
| Caption Current | Answer an original prompt on each phone, then vote for another player's answer. Most votes wins. |
| Common Ground | Guess which choice the group will prefer. Each majority vote earns a point. |
| Soundings | Solve eight short sums alone or invite up to four phone players. |
| Current Runner | Collect pearls and avoid crossing your own growing trail. |
| Star Catch | Catch the stars and avoid rocks. |
| Tide Pairs | Pass the controls after a miss. Match two cards to keep your turn. |
| Reef Run | Start, then steer through the next gap. Your best score stays on the device. |

**Retro** contains seven playable community games. Each loads with its own controls and timing. Select the game for instructions. Use the game menu for a fresh start.

| Game | Creator | Goal |
| --- | --- | --- |
| Cave Explorer | John Earnest | Move crates and explore the caves. Select picks up crates. The menu can reset a puzzle. |
| Glitch Ghost | Jackie Kircher | Guide visitors with a ghost and solve the graveyard puzzles. |
| Flight Runner | TodPunk | Keep a plane inside a narrow course. |
| Knumber Knower | John Earnest | Compare the top number with the bottom one before time runs out. |
| Tank! | Rectus | Take turns adjusting trajectory and power, then fire. |
| Masquer8 | Chromatophore | Use the keypad to match the background pattern. F checks your work. |
| Danm8ku | buffi | Dodge eight waves of projectiles. |

## Controllers and mirroring

All included titles accept directions and Select on the Siri Remote. No included title requires a Bluetooth controller. For the party games, guests use their phones. Pair gamepads in system settings. TV navigation uses UIKit, desktop looks for SDL2 and the browser supports standard mapped gamepads after interaction. Keyboard controls include the arrow keys, Enter or Space, and Escape.

Screen mirroring is a device setting. Bluefin does not start AirPlay or receive a cast. On iOS, capture detection covers both mirroring and recording. A short message appears when capture is detected, and Reef Run slows down. Input stays on the device running the game.

## Play with other people

- **Chess and Checkers** support two people sharing controls. On a host choose **Menu → Invite opponent** to let a second player scan a private QR code and play the other side on their own device. The host checks every move. Close the room to resume shared controls.
- **Caption Current and Common Ground** open a room automatically. Players scan the code and tap **Join game**. The host starts and advances the rounds with Select. The room shares text with the people playing. Keep captions appropriate for everyone present.
- In **Soundings**, open **Menu → Invite phones**. Use the shared screen for questions. Each phone shows answer buttons. Pick the host answer and press Select again to reveal.
- In a running CHIP-8 game **Menu → Invite phones** shares the game screen and a keypad with one guest. **My games → Use a CHIP-8 file on your phone** works in the other direction. The phone chooses a local file, runs it in its browser and sends the picture to the host. The host sends back key presses. Keep the phone page open.

The invitation is private. Anyone with it can take an open seat. Scores belong to seats. Guests need no account or library pairing. Leaving the game closes its room. Connect uses temporary endpoints, the configured relays and a dedicated game service. The guest page removes the invitation fragment on arrival. This protocol carries game state and bounded input. It cannot transfer game files, open apps, browse a library or execute shell commands. Relays can observe connection metadata. Congestion can increase delay.

## My games

Use **My games → Add game files** or **Add a folder** where offered. Desktop scans nested game and Steam libraries up to 12 levels deep, 200,000 inspected entries and 5,000 games. It skips symbolic links and imports no executables. Select a Steam library or steamapps folder to find manifests. You can also select a mounted NAS share or the output folder of your own library manager. Configure acquisition and verify rights at the source. Bluefin has no built-in archive scraper, indexer or automatic download queue.

Desktop browsers can import local CHIP-8 files and matching Steam appmanifest files. In a browser with directory selection, choose a folder containing these files. A game launch requires confirming the displayed title and Steam ID. Files stay on the device. The library shows up to 48 games per page. On native desktop **Remember this folder** stores one path locally and reloads the folder when you next open Games. **Forget remembered folder** stops future scans. Other imports last for the session.

- Classic CHIP-8 programs use the .ch8 extension, with 2 to 3,584 bytes. The interpreter runs locally, with a hex keypad, 60 Hz timers, a bounded instruction budget, clipped sprites and a visual sound indicator. Unsupported instructions or invalid memory access stop the game. No SCHIP or XO-CHIP extensions or BIOS are included.
- On desktop, supported iNES files (.nes) can play directly in Bluefin. The core accepts a bounded subset of standard headers for mappers 0, 1, 2, 3, 4 and 7. Other .nes files can still be opened by the system emulator. Individual titles may need special accessories, timing or hardware.
- On desktop, choose Steam appmanifest files (.acf) or Steam game shortcuts (.url). Bluefin parses only a numeric application ID for launch. Confirm **Open** to hand off to the Steam client. Steam handles accounts, installation, entitlement and game-specific controls.
- For a desktop emulator, associate the file type with your emulator in the operating system. Select .gb, .gbc, .gba, .nes, .sfc, .smc, .n64, .z64, .gen, .sms, .gg, .nds or .pce files. Confirm **Open** to use that association. Bluefin cannot verify an external application's controller requirements, save format or compatibility.

## Desktop NES player

Use the arrow keys to move, X for A, Z for B, Enter for Start, Space for Select and Escape for the menu. A mapped controller uses the D-pad or left stick, south and east face buttons, Start and Select. The north button opens the menu. Use **Menu → Open in emulator** and confirm the handoff to use the system association instead. Exiting suspends the last console in memory until another console replaces it or the app exits. Use your external emulator for persistent saves. The built-in console does not read or overwrite save files.

Bluefin uses [TetaNES core 1.0.0](https://docs.rs/tetanes-core/1.0.0/tetanes_core/) from [upstream revision 515b40f](https://github.com/lukexor/tetanes/tree/515b40f50af02a0399aac0efc02f86c80e7bf015/tetanes-core) under its [MIT license](src/games/TETANES-LICENSE-MIT). The pause screen includes the license notice. Only the runtime library is linked. The application supplies local bytes through an in-memory reader, with the core’s SRAM directory disabled. A bounded clock advances up to two frames per draw. SDL2 queues mono 48 kHz audio when available. The player continues silently if the optional audio device cannot open.

## Distribution and source

The original Bluefin games use in-house rules, prompts and generated graphics. Chess uses the MIT-licensed [cozy-chess 0.3.4](https://github.com/analog-hors/cozy-chess) rules engine. The [MIT notice](src/games/table/COZY-CHESS-LICENSE-MIT) is also available in its pause screen. The native NES player uses the separately credited MIT core above.

The seven selected CHIP-8 games come from the [CHIP-8 Community Archive](https://github.com/JohnEarnest/chip8Archive/tree/761e3ffc63f43e6a849e80714122feff2afca208) under its [CC0 grant](src/games/collection/ARCHIVE-LICENSE.md#licensing). The [inventory](src/games/collection/PROVENANCE.json) identifies each file, author, revision and checksum. The source distribution includes their [Octo programs](src/games/collection/source) and exact program bytes. There is no automatic ingestion from the archive. CC0 covers only rights the contributor controls. Store review and third-party rights remain separate checks. No commercial ROMs, BIOS images, Steam content, bundled streaming clients or soundtracks are supplied.

## PC play

**Steam Big Picture** requests the controller interface of the installed desktop Steam client, including SteamOS. Steam manages licenses, accounts and controls. For streaming, enable Remote Play on the gaming PC or Steam Deck and pair it in [Steam Link](https://store.steampowered.com/remoteplay/). On Apple devices, open the app listing from PC play. A compatible controller may be needed for the selected game.

On the public website and in desktop NAS browsers, **Moonlight Web** accepts the HTTPS address of a separate [Moonlight Web server](https://github.com/MrCreativ3001/moonlight-web-stream) you operate and opens its client after confirmation. It needs its own pairing with Sunshine. Use a trusted server. Credentials, query strings and invitation fragments are rejected. The address is not saved.



On desktop choose **PC play → Moonlight + Sunshine**. Confirm to open the installed [Moonlight](https://moonlight-stream.org/) client and choose a paired computer or set up a new pairing. Install [Sunshine](https://docs.lizardbyte.dev/projects/sunshine/latest/) separately on an authorized host. Moonlight handles pairing, streaming, codec negotiation and controller delivery. Bluefin does not start a streaming server, publish a machine or open a firewall port.

To add a direct shortcut, save a small UTF-8 JSON file with the .bluefin-game extension. Choose **My games → Add game files** and select the file. Check the displayed host and application before choosing **Open**.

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
node tests/party-guest.mjs
```

The browser room test uses a simulated peer and the built WebAssembly interpreter. Test the real transport separately from the repository root.

```sh
cargo test --locked -p mesh-connect --lib --features mesh-protocols,native-account game_room_on_loopback
cargo test --locked -p mesh-connect --lib --features mesh-protocols,native-account game_room_loopback_latency -- --ignored --nocapture --test-threads=1
```

The timing test compares identical synthetic input arrivals with 50 ms polling, 25 ms polling and event-driven delivery. It measures local software input to framebuffer acknowledgement over a direct connection. It excludes host simulation, pairing, hardware input, display, video codecs and relay latency.

Before rollout, test the invitation on two real devices through the intended relays. Exercise four simultaneous guests, reconnection, host exit, backgrounding, controller removal, screen mirroring and a slow network. Verify external application launches with an authorized local collection. Simulated inputs cannot establish Bluetooth behavior, physical remote ergonomics or AirPlay latency.
