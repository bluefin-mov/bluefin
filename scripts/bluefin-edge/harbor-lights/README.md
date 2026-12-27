# Harbor Lights

Six editable mazes and two original CHIP-8 games for Bluefin. All games run locally.

## Play

Open **Games → My games → Add game source**. Enter
`https://bluefin.mov/games.json`, review the host and confirm.
Use **Remember this source** to save the address on this device.
Choose **Refresh** to load the collection again.

To play from the ZIP, extract it first. Choose **Add game files** and select
the six `.bluefin-level` and two `.ch8` files in **Games**.
With a desktop folder picker you can select the whole folder.

### Low Tide through Night Watch

Collect every gem, then walk to the exit. Use directions on the remote,
a controller, the on-screen controls or the arrow keys. Start with Low Tide.
Try to finish it in 19 moves. See **Workshop/Maze solutions.txt** for hints.

### Signal Buoy

Use **5** on the game's keypad. Press once to begin. Tap and release
when the boat is directly under the pearl. A catch moves the pearl and
speeds up the boat. Catch seven before you miss three. Press **5** to replay.

### Harbor Lamps

Light all nine lamps in each of four rounds. Press **1** through **9**
to flip that lamp, its neighbor to the right and the one below.
The last column wraps to the first. The bottom row wraps to the top.
Press any keypad button after winning to play again.

## Edit and share

The mazes are plain text. In a copy of a level, keep eight rows of eight
tiles. Use `S` for the start, `E` for the exit, `#` for a wall, `.` for
a path and `*` for a gem. Rename the level and change its title before
importing it. You can also draw your own level in Bluefin Game Maker.

The Workshop folder includes the original game programs. With Python 3,
run the following commands from a **copy** of the unzipped directory.
These replace the game files and regenerate the manifest.

```sh
python3 Workshop/mazes.py
python3 Workshop/cartridges.py
python3 Workshop/game-source.py Games --replace
```

You can serve the entire Games folder over HTTPS and enter the address
of `games.bluefin-games` as a source. Keep the files beside it and allow
anonymous reads from your Bluefin origin. Rebuild the manifest after
editing the games. It contains a checksum for each file.

The collection and its source are released under the GNU GPL version 3.
See LICENSE. No external game data is required.
