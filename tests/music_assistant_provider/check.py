"""Exercise Music Assistant 2.11.3's Jellyfin transport on a disposable Bluefin server."""

import argparse
import asyncio
import os
from pathlib import Path
import secrets
import socket
import subprocess
import tempfile

from aiohttp import ClientConnectorError, ClientSession, ClientTimeout
from aiojellyfin import Connection, ItemFields, authenticate_by_name
from aiojellyfin.session import SessionConfiguration

# Correspond to music_assistant/providers/jellyfin/const.py in Music Assistant 2.11.3.
METADATA = [ItemFields.Overview, ItemFields.ProviderIds, ItemFields.SortName]
TRACK = [ItemFields.ProviderIds, ItemFields.CanDownload, ItemFields.SortName,
         ItemFields.MediaSources, ItemFields.MediaStreams]


async def request(client, method, path, body=None, **params):
    config = client._session_config
    headers = {"Authorization": config.authentication_header(client._access_token)}
    async with config.session.request(
        method, client.base_url + path, headers=headers, json=body, params=params
    ) as response:
        response.raise_for_status()
        return await response.json() if await response.read() else None


async def seed(admin, folder, password):
    await request(admin, "POST", "/Library/VirtualFolders", {
        "LibraryOptions": {
            "PathInfos": [{"Path": str(folder)}],
            "EnableRealtimeMonitor": False,
            "TypeOptions": [
                {"Type": kind, "MetadataFetchers": [], "ImageFetchers": []}
                for kind in ("MusicArtist", "MusicAlbum", "Audio")
            ],
        },
    }, name="Music", collectionType="music", refreshLibrary="false")
    await request(admin, "POST", "/Users/New", {"Name": "listener", "Password": password})
    tasks = await request(admin, "GET", "/ScheduledTasks")
    task = next(t for t in tasks if t["Key"] == "RefreshLibrary")
    before = task.get("LastExecutionResult")
    await request(admin, "POST", "/Library/Refresh")
    while True:
        await asyncio.sleep(0.2)
        task = await request(admin, "GET", "/ScheduledTasks/" + task["Id"])
        result = task.get("LastExecutionResult")
        if task["State"] == "Idle" and result and result != before:
            assert result["Status"] == "Completed", "Library scan failed"
            return


async def quick_connect(listener):
    # A second client requests a code. Only this disposable listener approves it.
    http = listener._session_config.session
    url = listener.base_url
    config = SessionConfiguration(http, url, "Music Assistant", "2.11.3", "test", "paired")
    headers = {"Authorization": config.authentication_header()}
    async with http.post(url + "/QuickConnect/Initiate", headers=headers) as response:
        assert response.status == 200
        challenge = await response.json()
    approver = listener._session_config.authentication_header(listener._access_token)
    async with http.post(
        url + "/QuickConnect/Authorize", params={"code": challenge["Code"]},
        headers={"Authorization": approver},
    ) as response:
        assert response.status == 200
    async with http.get(
        url + "/QuickConnect/Connect", params={"secret": challenge["Secret"]}, headers=headers,
    ) as response:
        assert response.status == 200 and (await response.json())["Authenticated"]
    async with http.post(
        url + "/Users/AuthenticateWithQuickConnect", json={"Secret": challenge["Secret"]},
        headers=headers,
    ) as response:
        assert response.status == 200
        result = await response.json()
    assert result["User"]["Id"] == listener._user_id
    print("PASS  Password login and Quick Connect with a non-admin account")
    return Connection(config, listener._user_id, result["AccessToken"])


async def verify(client, audio):
    folders = (await client.get_media_folders())["Items"]
    libraries = {item["CollectionType"]: item["Id"] for item in folders}

    async def one(query, fields):
        query = query.parent(libraries["music"]).enable_userdata().fields(*fields)
        item, = [i async for i in query.stream(100)]
        assert "ProviderIds" in item and "ImageTags" in item
        return item

    artist = await one(client.artists, METADATA)
    album = await one(client.albums, METADATA)
    track = await one(client.tracks, TRACK)
    assert artist["Name"] == "Fixture Artist" and album["Name"] == "Fixture Album"
    assert track["Name"] == "Fixture Song" and track["CanDownload"]
    assert track["MediaStreams"][0]["Codec"] == "flac"
    assert track["ArtistItems"][0]["Id"] == artist["Id"] and track["AlbumId"] == album["Id"]
    query = client.tracks.search_term("Fixture Song").limit(5).enable_userdata().fields(*TRACK)
    item_id = track["Id"]
    assert [i["Id"] for i in (await query.request())["Items"]] == [item_id]
    print("PASS  Music library, artist, album, track and search")

    # Music Assistant uses a static URL, with the session token in the query.
    # Avoid logging the URL, including on an unexpected HTTP status.
    config = client._session_config
    url = f"{client.base_url}/Audio/{item_id}/stream"
    params = {"static": "true", "apiKey": client._access_token}
    async with config.session.get(url, params=params, allow_redirects=False) as response:
        assert response.status == 200 and await response.read() == audio.read_bytes()
    async with config.session.get(
        url, params=params, headers={"Range": "bytes=8-31"}, allow_redirects=False
    ) as response:
        assert response.status == 206 and await response.read() == audio.read_bytes()[8:32]
    print("PASS  Original FLAC and byte range")

    user = client._user_id
    for method in ("POST", "DELETE"):
        await request(client, method, f"/Users/{user}/FavoriteItems/{item_id}")
        details = await client.get_track(item_id)
        assert details["UserData"]["IsFavorite"] == (method == "POST")
    # Seed an existing playlist. The upstream provider only edits existing lists.
    created = await request(client, "POST", "/Playlists", {
        "Name": "Fixture list", "IsPublic": False, "Ids": [item_id], "MediaType": "Audio",
    })
    query = client.playlists.parent(libraries["playlists"]).enable_userdata()
    playlist, = [i async for i in query.stream(100)]
    assert playlist["Id"] == created["Id"] and playlist.get("MediaType", "Audio") == "Audio"
    path = "/Playlists/" + playlist["Id"]
    assert (await request(client, "GET", f"{path}/Users/{user}"))["CanEdit"]
    entries = await request(client, "GET", path + "/Items", userId=user)
    entry = entries["Items"][0]["PlaylistItemId"]
    await request(client, "DELETE", path + "/Items", entryIds=entry)
    query = client.tracks.in_playlist(playlist["Id"]).enable_userdata().fields(*TRACK)
    assert not (await query.request())["Items"]
    await request(client, "POST", path + "/Items", ids=item_id, userId=user)
    assert [i["Id"] for i in (await query.request())["Items"]] == [item_id]
    print("PASS  Track favorite on/off and playlist read/remove/add")


async def check(server, root):
    folder = root / "music"
    audio = folder / "Fixture Artist" / "Fixture Album" / "01 - Fixture Song.flac"
    audio.parent.mkdir(parents=True)
    subprocess.run([
        "ffmpeg", "-v", "error", "-f", "lavfi", "-i", "anullsrc", "-t", "2",
        "-metadata", "artist=Fixture Artist", "-metadata", "album_artist=Fixture Artist",
        "-metadata", "album=Fixture Album", "-metadata", "title=Fixture Song",
        "-metadata", "track=1", str(audio),
    ], check=True)
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    url = f"http://127.0.0.1:{port}"
    password = secrets.token_hex(20)
    process = await asyncio.create_subprocess_exec(
        server, "--data-dir", str(root / "data"), "--bind", "127.0.0.1", "--port", str(port),
        env={"PATH": os.environ["PATH"], "HOME": str(root), "FERROFIN_ADMIN_PASSWORD": password},
        cwd=root, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
    )
    try:
        async with ClientSession(timeout=ClientTimeout(total=10)) as http:
            while process.returncode is None:
                try:
                    async with http.get(url + "/System/Info/Public") as response:
                        if response.status == 200:
                            break
                except ClientConnectorError:
                    pass
                await asyncio.sleep(0.1)
            else:
                raise RuntimeError("Bluefin exited before startup")
            config = SessionConfiguration(http, url, "Music Assistant", "2.11.3", "test", "test")
            admin = await authenticate_by_name(config, "admin", password)
            await seed(admin, folder, password)
            listener = await authenticate_by_name(config, "listener", password)
            await verify(await quick_connect(listener), audio)
    finally:
        if process.returncode is None:
            process.terminate()
            try:
                await asyncio.wait_for(process.wait(), 10)
            except TimeoutError:
                process.kill()
                await process.wait()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("server", type=Path, help="Path to the ferrofin-server executable")
    executable = parser.parse_args().server.resolve(strict=True)
    with tempfile.TemporaryDirectory() as tmp:
        asyncio.run(asyncio.wait_for(check(executable, Path(tmp)), 60))
