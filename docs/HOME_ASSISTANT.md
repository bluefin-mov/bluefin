# Bluefin playback in Home Assistant

Install this optional custom integration to run Home Assistant automations when a Bluefin player starts, pauses, resumes or stops playback. Home Assistant connects directly to the Bluefin server. It needs no incoming webhook, cloud service or Music Assistant installation.

## Connect

1. With HACS installed, [open Bluefin in HACS](https://my.home-assistant.io/redirect/hacs_repository/?owner=bluefin-mov&repository=bluefin&category=integration). Choose the **main** branch for the custom integration. If HACS shows a release without the integration, select the default branch. To install manually, copy [custom_components/bluefin](../custom_components/bluefin) into the Home Assistant configuration directory, preserving the folder and translations. The manifest should be at `custom_components/bluefin/manifest.json`. Restart Home Assistant after installation.
2. Under **Settings → Devices & services → Add integration**, select [**Bluefin**](https://my.home-assistant.io/redirect/config_flow_start/?domain=bluefin). Enter the Bluefin server HTTPS URL, including any reverse proxy prefix. Home Assistant must trust the certificate and reach both the HTTP API and the WebSocket upgrade at `/socket`. Redirects are refused. Plain HTTP is allowed only on a literal loopback address.
3. Sign in with the Bluefin username and password used by your players. Choose a regular account with the minimum library permissions needed. This sign-in requires password authentication. A server API key, a passkey or a Home Assistant access token cannot be entered here.
4. Leave remote controls disabled for automations alone. Enable them during setup or under the integration's **Configure** option. Start playback on a client signed into that account. Check **Developer tools → States** for its `media_player` entity.

The integration identifies each account by server and user ID. Entering a different URL for the same account does not add a second entry. Only sessions whose primary user matches that account are included. Bluefin sessions can include compatible third-party clients. Player names and playback states are visible in Home Assistant and may enter its history. Use neutral device names where privacy matters. The component discards media titles, user names, device addresses and artwork from the session response.

The password is sent once at sign-in. Home Assistant retains a revocable user session token in its configuration. Protect the configuration directory and backups. The controls switch limits what this integration sends. The token itself has the account's permissions. To disconnect, remove the integration. If Bluefin was offline during removal, revoke the Home Assistant device session on the server. When prompted to reconnect, sign in with the original account.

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
python -m pip install pytest-homeassistant-custom-component==0.13.375 habluetooth==7.1.2
python -m pytest -o asyncio_mode=auto tests/home_assistant
```

The test fixture runs Home Assistant Core 2026.10.4 against a loopback HTTP and WebSocket server. Setting `BLUEFIN_TEST_BINARY` to the absolute path of a built `ferrofin-server` executable also runs a temporary Bluefin server against a synthetic player and media file. These tests require no household credentials or existing Home Assistant configuration.

Implementation references include Home Assistant's [config flows](https://developers.home-assistant.io/docs/config_entries_config_flow_handler/), [push updates](https://developers.home-assistant.io/docs/integration_fetching_data/) and [media player entities](https://developers.home-assistant.io/docs/core/entity/media-player/).
