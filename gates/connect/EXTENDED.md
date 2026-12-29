# Extended Connect qualification

Run from a clean Linux checkout with the pinned Forge environment in
[Connect CI](README.md). Ordinary tests leave timing and network cases ignored.
The inventory compares the **compiled** native-account, mesh-protocols and
update-host test names with the explicit local and live lists. Each execution
requires an exact filter and one successful result. A renamed case, an
additional ignored case or a command that silently runs zero tests fails.

```sh
python3 -B gates/connect/test_extended.py
python3 -B gates/connect/extended.py inventory
python3 -B gates/connect/extended.py local
```

Local needs native network interfaces and FFmpeg with libvpx. Allow interface
discovery. It checks address publication and paired recovery after a port change,
then measures protected room transport with generated 720p60 VP8, game input
latency and JSON processing per MiB. The last case uses the release profile.
Run serially on an idle host for comparisons. These measure distinct workloads.

Only opt into the relay tier when use of both public relays listed in the
shipping mesh policy has been approved. It exercises delayed registration,
a saved manual invitation and a pinned relay-only handshake. Supply the public
server address of a disposable test listener and its independently approved
relay policy. Keep the listener available throughout the tests. No account
credentials, media files or personal device identities are needed.

* `BLUEFIN_TEST_RELAY_URL` selects one approved public relay for delayed registration.
* `BLUEFIN_MESH_PROBE_SERVER_ADDRESS` contains a serialized public ServerAddress.
* `BLUEFIN_MESH_PROBE_APPROVED_RELAYS` contains a JSON array of allowed relay URLs.

Run `python3 -B gates/connect/extended.py relay` or use
`forge ci run gates/connect/extended.json --id "$RUN_ID"` to exercise both
tiers in the same Forge run. Export and verify the receipt with the independently
retained producer key. Keep receipts and raw diagnostics private. This optional
workflow supplements the release workflow. Its relay tests cannot establish
behavior across residential NATs or delivery to a cellular device.

## Measure a packaged player

Use fresh profiles, the same browser, host load and synthetic clip for both
runs. With the project Playwright dependencies available, run the following
from the repository root with private scratch and staged website paths.

```sh
ffmpeg -v error -f lavfi -i testsrc2=size=640x360:rate=24 -t 45 -threads 3 \
  -g 48 -deadline realtime -c:v libvpx -b:v 1300k -an "$SCRATCH/clip.webm"
for mode in off on; do
  node apps/bluefin-gpui/tests/room-cache.mjs "$SITE" "$SCRATCH/clip.webm" "--timing-$mode"
done
```

The test selects the file through the phone UI, measures from pointer down to
the video frame's compositor submission, taps the actual ten-second jump and
samples frame counters for four seconds. The heap metric covers JavaScript
only. Measure startup over Connect separately. A video callback does not
establish when the 3D canvas reached the physical display.

On a development Apple TV build, `--bluefin-resume-check` can advance watched
progress. Run only with the owner's permission. It requires the selected item
to have the same saved position in Continue Watching. Compare the media
timeline including any stream offset. The check reports a mismatch beyond
one second or progress of six seconds or less in an eight-second observation.
A skipped selection, timeout or unrelated item cannot qualify a release.
