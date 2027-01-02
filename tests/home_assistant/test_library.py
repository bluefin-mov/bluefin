"""Bluefin Assist should never fall back to another user, endpoint or edition."""

from uuid import uuid4

import pytest
from homeassistant.components.media_player import MediaClass, SearchMediaQuery

from custom_components.bluefin.api import Unavailable, players
from custom_components.bluefin.binary_sensor import intervals
from custom_components.bluefin.library import search


class Library:
    def __init__(self, rows, formats=("Audio", "Video")):
        self.config = {
            "user_id": "signed_in",
            "server_id": "home",
            "device_id": "assistant",
        }
        self.calls = []
        self.player = players(
            [
                {
                    "UserId": "signed_in",
                    "ServerId": "home",
                    "Id": "screen",
                    "PlayableMediaTypes": list(formats),
                    "SupportsRemoteControl": True,
                }
            ],
            self.config,
        )["screen"]
        self.rows = rows
        self.total = len(rows)

    async def request(self, path, params):
        assert params["userId"] == "signed_in"
        self.calls.append((path, params))
        return {"Items": self.rows, "TotalRecordCount": self.total}

    async def lookup(self, title, kind=None, **kwargs):
        return await search(
            self,
            self.player,
            SearchMediaQuery(search_query=title, media_content_type=kind, **kwargs),
        )


@pytest.mark.parametrize(
    ("bluefin", "kind"),
    [
        ("Audio", "track"),
        ("MusicAlbum", "album"),
        ("MusicArtist", "artist"),
        ("Playlist", "playlist"),
        ("Movie", "movie"),
        ("Series", "tvshow"),
        ("Episode", "episode"),
        ("TvChannel", "channel"),
        ("Recording", "recording"),
        ("AudioBook", "audiobook"),
        ("MusicVideo", "video"),
    ],
)
async def test_media(bluefin, kind):
    item = uuid4()
    client = Library([{"Id": str(item), "Type": bluefin, "Name": "Test Item"}])
    results = await client.lookup("test   ITEM", kind)
    assert [r.media_content_id for r in results] == [item.hex]
    path, query = client.calls[0]
    if kind == "channel":
        assert path == "/LiveTv/Channels"
    else:
        assert path == "/Items" and bluefin in query["includeItemTypes"].split(",")


async def test_specific_search():
    one = {"Id": uuid4().hex, "Type": "Audio", "Name": "Song", "Artists": ["An Artist"]}
    two = {**one, "Id": uuid4().hex, "Artists": ["Another"]}
    client = Library([one, two])
    assert not await client.lookup("Song")
    result = await client.lookup(
        "song by an artist", media_filter_classes=[MediaClass.TRACK]
    )
    assert result[0].media_content_id == one["Id"]
    assert not await client.lookup("song by someone else")
    assert not await client.lookup("Song", "movie")
    assert not await client.lookup("Song", "track", media_content_id="unrelated")
    assert not await client.lookup(
        "Song", "track", media_filter_classes=[MediaClass.MOVIE]
    )
    assert not await client.lookup("Song", "app")
    assert not await client.lookup("song by an artist", "channel")
    assert not await Library([one], ("Video",)).lookup("Song", "music")
    assert not await Library([{**one, "PlayAccess": "None"}]).lookup("Song")
    client.total = 300
    assert not await client.lookup("song by an artist")
    client.total = 2
    client.rows = None
    with pytest.raises(Unavailable):
        await client.lookup("Song")


def test_segments_match_item_type_and_valid_time_only():
    item = uuid4()
    row = {"ItemId": item.hex, "Type": "Commercial", "StartTicks": 10, "EndTicks": 12}
    assert intervals(
        {
            "Items": [
                row,
                {**row, "ItemId": uuid4().hex},
                {**row, "Type": "Intro"},
                {**row, "StartTicks": 12},
                {**row, "EndTicks": 1},
                {**row, "Type": True},
                {**row, "EndTicks": 10**16},
            ]
        },
        item,
    ) == ((10, 12),)
    with pytest.raises(Unavailable):
        intervals({"Items": [row] * 513}, item)
