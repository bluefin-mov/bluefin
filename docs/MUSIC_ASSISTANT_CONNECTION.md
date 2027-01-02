# Connect Music Assistant

Open **Music → Music Assistant** or choose **Music Assistant** in Sources. Connect to a server you control. If you need a server, see [Music Assistant installation](https://www.music-assistant.io/installation/). The optional connector works with an independently managed server. Each household retains its accounts, provider authorizations and speakers there.

1. Enter the HTTPS address where you sign in to Music Assistant. On the web, allow local network access if your browser asks. Use a private network or VPN for a private server.
2. Sign in to Music Assistant with your own account. On versions that support it, **Full Music Assistant** opens the server’s own interface inside Bluefin. A server or identity provider may require its own top-level browser window.
3. In the browser choose **Music → Add Music → Music Assistant**. Sign in with a Music Assistant username and password or choose **Use a profile token**. For token access, create a long-lived token under **Settings → Profile** in Music Assistant. Never enter a Spotify, Apple or other upstream password in Bluefin.
4. Choose **Connect and import** for personal playlists and favorite songs. Optionally include saved songs. Clear both options to review an individual collection. To control a speaker instead, choose **Control speakers**. Native clients with their own connectors may require the profile token and individual import review.
5. Under **Home Assistant**, check for an existing installation and operate the available media players. This is optional. Use the same server for direct imports. Bluefin does not install a second server or copy a Home Assistant credential into Music Assistant.

An interrupted provider read can be started again. During matching, **Retry unsaved playlists** reuses the failed collections while you stay signed in. Automatic imports keep the first occurrence of a matched song in each playlist. Matching keeps different editions distinct. Identical names and matched tracks in the same order count as one playlist. A different list with the same name stays untouched. For that conflict pick the individual playlist and rename the import.

Closing the browser panel ends its connection. To revoke a saved token, delete it in the Music Assistant profile. For the other direction see [Add Bluefin to Music Assistant](MUSIC_ASSISTANT_PROVIDER.md) and [Bluefin for Home Assistant](HOME_ASSISTANT.md).

## What runs where

The direct controls browse music, select an existing player, control its transport and inspect its queue. Music Assistant owns the actual output and synchronized groups. Use its own interface for provider enrollment and advanced settings. The exact controls depend on the client, account, server version and player. The app does not forward a subscription stream or provider credentials into the Bluefin player, Sing or a watch party.

| Client | Connection and scope |
| --- | --- |
| Browser and portable web player | HTTPS identity check followed by authenticated WSS. The direct panel forgets the token on close. The sandboxed server interface owns its own sign-in. Browser policies may block embedding or local network access. |
| Apple apps | Native command bridge and device Keychain. On iOS, the optional server view uses a separate nonpersistent website session. |
| Android | Native command bridge and an account-bound encrypted credential protected by Android Keystore. Server management uses a separate same-origin view without the Bluefin bridge. |
| Native desktop | Direct HTTPS connection with the token in memory while connected. Use the server’s own interface for administration. |

The current native import review is limited to 200 entries. The web reader accepts up to 3,000 entries within the response and time limits. Destination limits still apply. A playlist outside the supported bounds must be split before import. Playlist matching transfers metadata, never audio. Only transfer material you are permitted to reuse.

## Apple account and transport boundaries

The app stores the connection in an account-specific, non-synchronizing, ThisDeviceOnly Keychain item available while the device is unlocked. The key is derived from the existing Bluefin server and user identity. The payload records that same owner. These credentials are independent of the Bluefin session and are not included in account exports, Watch synchronization, invitations, or model requests.

Opening the screen checks the current Music Assistant server and user before accepting a saved connection. Changing Bluefin accounts or leaving the screen cancels UI work, clears displayed results and active UI credentials, and fences late responses. An already-started call can retain its request until it returns, and an HTTP command already sent can still take effect; canceling the UI does not prove that a remote playback command stopped. A transport failure after a mutation asks the user to refresh the queue before retrying. There is no automatic playback retry.

HTTPS uses the existing validated Rust HTTP client. Redirects and proxy-environment inheritance are disabled. Local HTTP requires explicit consent and is limited by the existing local-address validation. This connection does not silently reuse Bluefin mesh credentials or claim the Music Assistant API is post-quantum. A separately authorized mesh service adapter remains future work.

Library, player and playback requests are authenticated as the configured Music Assistant user. The connector never supplies the API's user-impersonation argument. The Music Assistant server remains the owner of provider, player, and queue permissions. Bluefin displays only selected response fields and does not copy private device details, source settings, stream details, or raw server error bodies into its UI.

## Compatibility

On connection, the native Apple and Android bridge reads /info, /auth/me and /api-docs/commands.json. It checks the known command names, supplied parameter names, and additional required parameters before enabling controls. A version with an incompatible schema does not get an invented fallback command. The server can reject actions outside the current user’s permissions.

HTTP POST /api returns the command result directly. This differs from Music Assistant's WebSocket result envelope.

| Bluefin action | Upstream command |
| --- | --- |
| Library | music/tracks/library_items, limit and offset |
| Playlists | music/playlists/library_items and music/playlists/playlist_tracks |
| Search | music/search, track media type and library_only=true |
| Players | players/all |
| Active queue | player_queues/get_active_queue and player_queues/items |
| Play or add | player_queues/play_media with explicit play or add option |
| Controls | player_queues/play, pause, previous, next and stop |

Pages contain at most 50 tracks, the UI requests 25, and player lists contain at most 200 entries. Queue display is limited to its first 50 entries. HTTP responses use the shared 8 MiB bound and 15-second timeout. The supported operations are fixed in Rust. Caller-controlled API commands, raw media URLs and broad player targets are refused.

The native bridge checks whether the playlist command supports both limit and offset. Music Assistant 2.10.8 returns the full list over HTTP, so the client slices the bounded response locally. On the web the server may split this response into WebSocket messages. The adapter waits for the final message. Versions with paged commands use the advertised parameters.

For browser connections the server must allow a credential-free cross-origin GET to `/info` and WebSocket upgrades at `/ws`. Keep TLS validation enabled. Only the HTTPS server chosen by the user is opened in the optional frame. Its title shows the destination. It receives no Bluefin credential or device permission. The browser adapter checks the server identity against the socket greeting before sending the token and closes the connection on a Bluefin owner change.

## Upstream provenance

No Music Assistant, Home Assistant or proprietary Omnidia source was copied into this implementation. The adapter was independently written against inspected public API definitions.

See the [current API guide](https://contributors.music-assistant.io/api/) and [server license](https://github.com/music-assistant/server/blob/dev/LICENSE). The original client review used these revisions on November 26, 2026.

- Music Assistant server development revision 3f38952f01e670c1fa31874055dcff2ec4367a87, Apache-2.0: https://github.com/music-assistant/server/tree/3f38952f01e670c1fa31874055dcff2ec4367a87
- Music Assistant models revision c522d3e970588a4b1b8a06f5f2fb41260f8dd961: https://github.com/music-assistant/models/tree/c522d3e970588a4b1b8a06f5f2fb41260f8dd961
- Public API guide: https://www.music-assistant.io/api/
- Home Assistant Music Assistant integration: https://www.home-assistant.io/integrations/music_assistant/

Relevant inspected source includes webserver/controller.py, webserver/api_docs.py, players/base.py, player_queues/controller.py, music/controller.py and music/media/tracks.py under music_assistant/controllers, and the user and player models. The app interrogates the actual connected server because the development source and documentation can differ from an installed release.

## Provider rights

An authenticated Music Assistant command is not legal clearance for every downstream provider. Spotify's developer policy restricts integration with streams or content from other services and single-source simultaneous listening. Apple MusicKit's terms require its authorized player path and restrict download, redistribution and synchronization. The connector does not introduce a bypass or promise these uses are permitted.

- Spotify policy: https://developer.spotify.com/policy
- Apple Developer Program License Agreement, MusicKit: https://developer.apple.com/support/terms/apple-developer-program-license-agreement/

Source-specific rights and entitlements still apply to playback. Cross-account sharing, offline copying and watch-party redistribution require separate authorization and provider support.

## Qualification and follow-on work

This source change includes Rust tests for request routing, selected-player commands, response minimization, schema incompatibility, bounds, account/server mismatch and error handling. Execution results must be attached to the exact compiled source through the existing qualification workflow. Source tests alone do not establish a device build or a live Music Assistant journey.

Release testing should include a real account-to-speaker session with consent from the speaker owner. The direct connector uses profile tokens and explicit queue refresh. The authenticated server view supplies its own live updates when embedded.

For synchronized audio, the candidate is Sendspin/sendspin-rs at 0db21ea08a341f21521fa28a6a88ba0c799df346, version 0.4.0, against Sendspin/spec at 2cfe19725e26087801985e1d47b31c437bb39099. The Rust repository remains labeled work in progress. Its declared MIT OR Apache-2.0 license, actual license files, protocol compatibility and physical timing must be checked before import. The current protocol's classical Noise channel does not establish Bluefin's post-quantum profile.

Independent peer-storage grants, global deduplication and cross-platform watch parties remain separate work. A storage grant must never authorize media search or playback, and one peer's invitation must never delegate another peer's resources without that owner's authority.
