"""Exercise the custom component against loopback HTTP and WebSocket fixtures."""

import asyncio
from uuid import uuid4

import pytest
from aiohttp import web
from aiohttp.test_utils import TestServer
from homeassistant.config_entries import ConfigEntryState
from homeassistant.core import callback
from homeassistant.exceptions import HomeAssistantError
from homeassistant.setup import async_setup_component

from custom_components.bluefin.api import Unavailable, players, server_url


@pytest.mark.parametrize(
    "url",
    [
        "http://example.org",
        "https://user@example.org",
        "https://example.org/?token=value",
        "https://example.org/#fragment",
    ],
)
def test_reject_url(url):
    with pytest.raises(ValueError):
        server_url(url)


def test_reject_path():
    with pytest.raises(Unavailable):
        players(
            [{"UserId": "u", "ServerId": "s", "Id": "../escape"}],
            {"user_id": "u", "server_id": "s", "device_id": "ha"},
        )


@pytest.mark.usefixtures("enable_custom_integrations", "socket_enabled")
@pytest.mark.parametrize("controls", [True, False])
async def test_playback(hass, controls, caplog):
    token, password = uuid4().hex, uuid4().hex
    commands, events = [], []
    sockets = asyncio.Queue()
    video = uuid4().hex
    marker_calls = []
    player = {
        "Id": "abc",
        "DeviceId": "target",
        "UserId": "u",
        "ServerId": "s",
        "DeviceName": "Screen",
        "SupportsRemoteControl": True,
    }
    rows = [player, {**player, "UserId": "another", "Id": "private"}]
    signouts = []

    async def handle(request):
        auth = request.headers.get("Authorization", "")
        if request.path == "/Users/AuthenticateByName":
            form = await request.json()
            if form["Pw"] != password:
                raise web.HTTPUnauthorized()
            return web.json_response(
                {"User": {"Id": "u"}, "ServerId": "s", "AccessToken": token}
            )
        assert f'Token="{token}"' in auth
        if request.path == "/MediaSegments/" + video:
            assert request.query.get("includeSegmentTypes") == "Commercial"
            marker_calls.append(True)
            return web.json_response(
                {
                    "Items": [
                        {
                            "Type": "Commercial",
                            "ItemId": video,
                            "StartTicks": 10000000,
                            "EndTicks": 30000000,
                        }
                    ]
                }
            )
        if request.path == "/Sessions":
            return web.json_response(rows)
        if request.path == "/socket":
            ws = web.WebSocketResponse()
            await ws.prepare(request)
            assert (await ws.receive_json())["MessageType"] == "SessionsStart"
            await ws.send_json({"MessageType": "ForceKeepAlive"})
            assert (await ws.receive_json())["MessageType"] == "KeepAlive"
            sockets.put_nowait(ws)
            async for _ in ws:
                pass
            return ws
        assert request.method == "POST"
        if request.path == "/Sessions/Logout":
            signouts.append(True)
        else:
            commands.append((request.path, dict(request.query)))
        return web.Response(status=204)

    @callback
    def event(e):
        events.append(dict(e.data))

    hass.bus.async_listen("bluefin_playback", event)
    triggered = asyncio.Event()

    @callback
    def automation_result(event):
        triggered.set()

    hass.bus.async_listen("playback_automation_ran", automation_result)
    assert await async_setup_component(
        hass,
        "automation",
        {
            "automation": [
                {
                    "alias": "Playback test",
                    "triggers": [
                        {
                            "trigger": "event",
                            "event_type": "bluefin_playback",
                            "event_data": {"action": "paused"},
                        }
                    ],
                    "actions": [{"event": "playback_automation_ran"}],
                }
            ]
        },
    )
    app = web.Application()
    app.router.add_route("*", "/{path:.*}", handle)
    async with TestServer(app) as server:
        form = {
            "username": "viewer",
            "password": password,
            "url": str(server.make_url("/")),
            "controls": controls,
            "commercials": controls,
        }

        async def configure(data):
            result = await hass.config_entries.flow.async_init(
                "bluefin", context={"source": "user"}
            )
            return await hass.config_entries.flow.async_configure(
                result["flow_id"], data
            )

        assert (await configure({**form, "password": "wrong"}))["errors"][
            "base"
        ] == "invalid_auth"
        result = await configure(form)
        entry = result["result"]
        await hass.async_block_till_done()
        assert entry.state is ConfigEntryState.LOADED
        assert "password" not in entry.data and "username" not in entry.data
        socket = await asyncio.wait_for(sockets.get(), 4)
        assert (await configure(form))["reason"] == "already_configured"
        assert len(signouts) == 1
        assert len(hass.states.async_all("media_player")) == 1
        entity = "media_player.bluefin_screen"
        assert hass.states.get(entity).state == "idle"

        async def send(action):
            await socket.send_json({"MessageType": "Sessions", "Data": rows})
            for _ in range(100):
                if events and events[-1]["action"] == action:
                    break
                await asyncio.sleep(0.01)
            assert events[-1]["action"] == action

        player["NowPlayingItem"] = {
            "Id": video,
            "Type": "Movie",
            "Name": "Private title",
        }
        player["PlayState"] = {"CanSeek": True, "PositionTicks": 9999999}
        await send("started")
        await send("started")
        state = hass.states.get(entity)
        assert state.state == "playing"
        assert bool(state.attributes["supported_features"]) == controls
        assert "Private title" not in str(state)
        if controls:

            async def command(service, **data):
                await hass.services.async_call(
                    "media_player",
                    service,
                    {"entity_id": entity, **data},
                    blocking=True,
                )

            with pytest.raises(HomeAssistantError):
                await command(
                    "play_media",
                    media_content_type="track",
                    media_content_id="Private title",
                )
            player["UserId"] = "different"
            with pytest.raises(HomeAssistantError):
                await command("media_pause")
            player["UserId"] = "u"
            await command("media_pause")
            await command("media_seek", seek_position=1.25)
            assert commands == [
                ("/Sessions/abc/Playing/Pause", {}),
                ("/Sessions/abc/Playing/Seek", {"seekPositionTicks": "12500000"}),
            ]
            marker = "binary_sensor.bluefin_screen_commercial_break"
            for ticks, expected in [
                (9999999, "off"),
                (10000000, "on"),
                (29999999, "on"),
                (30000000, "off"),
                (15000000, "on"),
            ]:
                player["PlayState"]["PositionTicks"] = ticks
                await send("started")
                for _ in range(100):
                    if hass.states.is_state(marker, expected):
                        break
                    await asyncio.sleep(0.01)
                assert hass.states.get(marker).state == expected
            assert marker_calls == [True]
        else:
            assert not marker_calls and not hass.states.async_all("binary_sensor")
        player["PlayState"]["IsPaused"] = True
        await send("paused")
        await asyncio.wait_for(triggered.wait(), 2)
        assert hass.states.get(entity).state == "paused"
        player["PlayState"]["IsPaused"] = False
        await send("resumed")
        player.pop("NowPlayingItem")
        await send("stopped")
        if controls:
            assert hass.states.is_state(marker, "off")
        assert events == [
            {"action": a, "player_id": state.attributes["player_id"]}
            for a in ("started", "paused", "resumed", "stopped")
        ]
        # Do not replay changes that happened during an outage.
        await socket.close()
        player["NowPlayingItem"] = {"Id": "another"}
        socket = await asyncio.wait_for(sockets.get(), 4)
        assert hass.states.get(entity).state == "playing"
        assert len(events) == 4
        options = await hass.config_entries.options.async_init(entry.entry_id)
        await hass.config_entries.options.async_configure(
            options["flow_id"], {"controls": not controls}
        )
        await hass.async_block_till_done()
        assert socket.closed
        socket = await asyncio.wait_for(sockets.get(), 4)
        assert (
            bool(hass.states.get(entity).attributes["supported_features"]) != controls
        )
        renewal = await hass.config_entries.flow.async_init(
            "bluefin",
            context={"source": "reauth", "entry_id": entry.entry_id},
            data=entry.data,
        )
        new_result = await hass.config_entries.flow.async_configure(
            renewal["flow_id"], {"username": "viewer", "password": password}
        )
        assert new_result["reason"] == "reauth_successful"
        await hass.async_block_till_done()
        assert socket.closed
        socket = await asyncio.wait_for(sockets.get(), 4)
        assert len(events) == 4
        assert token not in caplog.text and password not in caplog.text
        await hass.config_entries.async_remove(entry.entry_id)
        await hass.async_block_till_done()
        assert socket.closed and len(signouts) == 2
