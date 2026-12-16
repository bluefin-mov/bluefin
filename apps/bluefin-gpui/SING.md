# Sing in the shared music player

Open a song and choose **Sing** or press **S**. Choose a timed line to seek.
Scrolling pauses automatic following. **Follow lyrics** returns to the song.
On a keyboard or remote, move left or right between controls, up or down
between lines and press Enter to select. Space toggles playback. The plus and minus keys change the active vocal
control in five-point steps. Back or
Escape closes Sing before leaving the player.

## Lyrics and vocals

The player follows the decoder's clock. A matching library package can supply
word or syllable timing, including simultaneous voices. Ordinary library lyrics
keep their own timing and offset. If a song has no lyrics, **Paste LRC** reads
timed text from the clipboard for this session once the duration is known.
The player never estimates word timing from text or searches a public provider.

**Lead vocal** is available with a matching stem package. Drag to set a level.
Releasing the slider requests one mix. **Backing** sets the lead to zero.
**Original** restores the source recording. TV and short layouts have presets
and fine steps. The mix uses the library's existing single-decoder audio lease,
so changing levels can briefly interrupt playback. The service accepts songs
up to 15 minutes for a full-length mix. It requires the library's MP3 encoder
and a release that supports source-bound Sing requests.

**Prepare in library** appears only when the owning library advertises its
vocal separation service and the song is at most five minutes long. It prepares audio from the
recording already in that library. On a desktop using the embedded server,
preparation and mixing run on that computer. A connected library performs them
on its own server. Closing Sing cancels pending preparation. Stem-only packages
can be used with regular library lyrics or pasted LRC.

Without stems, **Reduce center** can soften centrally mixed voices and
instruments together. This runs locally on stereo audio. In a browser it
requires a known stereo track and the private same-origin media worker.
Public cross-origin streams stay on the browser's ordinary output path.

## Microphone

Use headphones before choosing **Monitor mic**. Monitoring is optional.
It routes audio to local output only. Bluefin does not record or transmit
microphone samples. Linux and Windows need SDL2. A web host must provide
Web Audio and microphone permission. Pause playback, leave Sing or move
focus away from the player window to stop monitoring. A host that owns its
own native player also owns that player's audio and Sing controls.

## Reproduce the Linux playback test

Build the desktop runtime and the GPUI test executable from the same checkout.
Use the executable path printed by Cargo for the second argument below.
The test needs the usual Linux GPUI libraries, a headless WGPU adapter,
libmpv, FFmpeg with libmp3lame and ffprobe. Set `BLUEFIN_MPV_LIBRARY` if
libmpv is installed outside the system search path.

```sh
# Run from apps/bluefin-gpui
cargo build --locked --manifest-path ../bluefin-runtime/Cargo.toml
cargo test --locked --features render-tests --lib sing::
node --test tests/sing-audio.test.mjs
python3 test-sing.py /path/to/bluefin-runtime /path/to/bluefin_gpui-test --capture /tmp/bluefin-sing.png
```

The launcher creates a temporary profile, scans four generated recordings
and loads the main track’s LRC. It then installs matching test stems,
dispatches touch events to the laid-out GPUI slider and checks actual libmpv
playback, paused seeking, the vocal mix, original restoration and resume.
The test uses a null audio sink and never opens a microphone. It exercises
supplied stems independently of the optional separation model. The test then
uses the remote controls to exclude a holiday song and verifies that both
remaining short tracks play in sequence through their natural ends.
