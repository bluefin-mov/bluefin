# Playback and transport

Bluefin uses the device player when the container, selected tracks and device
capabilities permit it. The goal is to keep the original picture when the
device can decode it. Network budgets, manual quality choices, external
tracks and decoder support can change the selected stream.

## Playback paths

| Client | Video path | What to verify |
| --- | --- | --- |
| iOS and tvOS | AVPlayer, with AetherEngine for eligible Matroska sources in the main build | Check a direct file, a remux and a compatibility stream. Test seeking while paused and playing, with rooms automatic, enabled and disabled. |
| Android and Android TV | Media3 through the authenticated playback proxy | Check decoding, remote navigation, changing tracks and releasing the previous session. |
| Native desktop with libmpv | libmpv with bounded forward and backward buffering | Check hardware decoding and the fallback renderer separately. |
| Browser | Browser video element with direct and room presentations | Check ownership when changing sources, seeking and leaving the room. Test with a cold cache as well as a warm cache. |
| Web-based TV clients | Platform video element and supported streaming formats | Exercise native and segmented playback on each target model. |

The Apple engine revision and notices are in [PlaybackLicenses](../apps/bluefin-apple/PlaybackLicenses/Sources.txt).
[Moonfin's playback guide](https://github.com/Moonfin-Client/Moonfin-Core/wiki/Playback-and-Codecs)
and [Top Shelf provider](https://github.com/Moonfin-Client/Moonfin-Core/blob/bf78e4e2253a1fccaad7d1e2a6011fb5d86674b0/tvos/MoonfinTopShelf/ServiceProvider.swift)
are implementation references. The server and account model remain Bluefin's.

## Seeking and storage

The native proxy can reuse completed ranges of eligible on-demand video
during the same playback. It uses an unlinked scratch file with a 4 GiB
ceiling per session and a 1 GiB free-space reserve. It stores bytes as
they arrive. A seek into an uncached interval still needs the source.
Closing the session releases the file. This cache is separate from offline
downloads and library storage.

Check marker jumps against the actual start and end times. A matching
segment or recognized chapter is required. Verify that a delayed seek cannot
resume a paused player or update a different episode. Measure startup from
selection to first displayed frame independently from subsequent stalls,
seek latency and renderer test duration.

## Transport boundaries

Connect uses a pinned, mutually authenticated TLS 1.3 session with
X25519MLKEM768 and ML-DSA-65. The outer peer identity and the inner
certificate pin serve different roles. A classical-only peer must fail
the inner handshake.

The native HTTPS clients and server prefer hybrid key exchange where
supported and retain compatible choices for other HTTPS peers. Check the
negotiated group on the connection under test. A browser, system player
or reverse proxy controls its own TLS negotiation. The transport changes
do not replace passkeys or export authenticator keys.
