# Play Bluefin music in Music Assistant

Add your Bluefin server as a **Jellyfin Media Server Library**. Music Assistant includes this source and can run [standalone](https://www.music-assistant.io/installation/). You need no Home Assistant installation, community extension or Music Assistant API token.

## Connect once

1. In Bluefin, check that the songs appear in a scanned **Music** library. Choose a non-administrator account with access to just the music you want to share. Music Assistant uses that account for everyone with access to this source.
2. In Music Assistant, open **Settings → Music → Add a music source**. Search for **Jellyfin** and select **Add**. If you already connected this server and account, open the existing source instead.
3. Enter the Bluefin server address, for example `https://music.example.org`. Include any configured server base path. Leave off the web player path, query and fragment. Use an address reachable from the Music Assistant server and leave certificate verification on.
4. Choose **Quick Connect**. Approve the displayed code in a compatible client signed in to Bluefin, or use [Bluefin's SSO approval page](SINGLE_SIGN_ON.md#native-apps-quick-connect) if configured. You can also use the Bluefin account's username and password. Save the source.
5. After sync, select a player in Music Assistant, search for a known track and play it. Try seeking. Music Assistant manages the queue and speaker group.

To disconnect, remove the source in Music Assistant and revoke its device session in Bluefin. Changes already saved to Bluefin remain there.

## What comes across

The [Jellyfin source](https://www.music-assistant.io/music-providers/jellyfin/) imports artists, albums, tracks and audio playlists. It requests the original audio file from Bluefin and supports byte ranges for seeking. Favoriting a track changes the connected Bluefin account's favorites. Adding and removing tracks on an editable playlist also changes that playlist in Bluefin. Create new playlists in Bluefin first. The source cannot write artist or album favorites. See the provider guide for version-specific reordering and duplicate-track limits.

Only content exposed by the Bluefin server's music API is available. Subscription services, videos, Bluefin's player interface and watch parties remain separate. To control Music Assistant from Bluefin, use the [optional connection in the other direction](MUSIC_ASSISTANT_CONNECTION.md).

- **Empty library** — Check the library type and the connected user's visibility, complete a Bluefin scan and sync the source again.
- **Unavailable track** — Check playback and download permissions. The [provider](https://github.com/music-assistant/server/blob/2.11.3/music_assistant/providers/jellyfin/parsers.py) uses the server's `CanDownload` flag for availability. Grant downloads only if appropriate. Tracks missing stream metadata need a successful media probe in Bluefin.
- **Connection fails** — In a container, loopback normally points to the container itself. Check DNS, certificate trust and the server base path from Music Assistant's network. Keep stream URLs private because they carry a session token.

## Reproduce the compatibility check

Use Python 3.11 or later with FFmpeg and ffprobe on the path. These commands use the [Music Assistant 2.11.3 provider's client version](https://github.com/music-assistant/server/blob/2.11.3/music_assistant/providers/jellyfin/manifest.json) in a temporary environment.

```sh
cargo build --locked -p ferrofin-server
env_dir=$(mktemp -d)
python3 -m venv "$env_dir"
"$env_dir/bin/python" -m pip install aiojellyfin==0.14.1
"$env_dir/bin/python" tests/music_assistant_provider/check.py target/debug/ferrofin-server
```

The check starts a loopback server in a disposable directory, scans a two-second silent FLAC and connects as a non-admin user. It exercises password and Quick Connect sign-in, discovery, search, exact audio bytes, a range request, track favorites and playlist edits. It tests the HTTP contract used by the provider. The Music Assistant UI, speaker output, lyrics, playlist reordering and similar-track quality require separate checks.
