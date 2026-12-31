# Public game source

After the [static site build](../../apps/bluefin-gpui/site/README.md#hosting),
append the optional Harbor Lights collection **before** computing the
deployment inventory. Use the same clean checkout and a fresh staging folder.

```sh
python3 -B -m unittest discover -s scripts/bluefin-edge/harbor-lights
python3 -B scripts/bluefin-edge/harbor-lights/build.py /tmp/bluefin-static
```

This step builds six mazes and two original CHIP-8 games offline. It adds
`/games.json`, eight checksum-addressed files under `/games/`, and
`/Harbor-Lights.zip` with the editable sources, instructions and license.
All player files remain unchanged. Only the public manifest and game files
get cross-origin read permission for other Bluefin clients.

Publish the whole staging folder together with the corresponding header
rules. Keep existing bindings and legacy version-specific Brotli routes.
New static player downloads bypass the Worker. Follow the [hosting
instructions](../../apps/bluefin-gpui/site/README.md#hosting).
After publishing, verify all asset hashes, including the downloadable ZIP,
then use **Games → My games → Add game source** with
`https://bluefin.mov/games.json` in a fresh profile. Check the host prompt,
eight entries, play, and refresh without duplicates. Keep this source and
its ZIP accessible when publishing future player updates.
