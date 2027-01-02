"""Optional end-to-end test with a disposable Bluefin server and synthetic player."""

import asyncio
import os
from uuid import uuid4

import aiohttp
import pytest
from homeassistant.components.media_player.intent import async_setup_intents
from homeassistant.core import callback
from homeassistant.helpers import intent

from custom_components.bluefin.api import DOMAIN


@pytest.mark.skipif(
    not os.getenv("BLUEFIN_TEST_BINARY"), reason="needs built Bluefin server"
)
@pytest.mark.usefixtures("enable_custom_integrations", "socket_enabled")
async def test_real_server(hass, tmp_path, unused_tcp_port):
    password = uuid4().hex
    data = tmp_path / "data"
    config = data / "config"
    config.mkdir(parents=True)
    (config / "network.xml").write_text(
        "<NetworkConfiguration><AutoDiscovery>false</AutoDiscovery></NetworkConfiguration>"
    )
    media = tmp_path / "media"
    media.mkdir()
    (media / "Example (2000).mkv").write_bytes(bytes(1024))
    url = f"http://127.0.0.1:{unused_tcp_port}"
    process = await asyncio.create_subprocess_exec(
        os.environ["BLUEFIN_TEST_BINARY"],
        "--bind",
        "127.0.0.1",
        "--port",
        str(unused_tcp_port),
        "--data-dir",
        str(data),
        cwd=tmp_path,
        env={
            "PATH": os.environ["PATH"],
            "HOME": str(tmp_path),
            "FERROFIN_ADMIN_PASSWORD": password,
        },
        stdout=asyncio.subprocess.DEVNULL,
        stderr=asyncio.subprocess.DEVNULL,
    )
    try:
        async with (
            aiohttp.ClientSession(base_url=url, raise_for_status=True) as http,
            asyncio.timeout(60),
        ):
            while True:
                assert process.returncode is None
                try:
                    async with http.get("/System/Info/Public") as r:
                        if (await r.json()).get("Id"):
                            break
                except aiohttp.ClientError:
                    pass
                await asyncio.sleep(0.2)
            auth = 'MediaBrowser Client="Test", Device="Screen", DeviceId="test", Version="1"'
            async with http.post(
                "/Users/AuthenticateByName",
                headers={"Authorization": auth},
                json={"Username": "admin", "Pw": password},
            ) as r:
                token = (await r.json())["AccessToken"]
            http.headers["Authorization"] = f'{auth}, Token="{token}"'
            await http.post(
                "/Library/VirtualFolders",
                params={
                    "name": "Movies",
                    "collectionType": "movies",
                    "paths": str(media),
                    "refreshLibrary": "false",
                },
                json={
                    "LibraryOptions": {
                        "TypeOptions": [
                            {
                                "Type": "Movie",
                                "MetadataFetchers": [],
                                "ImageFetchers": [],
                            }
                        ]
                    }
                },
            )
            await http.post("/Library/Refresh")
            while True:
                async with http.get(
                    "/Items?recursive=true&includeItemTypes=Movie"
                ) as r:
                    if items := (await r.json())["Items"]:
                        break
                await asyncio.sleep(0.25)
            async with http.ws_connect("/socket") as ws:
                await http.post(
                    "/Sessions/Capabilities?supportsMediaControl=true&playableMediaTypes=Video&supportedCommands=Mute,Unmute"
                )
                flow = await hass.config_entries.flow.async_init(
                    DOMAIN, context={"source": "user"}
                )
                result = await hass.config_entries.flow.async_configure(
                    flow["flow_id"],
                    {
                        "url": url,
                        "username": "admin",
                        "password": password,
                        "controls": True,
                        "search": True,
                        "commercials": True,
                    },
                )
                await hass.async_block_till_done()
                entry = result["result"]
                events = asyncio.Queue()

                @callback
                def record(e):
                    events.put_nowait(e.data["action"])

                hass.bus.async_listen("bluefin_playback", record)
                await asyncio.sleep(0.5)
                assert hass.states.get("media_player.bluefin_screen").state == "idle"
                await async_setup_intents(hass)
                await intent.async_handle(
                    hass,
                    "conversation",
                    "HassMediaSearchAndPlay",
                    {
                        "name": {"value": "Bluefin Screen"},
                        "search_query": {"value": items[0]["Name"]},
                        "media_class": {"value": "movie"},
                    },
                )
                while (frame := await ws.receive_json())["MessageType"] != "Play":
                    pass
                assert frame["Data"]["PlayCommand"] == "PlayNow"
                assert frame["Data"]["ItemIds"] == [items[0]["Id"]]
                # The voice blueprint uses the action directly for a room that
                # may have needed waking before the search could run.
                await hass.services.async_call(
                    "media_player",
                    "play_media",
                    {
                        "entity_id": "media_player.bluefin_screen",
                        "media_content_id": items[0]["Name"],
                        "media_content_type": "all",
                    },
                    blocking=True,
                )
                while (frame := await ws.receive_json())["MessageType"] != "Play":
                    pass
                assert frame["Data"]["ItemIds"] == [items[0]["Id"]]
                body = {"ItemId": items[0]["Id"]}
                await http.post("/Sessions/Playing", json=body)
                assert await asyncio.wait_for(events.get(), 5) == "started"
                await intent.async_handle(
                    hass,
                    "conversation",
                    "HassMediaPause",
                    {"name": {"value": "Bluefin Screen"}},
                )
                while (frame := await ws.receive_json())["MessageType"] != "Playstate":
                    pass
                assert frame["Data"]["Command"] == "Pause"
                for mute in [True, False]:
                    await hass.services.async_call(
                        "media_player",
                        "volume_mute",
                        {
                            "entity_id": "media_player.bluefin_screen",
                            "is_volume_muted": mute,
                        },
                        blocking=True,
                    )
                    while (frame := await ws.receive_json())[
                        "MessageType"
                    ] != "GeneralCommand":
                        pass
                    assert frame["Data"]["Name"] == ("Mute" if mute else "Unmute")
                await http.post(
                    "/Sessions/Playing/Progress", json={**body, "IsPaused": True}
                )
                assert await asyncio.wait_for(events.get(), 5) == "paused"
                await intent.async_handle(
                    hass,
                    "conversation",
                    "HassMediaUnpause",
                    {"name": {"value": "Bluefin Screen"}},
                )
                while (frame := await ws.receive_json())["MessageType"] != "Playstate":
                    pass
                assert frame["Data"]["Command"] == "Unpause"
                await http.post("/Sessions/Playing/Stopped", json=body)
                assert await asyncio.wait_for(events.get(), 5) == "stopped"
                await hass.config_entries.async_remove(entry.entry_id)
    finally:
        if process.returncode is None:
            process.kill()
        await process.wait()
