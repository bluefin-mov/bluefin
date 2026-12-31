# Games in Bluefin

[Open Games](https://bluefin.mov/#games) and unlock your profile as usual. On a compact screen use **More → Games**. The default TV sidebar puts Games after Sports. Existing explicit reordering is preserved. Games and personal imports stay out of media Search.

Choose **All**, **2 players**, **Party**, **Retro**, **My games**, **PC play** or **Emulators**. On TV or with a keyboard, Right cycles through these categories, Up and Down move between titles, and Select or Enter opens one. Left goes back to the system list from a system page, then to the sidebar. During play, Back or Escape opens the game menu. A second Back exits. On a touch screen use the buttons or tap a square. Open **Menu → How to play** for the current goal, controls and tips. On phones and computers the header also has a Help button. Return to the same position with Select or Back.

## Included games

TV, native desktop and public web include 24 games and Game Maker. After loading, 22 games and Game Maker can run offline. The two party rooms need Bluefin Connect and two to four guest phones. On a packaged phone or NAS client, choose **Party → Host a party on the web** to open the web host.

| Game | How to play |
| --- | --- |
| Lightwell | Rotate pipes until all tiles connect to the lamp. The board resumes locally. |
| Beacon Sprint | Carry the mail to 12 lighthouses. Pick Left or Right to keep running and Down to stop. Use Select, Jump, Up or Space to leap. Jump against a wall to kick away, or collect a blue updraft to jump again in midair. Avoid red drones. Press Jump after finishing to advance. Your next route saves locally. |
| Prism Break | Aim with Left or Right before serving. Select serves or pauses. Drag the paddle to aim rebounds and catch powerups. |
| Harbor Lights | Switch on every lamp. Select flips that lamp and its direct neighbors. Solve a board to advance. |
| Signal Four | Choose a column and drop a counter. Line up four. Play against the computer or switch to two players before the first move. |
| Treasure Sweep | Find the safe tiles. Numbers count nearby reefs. Switch to Mark below the grid to flag reefs. |
| Cargo Shift | Slide a neighboring tile into the gap. Sort 1 to 15 with the gap last. |
| Chess | Select a piece and its destination. Castle by choosing the king's destination. Choose among four promotions. |
| Checkers | Capture whenever possible. Continue jumps with the same piece. Reach the last rank to become a king. |
| Signal Siege | Pass the controls and look away during the other player's turn. Capture the beacon while avoiding reefs. A scout can beat an admiral. |
| Caption Current | Answer an original prompt on each phone, then vote for another player's answer. Most votes wins. |
| Common Ground | Guess which choice the group will prefer. Each majority vote earns a point. |
| Soundings | Solve eight short sums alone or invite up to four phone players. |
| Current Runner | Collect pearls and avoid crossing your own growing trail. |
| Star Catch | Catch six stars per wave and dodge rocks. Keep your lives through all five waves. |
| Tide Pairs | Pass the controls after a miss. Match two cards to keep your turn. |
| Reef Run | Start, then tap a lane or steer with Left and Right to the nearest opening. Your best score stays on the device. |

**Retro** contains seven playable community games. Each loads with its own controls and timing. Select the game for instructions. Use the game menu for a fresh start.

| Game | Creator | Goal |
| --- | --- | --- |
| Cave Explorer | John Earnest | Move crates and explore the caves. Select picks up crates. The menu can reset a puzzle. |
| Glitch Ghost | Jackie Kircher | Guide visitors with a ghost and solve the graveyard puzzles. |
| Flight Runner | TodPunk | Move in four directions to stay inside the tunnel. |
| Knumber Knower | John Earnest | Compare the top number with the bottom one before time runs out. |
| Tank! | Rectus | Take turns adjusting trajectory and power, then fire. |
| Masquer8 | Chromatophore | Use the keypad to match the background pattern. F checks your work. |
| Danm8ku | buffi | Dodge eight waves of projectiles. |

## Controllers and mirroring

On Apple TV and Android TV, use the remote for the regular catalog, CHIP-8 and Super-CHIP. For cartridges, scan the invitation with your phone or pair a Bluetooth controller in system settings. Party guests use their phones.

On Android TV, open **More → Games** and press Right to reach **Emulators**. In a cartridge game, move with the D-pad, use X and Y for the console’s A and B, and press A for Start. Press B to open Menu. The remote’s Back button also opens Menu.

Apple TV navigation uses UIKit, desktop looks for SDL2 and the browser supports standard mapped gamepads after interaction. Keyboard controls include the arrow keys, Enter or Space, and Escape.

Screen mirroring is a device setting. Bluefin does not start AirPlay or receive a cast. On iOS, capture detection covers both mirroring and recording. A short message appears when capture is detected, and Reef Run slows down. Input stays on the device running the game.

## Play with other people

- **Chess and Checkers** support two people sharing controls. On a host choose **Menu → Invite opponent** to let a second player scan a private QR code and play the other side on their own device. The host checks every move. Close the room to resume shared controls.
- **Caption Current and Common Ground** open a room automatically. Players scan the code and tap **Join game**. The host starts and advances the rounds with Select. The room shares text with the people playing. Keep captions appropriate for everyone present.
- In **Soundings**, open **Menu → Invite phones**. Use the shared screen for questions. Each phone shows answer buttons. Pick the host answer and press Select again to reveal.
- In a running CHIP-8 game **Menu → Invite phones** shares the game screen and a keypad with one guest. **My games → Use a CHIP-8 file on your phone** works in the other direction. The phone chooses a local file, runs it in its browser and sends the picture to the host. The host sends back key presses. Keep the phone page open.

### Play with a phone

Choose **Games → Emulators → Play with a phone** on the screen you want to use. Scan its QR code, tap **Join game** and choose one of the seven included cartridge examples. Keep the controller page open. The screen runs the game. Opening the menu on the screen pauses the controllers.

- Already playing a cartridge? Open **Menu → Use phone as Player 1**. NES, Master System and SG-1000 also offer **Use phone as Player 2** and **Use two phones**. In the second-player mode keep using the local controls for Player 1. Two-phone mode waits for both guests. The game itself must support two players.
- Hold a direction and a button together. A paired standard gamepad can also control the page. **Controller settings** lets you select a gamepad, change the skin, size and spacing, swap face buttons and enable vibration or calibrated tilt where available. A connection round trip measures an echoed input message, excluding rendering and the display.
- To use your own cartridge, choose **Receive a cartridge from a phone** on the destination. Scan, choose a supported raw file and confirm **Send to screen**. Only transfer games you have permission to share with that screen. Check the system and byte count on the destination and choose **Add and play**. Bluefin deduplicates the game in My games and switches that phone to Player 1. The phone keeps its file name private. The destination gets the game bytes and can retain battery saves. Exit to cancel. Interrupted transfers start over.
- For a Game Boy or Color cartridge with battery memory, check **Keep saves on this phone** before sending. The screen uses your phone’s progress instead of its local save. Save inside the game, pause and wait for **Saved to this phone** before leaving. To continue on another screen, send the same file from the same browser with the option checked. **Start from previous revision** loads the backup. Closing the page too early can lose changes. Clearing site data deletes these saves.
- Send a classic **.ch8** file through **Receive game** to let Bluefin choose between the screen and phone. Both get the file. To keep the file on your phone, use **My games → Use a CHIP-8 file on your phone** instead. When the picture appears, open **Menu → Invite a keypad** on the screen to connect a second phone as a controller.
- A phone tries to reconnect after losing a controller session. Anyone holding the invitation can take an open seat. Check the displayed player number after reconnecting. **Close room** or leaving the game ends controller sharing. Keep the QR code private.
- **PC play → Bluefin Remote** opens device selection and the desktop gateway. Streaming a PC desktop still requires a separately paired gateway. A game invitation never grants control of that desktop.

The invitation is private. Anyone with it can take an open seat. Scores belong to seats. Guests need no account or library pairing. Leaving the game closes its room. Connect uses temporary endpoints, the configured relays and a dedicated game service. The guest page removes the invitation fragment on arrival. Ordinary control rooms carry game state and bounded input. Only the separate receive mode accepts one cartridge from the guest. No room can open other apps, browse a library or execute shell commands. Relays can observe connection metadata. Congestion can increase delay.

## Make and share a game

Open **Game Maker** under All or My games. Pick Floor, Wall, Gem, Start or Exit, then tap cells to paint with that tool. On a remote or keyboard use the arrows and Select or Enter. Move below the last row to reach the tools and actions. Undo and Redo let you experiment. Choose **Play test**, collect every gem and walk to the exit. If a path is blocked, use Floor to open it.

The editor keeps a local draft, including unfinished boards. Choose **Save** to keep up to 24 playable mazes in My games. Choose **Share** where available and send the exported file. The recipient can open **My games → Add game files**, choose the .bluefin-level file and play or edit the maze. Edits to your draft leave saved copies unchanged.

A .bluefin-level file is a UTF-8 JSON document up to 4,096 bytes. This example is playable. Use a title of up to 48 characters and eight rows of eight cells. A period is floor, # is wall, * is a gem, S is the start and E is the exit. The reader accepts only these fields and never evaluates code.

```json
{"version":1,"kind":"bluefin-maze","title":"Pier walk","rows":["S...#..*","###.#.#.","....#.#.","*####.#.","......#.","##.####.","...*....","#######E"]}
```

For a programmable game on a computer, **My games → Make a CHIP-8 game** opens [Octo](https://johnearnest.github.io/Octo/) in a separate browser. Target classic CHIP-8, select **Save .ch8**, then import the file. Share only games and assets you have the right to distribute.

## Play without installing anything

Open **Games → Emulators**. Pick a system and choose the first game. The system card tells you which controls work on your device. Open Help during play or choose **Menu → How to play**.

| System | First game | What to do |
| --- | --- | --- |
| NES | Signal Lane | Press A when the white marker is under the gold bar. Green means a hit. Press Start to retry. |
| Game Boy and Game Boy Color | Harbor Catch | Move under the gem with Left or Right, then press A. Catch five. Press A to play again. |
| Master System, Game Gear and SG-1000 | Star Quay, Pocket and Classic | Move left or right to catch five stars. Three misses end the round. A retries. |
| PC Engine / TurboGrafx-16 | Signal Gate | Press A when the moving signal crosses the gold gate. Five catches win. Start resets. |
| CHIP-8 | Cave Explorer | Follow the in-game guide. Scroll down on the system page for six more games. |
| Super-CHIP | Gate Dash | Press 5 to start. Press it again when the square enters the frame. Catch five to win. On the remote, highlight 5 and press Select. |

On a keyboard, X sends A and Enter sends Start for cartridges. Choose **All emulators** to switch systems or **My games** to manage the whole library. **Get Harbor Lights** offers eight more games from Bluefin after you confirm the download.

## My games

**My games → Find free games** is available on native desktop, the public website and desktop NAS browsers. Choose a title to review the download instructions. Back cancels without opening a site. Confirm to open the creator’s page in your browser. Bluefin returns focus to **Add game files**. Save the ROM on your device, extract it if needed, then select the file in Bluefin.

| Creator page | File to choose | Download terms |
| --- | --- | --- |
| [Spacegulls by Morphcat Games](https://morphcatgames.itch.io/spacegulls) | NES `.nes` | [Free with optional payment](https://morphcatgames.itch.io/spacegulls/purchase) |
| [Tobu Tobu Girl by Tangram Games](https://tangramgames.itch.io/tobutobugirl) | Game Boy `.gb` inside the package | [Free with optional payment](https://tangramgames.itch.io/tobutobugirl/purchase). The [project](https://github.com/SimonLarsen/tobutobugirl#license) lists MIT for code and CC BY 4.0 for assets. |
| [Space Tonbow GG by Steelfinger Studios](https://steelfinger-studios.itch.io/space-tonbow-gg) | Game Gear `.gg` | [Free with optional payment](https://steelfinger-studios.itch.io/space-tonbow-gg/purchase) |
| [CHIP-8 Archive](https://johnearnest.github.io/chip8Archive/?sort=platform) | Pick a title under **chip8** and choose **Download Rom** for a classic `.ch8` file. | [CC0 dedication](https://github.com/JohnEarnest/chip8Archive#licensing) for rights held by contributors |

These links open external pages only after you confirm. Bluefin never syncs those pages or adds a download automatically. Each creator sets their terms. Check them before sharing a file. Compatibility depends on the cartridge and emulator profile.

Use **My games → Add game files** or **Add a folder** where offered. Desktop scans nested game and Steam libraries up to 12 levels deep, 200,000 inspected entries and 5,000 games. It skips symbolic links and imports no executables. Select a Steam library or steamapps folder to find manifests. You can also select a mounted NAS share or the output folder of your own library manager. Configure acquisition and verify rights at the source. Bluefin has no built-in archive scraper, indexer or automatic download queue.

After a selection, Bluefin reports how many games it added, already had or skipped. It highlights the first new game, or the first match if all the recognized files were duplicates. Select the highlighted game to play. You can cancel a file or folder selection and retry without interrupting future automatic source checks.

Web, NAS and packaged browser clients with a file picker accept .ch8, .sc8, .sch8, supported .nes, .gb, .gbc, .sms, .gg, .sg, .sg1000 and .pce cartridges, and .bluefin-level mazes. Cartridge memory imports share a 64 MiB budget. Desktop browsers also recognize Steam appmanifest files. Confirm the title and Steam ID before launch. The library displays up to 48 personal games per page. On native desktop, add a folder and choose **Remember this source** to reload it when Games opens. Up to 32 folders can be remembered.

Open **Sources → Game files and sources** or **Games → My games**. Choose **Add game source** to use your own HTTPS collection on devices including Apple TV. Copy the address to the clipboard first on native desktop. Review the host, then confirm to import. **Remember this source** saves the address locally. **Refresh** checks it again after confirmation. Choose **Auto-sync** separately on each device to check that source on entering Games and every five minutes while browsing. Unchanged manifests skip the game downloads for the current session. A failed import leaves existing games intact. **Stop syncing** keeps the address. Game saves, private files and emulator preferences never transfer through this feature. **Forget** removes the address and leaves imported games available until you close the app. Each device stores its own list of up to 16 addresses. Where the browser supports it, Add game files also accepts a .bluefin-games manifest with absolute URLs.

Use [the source generator](tools/game-source.py) with a folder you have permission to share. See [format, checksum and deduplication rules](src/games/import/SOURCES.md). Sources can serve homebrew programs, supported cartridges and shared mazes. Host the files yourself or use a compatible provider. Bluefin does not grant distribution rights, share your library publicly, or verify a provider’s license.

- Classic CHIP-8 programs use the .ch8 extension, with 2 to 3,584 bytes. The interpreter runs locally, with a hex keypad, 60 Hz timers, a bounded instruction budget, clipped sprites and a visual sound indicator. Unsupported instructions or invalid memory access stop the game. Rename a Super-CHIP file to .sc8 or .sch8 to select the separate Super-CHIP interpreter profile. No system BIOS is bundled.
- Supported iNES files (.nes) can play directly in Bluefin. The core accepts a bounded subset of standard headers for mappers 0, 1, 2, 3, 4, 7, 9, 10, 11, 34, 66, 71, 79, 87, 94, 180 and 206. Board sizes are checked separately. NES 2.0 and submappers are outside this list. Other .nes files can still be opened through the system association on native desktop. Individual titles may need special accessories, timing or hardware.
- On desktop, choose Steam appmanifest files (.acf) or Steam game shortcuts (.url). Bluefin parses only a numeric application ID for launch. Confirm **Open** to hand off to the Steam client. Steam handles accounts, installation, entitlement and game-specific controls.
- Bluefin also plays .gb and .gbc cartridges from 32 KiB to 8 MiB with conventional header sizes and supported ROM-only, MBC1, MBC2, MBC3 and MBC5 variants. Games with battery RAM can keep progress on this device.
- [jgenesis](vendor/jgenesis/README.md) plays Master System (.sms), Game Gear (.gg), SG-1000 (.sg or .sg1000) and PC Engine / TurboGrafx-16 HuCards (.pce) locally. Use raw dumps up to 4 MiB, in 8 KiB banks (1 KiB for SG-1000). An optional 512-byte copier header counts toward the limit. Compatibility varies by mapper and timing. Disc images, firmware and expansion controllers are outside these profiles.
- On Sega systems A and B send 1 and 2. Start sends Pause on Master System and Start on Game Gear. On PC Engine A and B send I and II, Start sends Run and Select sends Select.
- **Emulators** opens nine built-in systems. Select a system, then play the first game, add compatible files where supported or choose **Add game source**. On Apple TV use a paired controller or a phone for cartridges. CHIP-8 and Super-CHIP also accept the remote. The system list offers no store links or native downloads.
- The included original samples are Signal Lane for NES, Harbor Catch in monochrome and color, Gate Dash for Super-CHIP, Star Quay for three Sega systems and Signal Gate for PC Engine. Bluefin generates cartridges locally from [original source](src/games/samples) with its own art. No vendor firmware or game dumps are included.
- Use .ch8 for classic CHIP-8 and .sc8 or .sch8 for the [Super-CHIP 1.1 profile](https://chip8kb.gulrak.net/reference/variants/superchip/). Both accept 2 to 3,584 bytes. High resolution is 128 × 64. Low resolution uses historical 8 × 16 extended sprites. Flags last for the session. XO-CHIP programs and modern mode-switch quirks are outside this profile.
- For a desktop emulator, choose the application in the game review, or associate the file type with your emulator in the operating system. Select .gb, .gbc, .gba, .nes, .sfc, .smc, .n64, .z64, .gen, .sms, .gg, .nds, .pce, .rom, .a26, .lnx, .wsc, .d64, .iso, .chd, .rvz and other recognized cartridge or disc formats. Confirm **Open** to use that association. Bluefin cannot verify an external application's controller requirements, save format or compatibility.

## Choose a desktop emulator

On the native desktop app, select a game that uses an external emulator.
Choose **Choose emulator** or press **E** to select an installed application.
Bluefin remembers that application for this file extension on this device.
Review its path and choose **Open**. Choose **Use default app** or press **D**
to return to the operating system association. Cancel closes the review.

The emulator receives the selected game as one argument. Apps that need
additional launch options must be configured separately. macOS app bundles
open through the system application launcher. File, application and executable
checks run again before launch. Multi-disc sets need all their companion
files in the expected folders. Controls, saves, emulator compatibility and
system firmware remain the responsibility of the selected emulator.

These app choices stay in this device's local settings. Game source manifests
and profile synchronization cannot select or launch an application.

## Console controls

On Apple TV, use the remote to browse and a phone or paired game controller to play a cartridge. Use the arrow keys to move, X for A, Z for B, Enter for Start, Space for Select and Escape for the menu. A mapped controller uses the D-pad or left stick, south and east face buttons, Start and Select. The north button opens the menu. On a touch screen hold the labeled directions or buttons. On native desktop use **Menu → Open in emulator** and confirm the handoff to use the system association instead. Exiting suspends the last console in memory until another console replaces it or the app exits. Use **Menu → Turn on scanlines** to dim alternate rows. Turn them off to return to the original picture. **Switch flat / theater** changes the view without restarting. During local play, **Enable rewind** begins recording short snapshots. After playing, select **Rewind up to 5 seconds** from the menu. Supported NES games also offer **Enable run-ahead** to show a predicted frame. Turn it off if play slows down.

**Battery saves.** Use the game’s own save command. When the core exposes battery memory, Bluefin checks for changes every ten seconds of play and on pause or exit. It keeps current and previous checked copies separately from the cartridge. A damaged latest revision can fall back to the previous copy. Bluefin leaves external emulator files alone. Battery saves do not capture the whole machine and are not automatically synchronized. A temporary browser profile loses them on close, and tvOS can purge its cache. Avoid relying on either for your only copy. See [system design and validation](GAMES-PLATFORM.md).

Bluefin uses [TetaNES core 1.0.0](https://docs.rs/tetanes-core/1.0.0/tetanes_core/) from [upstream revision 515b40f](https://github.com/lukexor/tetanes/tree/515b40f50af02a0399aac0efc02f86c80e7bf015/tetanes-core) under its [MIT license](src/games/TETANES-LICENSE-MIT). The pause screen includes the license notice. Only the runtime library is linked. The application supplies local bytes through an in-memory reader, with the core’s SRAM directory disabled. A bounded clock advances up to two frames per draw. SDL2 queues mono 48 kHz audio when available. The player continues silently if the optional audio device cannot open.

Handheld support uses [vibe-emu-core 0.1.0](https://github.com/vulcandth/vibeEmu/tree/bfc97d9c36a8dff017ac1f71a12100d0c59c312f/crates/vibe-emu-core) without its filesystem state store. [MIT](src/games/VIBE-LICENSE-MIT) and [SameBoy Expat](src/games/SAMEBOY-LICENSE) notices are included in the pause screen. Bluefin passes only cartridge bytes and uses no external boot firmware.

## Distribution and source

The license for a core does not grant rights to its games, firmware or artwork. The system list is limited to working players with the notices described here. External desktop associations point to applications chosen by the user. The application never installs or downloads a native core from a game manifest.

Bluefin ships the [jgenesis 0.15.1 cartridge cores](vendor/jgenesis/README.md) for Master System, Game Gear, SG-1000 and PC Engine under [GPL version 3](vendor/jgenesis/LICENSE). The source distribution includes the modified Rust crates, the Bluefin frontend and a record of the upstream revision and changes. The PC Engine player supports HuCards only.

Other candidates need separate review. [mGBA](https://github.com/mgba-emu/mgba/blob/master/LICENSE) uses MPL 2.0. [Mesen](https://github.com/SourMesen/Mesen2) uses GPL terms. [Snes9x](https://github.com/snes9xgit/snes9x/blob/master/LICENSE) includes noncommercial restrictions. [Libretro lists different terms per core](https://docs.libretro.com/development/licenses/). Apple distribution also requires review under [App Review Guideline 4.7](https://developer.apple.com/app-store/review/guidelines/#mini-apps-mini-games-streaming-games-chatbots-plug-ins-and-game-emulators).

The original Bluefin games use in-house rules, prompts and generated graphics. Chess uses the MIT-licensed [cozy-chess 0.3.4](https://github.com/analog-hors/cozy-chess) rules engine. The [MIT notice](src/games/table/COZY-CHESS-LICENSE-MIT) is also available in its pause screen. The NES player uses the separately credited MIT core above.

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
node tests/games-library.mjs /path/to/new/output
node tests/party-guest.mjs
```

The browser room test uses a simulated peer and the built WebAssembly interpreter. Test the real transport separately from the repository root.

```sh
cargo test --locked -p mesh-connect --lib --features mesh-protocols,native-account game_room_on_loopback
cargo test --locked -p mesh-connect --lib --features mesh-protocols,native-account game_room_loopback_latency -- --ignored --nocapture --test-threads=1
```

The timing test compares identical synthetic input arrivals with 50 ms polling, 25 ms polling and event-driven delivery. It measures local software input to framebuffer acknowledgement over a direct connection. It excludes host simulation, pairing, hardware input, display, video codecs and relay latency.

Before rollout, test the invitation on two real devices through the intended relays. Exercise four simultaneous guests, reconnection, host exit, backgrounding, controller removal, screen mirroring and a slow network. Verify external application launches with an authorized local collection. Simulated inputs cannot establish Bluetooth behavior, physical remote ergonomics or AirPlay latency.
