# Control Bluefin with Home Assistant

Use this optional custom integration for voice playback, room scenes, transport controls and commercial break sensors across Bluefin media. Home Assistant connects directly to the Bluefin server. It needs no incoming webhook, cloud service or Music Assistant installation.

## Connect

1. With HACS installed, [open Bluefin in HACS](https://my.home-assistant.io/redirect/hacs_repository/?owner=bluefin-mov&repository=bluefin&category=integration). Choose the **main** branch for the custom integration. If HACS shows a release without the integration, select the default branch. To install manually, copy [custom_components/bluefin](../custom_components/bluefin) into the Home Assistant configuration directory, preserving the folder and translations. The manifest should be at `custom_components/bluefin/manifest.json`. Restart Home Assistant after installation.
2. Under **Settings → Devices & services → Add integration**, select [**Bluefin**](https://my.home-assistant.io/redirect/config_flow_start/?domain=bluefin). Enter the Bluefin server HTTPS URL, including any reverse proxy prefix. Home Assistant must trust the certificate and reach both the HTTP API and the WebSocket upgrade at `/socket`. Redirects are refused. Plain HTTP is allowed only on a literal loopback address.
3. Sign in with the Bluefin username and password used by your players. Choose a regular account with the minimum library permissions needed. This sign-in requires password authentication. A server API key, a passkey or a Home Assistant access token cannot be entered here.
4. Leave remote controls disabled for automations alone. Enable them during setup or under the integration's **Configure** option. Start playback on a client signed into that account. Check **Developer tools → States** for its `media_player` entity.

The integration identifies each account by server and user ID. Entering a different URL for the same account does not add a second entry. Only sessions whose primary user matches that account are included. Bluefin sessions can include compatible third-party clients. Player names and playback states are visible in Home Assistant and may enter its history. Use neutral device names where privacy matters. The component discards media titles, user names, device addresses and artwork from the session response. Commercial monitoring uses playback positions in memory only when enabled.

The password is sent once at sign-in. Home Assistant retains a revocable user session token in its configuration. Protect the configuration directory and backups. The controls switch limits what this integration sends. The token itself has the account's permissions. To disconnect, remove the integration. If Bluefin was offline during removal, revoke the Home Assistant device session on the server. When prompted to reconnect, sign in with the original account.

## Set up one room

For example, say **“Play Test Song by Example Artist in the living room.”** Assist can wake the TV, switch inputs, request the matching item on a selected player and apply a scene when that player reports playback. **“Pause Bluefin Screen”** and **“Resume Bluefin Screen”** use the standard Assist controls. Substitute the name of your player. Your microphone, wake word and speech recognition come from the [Home Assistant voice pipeline](https://www.home-assistant.io/voice_control/).

1. Choose **Configure** on Bluefin. Enable **controls** and **library search** for voice playback. Both default to off. Under **Developer tools → States**, look for `voice_ready: true` on the target media player. Assign it to the correct area and [expose the intended players to Assist](https://www.home-assistant.io/voice_control/voice_remote_expose_devices/). Give each a distinct name.
2. [Import Play by voice](https://my.home-assistant.io/redirect/blueprint_import/?blueprint_url=https%3A%2F%2Fgithub.com%2Fbluefin-mov%2Fbluefin%2Fblob%2Fmain%2Fblueprints%2Fautomation%2Fbluefin%2Fvoice.yaml). Create one automation per room. Replace “living room” in the sentence, keep `{title}` and choose a single Bluefin player. Use a distinct sentence for each device. You can use “play the movie {title} in the den” with the movie filter, or “watch {title} on live TV in the den” with the channel filter. A sentence automation runs its configured actions for anyone able to invoke it. Limit access to trusted voice pipelines.
3. In **Wake devices and select inputs first** choose the room's power action, any required wait for power, HDMI input, picture preset and app launch. For [Apple TV](https://www.home-assistant.io/integrations/apple_tv/), use the paired remote's turn-on action and the Apple TV media player's **Select source** action with the exact Bluefin name in its source list. The automation waits up to 30 seconds for that one Bluefin player to accept commands. A wake action can run even if a title is missing.
4. [Import Room scenes](https://my.home-assistant.io/redirect/blueprint_import/?blueprint_url=https%3A%2F%2Fgithub.com%2Fbluefin-mov%2Fbluefin%2Fblob%2Fmain%2Fblueprints%2Fautomation%2Fbluefin%2Fplayback.yaml). Choose the same player. For **Playback started or resumed**, select a scene that dims the lights and closes the shades. For **Playback paused**, turn on a reading light. For **Playback stopped**, select a normal room scene. Start with a lamp before adding motorized covers. No devices are selected automatically.

The [voice](../blueprints/automation/bluefin/voice.yaml) and [scene](../blueprints/automation/bluefin/playback.yaml) blueprints are independent. The scene automation also works for a session that reports playback but cannot receive commands. It ignores initial connection and reconnection. An app launch or accepted Play request alone never changes a scene. Use the action editor's conditions to restrict scene actions by time or the player's `media_content_type`.

### Which players work

A client must explicitly advertise media control and maintain its Bluefin server socket to receive playback requests. A linked library, Bluefin Connect connection or open browser tab alone does not do that. If `voice_ready` stays false after enabling both options, check the client's remote control support. The integration cannot make a viewer-only client start a title. For those clients, use the TV integration for app launch and transport where supported. For independent audio playback, [add Bluefin as a library in Music Assistant](MUSIC_ASSISTANT_PROVIDER.md) and target the speaker in [Music Assistant's play action](https://www.home-assistant.io/actions/music_assistant.play_media/).

The [standard media search action](https://www.home-assistant.io/actions/media_player.search_media/) returns at most one unambiguous exact title after normalizing case, whitespace and Unicode. Add “by” and the artist for a song. Narrow a repeated title by media type. A truncated or ambiguous search never automatically picks a result. The account's server must expose the item, and its playback and Live TV permissions apply. Search covers songs, albums, artists, playlists, audiobooks, movies, series, episodes, music videos, videos and recordings. Choose **channel** explicitly to search live TV by channel name. It does not search guide descriptions or start arbitrary apps. Only signed-in server libraries are searched. Private playlists stored solely in a browser are not server playlists.

For a scripted title request with search enabled, replace the player and title in this example.

```yaml
action: media_player.play_media
target:
  entity_id: media_player.bluefin_screen
data:
  media_content_type: movie
  media_content_id: Example Movie
```

Voice transcripts, search queries, result titles and item IDs may appear in Assist or automation traces and server access logs. Player state and `bluefin_playback` events omit titles. Keep search disabled when an automation only needs playback state.

## Commercial muting

[Import Mute marked commercial breaks](https://my.home-assistant.io/redirect/blueprint_import/?blueprint_url=https%3A%2F%2Fgithub.com%2Fbluefin-mov%2Fbluefin%2Fblob%2Fmain%2Fblueprints%2Fautomation%2Fbluefin%2Fcommercials.yaml). Select the break sensor, the player being watched, and the device actually producing sound. These can be three separate entities. For instance, an Apple TV may report playback while an AV receiver owns volume. Choose the receiver as output. Verify its `is_volume_muted` attribute and [mute and unmute support](https://www.home-assistant.io/actions/media_player.volume_mute/). A device with only a mute toggle cannot safely report who muted it.

| Source | Break signal |
| --- | --- |
| Bluefin recording or stream with timed markers | Enable **commercial break sensors** under Configure and choose the matching player's sensor. Bluefin checks the exact item and the reported playback position against its Commercial segments. |
| Another app, tuner or DVR | Choose a trusted binary sensor that turns on and off for actual ads on that device. Set the optional input or app conditions to keep it scoped to the correct source. |
| No break information | Use the voice timer below. |

The [mute automation](../blueprints/automation/bluefin/commercials.yaml) checks that playback is running and the output is unmuted before taking action. It waits for the device to confirm mute. It releases the mute at break end, when the signal disappears, or on timeout (four minutes by default) while the same source and output remain available. A manual unmute ends the automation. A changed app, input, unavailable device or Home Assistant restart may leave the output muted for manual correction. Devices that do not report app or source changes cannot provide those checks. Use one muting automation per audio output.

The Bluefin sensor uses the server's `/MediaSegments` endpoint and current position reports. It can follow seeks. Timing depends on player reports. It reports unknown when there is no usable marker timeline. The server's optional [Intro Skipper extension](EXTENSIONS.md) can supply segments for analyzed media. A live broadcast may lack markers entirely. Even when a stream carries [HLS ad cues](https://docs.aws.amazon.com/medialive/latest/ug/sample-manifests-hls.html), this integration needs a source that converts them to playback-aligned markers or a break sensor. It never inspects another app's audio, video or network traffic.

### Timed fallback for unmarked TV

Create a dedicated **Timer** under **Settings → Devices & services → Helpers**. Select it in place of a sensor in the mute automation. [Import Timed commercial break by voice](https://my.home-assistant.io/redirect/blueprint_import/?blueprint_url=https%3A%2F%2Fgithub.com%2Fbluefin-mov%2Fbluefin%2Fblob%2Fmain%2Fblueprints%2Fautomation%2Fbluefin%2Fquiet.yaml), select that timer and choose a duration shorter than the safety timeout. Say **“Quiet the living room for commercials.”** The [voice timer](../blueprints/automation/bluefin/quiet.yaml) defaults to two minutes. Finishing or cancelling the timer ends the break. This also works without Bluefin when a player reports playback and a TV or receiver reports and controls mute.

## Trigger an automation

Listen for `bluefin_playback` under **Developer tools → Events**. The event contains an opaque `player_id` and an `action` of `started`, `paused`, `resumed` or `stopped`. The same player ID is an attribute of the media player. Copy it into the event data filter to target one player. This example dims a light for any connected player. Replace the light entity before enabling it.

```yaml
alias: Dim the lights when playback starts
triggers:
  - trigger: event
    event_type: bluefin_playback
    event_data:
      action: started
actions:
  - action: light.turn_on
    target:
      entity_id: light.cinema
    data:
      brightness_pct: 25
```

A different item counts as a new start. A player disappearing during playback counts as a stop. Repeated position reports do not trigger events. Initial connection and reconnection establish a baseline, so playback already underway will not retrigger the automation. Outages can hide transitions. A failed connection marks players unavailable and retries with increasing delays up to one minute. Home Assistant checks the authenticated session list once per minute while connected.

## Control a player

For a client that advertises remote control and has a live socket, target its media player with the standard play, pause, stop, previous and next actions. Play resumes the current item. Seek requires a seekable item. To start an item, use `media_player.play_media` with a Bluefin library item UUID as `media_content_id`. This replaces playback on that player. URLs and playlists of arbitrary IDs are refused. The client decides which requests it can honor. A successful command submission does not guarantee playback. Check the reported state before retrying.

For speakers managed by Music Assistant, use [Home Assistant's Music Assistant integration](https://www.home-assistant.io/integrations/music_assistant/) and [connect Bluefin to the same Music Assistant server](MUSIC_ASSISTANT_CONNECTION.md). This custom component does not create another Music Assistant instance or mirror its speakers.

## Verify in isolation

From the repository root, in a disposable Python 3.14 environment, run the following commands.

```sh
python -m pip install pytest-homeassistant-custom-component==0.13.375 habluetooth==7.1.2 hassil==3.12.1 gazetteer-matcher==1.1.0 home-assistant-intents==2026.10.6
python -m pytest -o asyncio_mode=auto tests/home_assistant
```

The test fixture runs Home Assistant Core 2026.10.4 against a loopback HTTP and WebSocket server. Setting `BLUEFIN_TEST_BINARY` to the absolute path of a built `ferrofin-server` executable also runs a temporary Bluefin server against a synthetic player and media file. These tests require no household credentials or existing Home Assistant configuration.

Implementation references include Home Assistant's [config flows](https://developers.home-assistant.io/docs/config_entries_config_flow_handler/), [push updates](https://developers.home-assistant.io/docs/integration_fetching_data/) and [media player entities](https://developers.home-assistant.io/docs/core/entity/media-player/).
