# Karaoke in the shared music player

Karaoke is available only for songs. Open a song and choose **Karaoke** or press **S**. Choose a timed line to seek.
Scrolling pauses automatic following. **Follow lyrics** returns to the song.
On a keyboard or remote, move left or right between controls, up or down
between lines and press Enter to select. Space toggles playback. The plus and minus keys change the active vocal
control in five-point steps. Back or
Escape closes Karaoke before leaving the player.

## Lyrics and vocals

The player follows the decoder's clock. A matching library package can supply
word or syllable timing, including simultaneous voices. Ordinary library lyrics
keep their own timing and offset. When opening music files in a browser,
select a matching `.lrc` or `.elrc` file with the recording. The player also
checks embedded lyrics locally. **Paste LRC** reads timed text from the clipboard
for this session once the duration is known.

Choose **Allow LRCLIB** to check for missing lyrics online while Karaoke is
open for this queue. This shares the song title, artist, duration and album
when available with [LRCLIB](https://lrclib.net/docs.txt). The recording,
file path and library credentials stay private. Close Karaoke or choose
**Turn off LRCLIB** to stop further lookups. Some songs only have plain
text or no matching lyrics. The player never invents word timings.

**Lead vocal** is available with a matching stem package. Drag to set a level.
Releasing the slider requests one mix. **Backing** sets the lead to zero.
**Original** restores the source recording. TV and short layouts have presets
and fine steps. The mix uses the library's existing single-decoder audio lease,
so changing levels can briefly interrupt playback. The service accepts songs
up to 15 minutes for a full-length mix. It requires the library's MP3 encoder
and a release that supports source-bound vocal mix requests.

**Prepare in library** appears only when the owning library advertises its
vocal separation service and the song is at most five minutes long. It prepares audio from the
recording already in that library. On a desktop using the embedded server,
preparation and mixing run on that computer. A connected library performs them
on its own server. Closing Karaoke cancels pending preparation. Stem-only packages
can be used with regular library lyrics or pasted LRC.

Without stems, **Reduce center** can soften centrally mixed voices and
instruments together. This runs locally on stereo audio. In a browser it
works with local audio files and supported private library streams through
the same-origin media worker. A small amount of center audio stays audible
to avoid silencing dual-mono material. Vocals panned to the sides can remain
audible. Public cross-origin streams retain their original mix.

## Microphone

Use headphones before choosing **Monitor mic**. Monitoring is optional.
It routes audio to local output only. bluefin does not record or transmit
microphone samples. Linux and Windows need SDL2. A web host must provide
Web Audio and microphone permission. Pause playback, leave Karaoke or move
focus away from the player window to stop monitoring. A host that owns its
own native player also owns that player's audio and Karaoke controls.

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
node --test tests/sing-audio.test.mjs tests/lyrics.test.mjs tests/playback.test.mjs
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
