# Playback and transport

Bluefin uses the device player when the container, selected tracks and device
capabilities permit it. The goal is to keep the original picture when the
device can decode it. Network budgets, manual quality choices, external
tracks and decoder support can change the selected stream.

## Playback paths

| Client | Video path | What to verify |
| --- | --- | --- |
| iOS and tvOS | AVPlayer, with AetherEngine for eligible Matroska sources in the main build | Check a direct file, a remux and a compatibility stream. Test seeking while paused and playing, with rooms automatic, enabled and disabled. |
| Android and Android TV | Media3 with device codec profiles and an explicit HLS type for private proxy URLs | Check decoding, remote navigation, changing tracks and releasing the previous session. |
| Native desktop with libmpv | libmpv with bounded forward and backward buffering | Check hardware decoding and the fallback renderer separately. |
| Browser | Browser video element with direct and room presentations | Check ownership when changing sources, seeking and leaving the room. Test with a cold cache as well as a warm cache. |
| Roku and Vega | Roku Video and Vega HLS with the full on-demand timeline | Resume well into a title, seek behind the bookmark and check that progress uses the original clock. |
| Web-based TV clients | Platform video element and supported streaming formats | Exercise native and segmented playback on each target model. |

The Apple engine revision and notices are in [PlaybackLicenses](../apps/bluefin-apple/PlaybackLicenses/Sources.txt).
[Moonfin's playback guide](https://github.com/Moonfin-Client/Moonfin-Core/wiki/Playback-and-Codecs)
and [Top Shelf provider](https://github.com/Moonfin-Client/Moonfin-Core/blob/bf78e4e2253a1fccaad7d1e2a6011fb5d86674b0/tvos/MoonfinTopShelf/ServiceProvider.swift)
are implementation references. The server and account model remain Bluefin's.

For TV grants, the server checks the selected source and playback policy
before copying tracks into HLS. It can retain compatible SDR H.264 video
up to 1080p and compatible stereo AAC-LC audio. Missing metadata, external
tracks, bitrate limits and incompatible formats can require conversion.
These limits apply to that TV compatibility path. They do not cap direct
playback on devices with broader decoder support.

## Choosing picture and sound

Check the source, the decoder and the current output separately. A file
tag describes the source. Successful decoding alone cannot establish that
a television entered Dolby Vision or that an AVR received Atmos.

* Apple and Android rank eligible on-demand files by resolution, then by
  usable range where available, then bitrate. Manual version and track
  choices stay pinned. Auto can use a higher rate on cellular. Low Data
  Mode and explicit quality limits still apply.
* On tvOS, fullscreen video supplies the asset's display criteria to the
  window when Match Content is enabled. Auto favors fullscreen for direct
  HDR on an eligible display. Selecting a room explicitly allows a
  high dynamic range Metal presentation on compatible systems.
  Playback Information distinguishes the source
  range, local audio conversion and system output channels.
* For compatible Apple Matroska files, AetherEngine can adapt a Dolby
  Vision profile 7 stream with a usable HDR10 base. This path may produce
  profile 8.1 or HDR10. It does not reproduce the full enhancement layer.
  TrueHD and DTS can be decoded locally into channel audio. That conversion
  does not retain Atmos or DTS:X objects. Preserve a compatible encoded
  track such as E-AC-3 JOC when the playback path allows it.
* Android checks the active display and decoder together. On Android 13
  and newer, encoded surround needs matching route and playback evidence.
  Re-test playback after reconnecting HDMI or changing to headphones.
* Browser playback probes the current display and decoder. With multiple
  HLS renditions, constrained connections can open at a lower rate. In
  Auto, sustained dropped frames can temporarily cap quality. Successful
  decoding releases that cap. Desktop checks the installed libmpv decoders
  and lets mpv select the output channel layout. The GPUI surface is SDR.
  The software renderer converts PQ and HLG to sRGB in floating point
  before handing frames to the 8-bit surface.
* The server preserves compatible dynamic metadata on stream copy. A
  Dolby Vision format with a fallback base can be advertised for that
  base alone. Preserving the Dolby Vision configuration requires a decoder
  declaration for Dolby Vision itself. Video converted to SDR and audio
  re-encoded for compatibility cannot carry the original output guarantees.

For validation, switch between HDR10, HLG, HDR10+ and known Dolby Vision
profiles on an SDR display and a compatible HDR display. Check the TV and
receiver status alongside Playback Information. Test 5.1, 7.1 and stereo
routes, a bandwidth drop and recovery, and a manually selected rendition.
With one direct file, Auto can retry at the bookmark with a smaller budget.
Seamless changes in both directions require multiple renditions.

Run `sh apps/bluefin-universal/tests/fixtures/hdr.sh` with libmpv and an
FFmpeg build that supports 10-bit x265 and TrueHD. This exercises desktop
decoding and seeking with generated HDR10 and HLG color bars.

## Apple room playback

Switching views keeps the current player and playback position. On tvOS the
room, lighting, remote and view controls sit beside the playback tools.
Check that Back restores focus to the tool that opened each panel.

The room uses a Metal texture at the decoder's output dimensions. On eligible
iOS and tvOS 26 devices, direct HDR in an explicit room uses linear half-float
video and an extended-range drawable. The compositor maps the result to
available headroom. Native fullscreen remains the path for dynamic Dolby
Vision output. Older displays and a failed extended-range surface use the
system SDR conversion. The renderer keeps at most two GPU submissions in flight and
retains the latest pending image. Its resolution budget follows camera motion
and sustained GPU pressure. A paused picture gets a redraw as the budget
recovers. Check both motion and the paused image on the target device.

Rooms open at the seated view. Center restores that view without changing
the picture fit. Fill with TV, camera zoom and viewing distance are explicit
controls, independent of the aspect ratio of the programme.

The Den uses the original cabinet mesh to mask the curved phosphor surface.
The native renderer caches four samples of visibility per drawable pixel.
The 4∶3 aperture follows presentation dimensions, including non-square pixels.
Original shows the full picture. For a matching picture, Zoom crops 3% on each
edge. The Penthouse uses a fixed-width panel with a minimum aspect of 16∶9.
Original centers narrower video between black bars. Zoom crops to fill the
panel, while Stretch changes the picture proportions. For wider movies only
the height of the panel changes. Test each mode on the same paused frame.

To verify the Den, run `node tests/room-radiance.mjs` in `apps/bluefin-gpui`
with Playwright Chromium installed. Check the open lower edge from below,
then switch off the pendant and vary daylight, the TV image and other lamps.
The colored glass should pick up incident light and moving highlights.
With all sources dark it should stay dark.

## Seeking and storage

Use one timeline for a title. Convert the saved position to the stream clock
once by subtracting any server start offset. Desktop libmpv gets the position
before opening the file. The browser sets the native start position before
metadata where supported, with a fallback at metadata load. An early manual
seek takes precedence. For segmented playback, check both the moving buffer
and playback position before retrying a stalled download. A paused player
must remain paused.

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

Native Connect endpoints use Iroh's path selection. Keep relays available
for initial contact and for networks where UDP cannot connect directly.
A routed VLAN still needs a working route and firewall rules that allow the
traffic. The browser transport in this build uses relays. Check the actual
media connection when diagnosing slow transfers. A relay during setup or a
single latency measurement does not establish a bitrate. Automatic playback
uses a positive bandwidth estimate when available and preserves manual choices.

Connect uses a pinned, mutually authenticated TLS 1.3 session with
X25519MLKEM768 and ML-DSA-65. The outer peer identity and the inner
certificate pin serve different roles. A classical-only peer must fail
the inner handshake.

The native HTTPS clients and server prefer hybrid key exchange where
supported and retain compatible choices for other HTTPS peers. Check the
negotiated group on the connection under test. A browser, system player
or reverse proxy controls its own TLS negotiation. The transport changes
do not replace passkeys or export authenticator keys.
