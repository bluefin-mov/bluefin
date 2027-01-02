"""Resolve Assist requests against only the account's visible Bluefin library."""

import unicodedata
from dataclasses import dataclass
from uuid import UUID

from homeassistant.components.media_player import (
    BrowseMedia,
    MediaClass,
    MediaType,
    SearchMediaQuery,
)

from .api import Client, Player, Unavailable


@dataclass(frozen=True)
class Kind:
    category: MediaClass
    content: MediaType
    transport: str


KINDS = {
    "Audio": Kind(MediaClass.TRACK, MediaType.MUSIC, "Audio"),
    "MusicAlbum": Kind(MediaClass.ALBUM, MediaType.ALBUM, "Audio"),
    "MusicArtist": Kind(MediaClass.ARTIST, MediaType.ARTIST, "Audio"),
    "Playlist": Kind(MediaClass.PLAYLIST, MediaType.PLAYLIST, ""),
    "AudioBook": Kind(MediaClass.TRACK, MediaType.MUSIC, "Audio"),
    "Movie": Kind(MediaClass.MOVIE, MediaType.MOVIE, "Video"),
    "Series": Kind(MediaClass.TV_SHOW, MediaType.TVSHOW, "Video"),
    "Episode": Kind(MediaClass.EPISODE, MediaType.EPISODE, "Video"),
    "MusicVideo": Kind(MediaClass.VIDEO, MediaType.VIDEO, "Video"),
    "Video": Kind(MediaClass.VIDEO, MediaType.VIDEO, "Video"),
    "Recording": Kind(MediaClass.VIDEO, MediaType.VIDEO, "Video"),
    "TvChannel": Kind(MediaClass.CHANNEL, MediaType.CHANNEL, "Video"),
}
LIMIT = 50


def normalize(value: str) -> str:
    return " ".join(unicodedata.normalize("NFKC", value).casefold().split())


def select_types(query: SearchMediaQuery, player: Player) -> list[str]:
    if query.media_content_id:
        return []  # No foreign content roots.
    types = []
    for name, kind in KINDS.items():
        if kind.transport and player.formats and kind.transport not in player.formats:
            continue
        classes = {kind.category}
        if kind.transport == "Audio":
            classes.add(MediaClass.MUSIC)
        if kind.transport == "Video":
            classes.add(MediaClass.VIDEO)
        if query.media_filter_classes and classes.isdisjoint(
            query.media_filter_classes
        ):
            continue
        if query.media_content_type and query.media_content_type not in {
            "all",
            name.casefold(),
            kind.content,
            *classes,
        }:
            continue
        if name == "TvChannel" and (
            query.media_content_type not in {"channel", "tvchannel"}
            and MediaClass.CHANNEL not in (query.media_filter_classes or ())
        ):
            # Live TV permissions are independent. Never require them for a
            # normal media search or mix a live feed into a video request.
            continue
        types.append(name)
    return types


async def search(
    client: Client, player: Player, query: SearchMediaQuery
) -> list[BrowseMedia]:
    """Assist automatically plays the first result. Never guess between tied matches."""
    types = select_types(query, player)
    phrase = " ".join(query.search_query.split())
    if not types or not phrase or len(phrase) > 240 or "://" in phrase:
        return []
    channel = types == ["TvChannel"]
    # Preserve the original title and try the artist-qualified form only
    # when the whole phrase did not resolve (e.g. a title containing "by").
    words = phrase.split()
    by = next(
        (i for i in range(len(words) - 2, 0, -1) if words[i].casefold() == "by"), None
    )
    attempts = [(phrase, "")]
    if by and not channel:
        attempts.append((" ".join(words[:by]), " ".join(words[by + 1 :])))
    for title, artist in attempts:
        params = {
            "userId": client.config["user_id"],
            "searchTerm": title,
            "limit": str(LIMIT),
        }
        if not channel:
            params.update(recursive="true", includeItemTypes=",".join(types))
        response = await client.request(
            "/LiveTv/Channels" if channel else "/Items", params=params
        )
        if not isinstance(response, dict) or not isinstance(
            rows := response.get("Items"), list
        ):
            raise Unavailable
        total = response.get("TotalRecordCount", len(rows))
        if (
            type(total) is not int
            or total != len(rows)
            or len(rows) > LIMIT
            or ("TotalRecordCount" not in response and len(rows) == LIMIT)
        ):
            return []
        matches = {}
        for row in rows:
            if not isinstance(row, dict):
                raise Unavailable
            name = row.get("Name")
            kind = "TvChannel" if channel else row.get("Type")
            if (
                kind not in types
                or not isinstance(name, str)
                or normalize(name) != normalize(title)
            ):
                continue
            if (
                row.get("IsVirtualItem")
                or row.get("LocationType") == "Virtual"
                or row.get("PlayAccess") == "None"
            ):
                continue
            if not isinstance(item := row.get("Id"), str):
                continue
            try:
                media_id = UUID(item).hex
            except ValueError:
                continue
            artists = row.get("Artists") or []
            if not isinstance(artists, list):
                continue
            credits = {
                normalize(x)
                for x in [*artists, row.get("AlbumArtist")]
                if isinstance(x, str)
            }
            if artist and normalize(artist) not in credits:
                continue
            result = KINDS[kind]
            matches[media_id] = BrowseMedia(
                title=name[:240],
                media_class=result.category,
                media_content_type=result.content,
                media_content_id=media_id,
                can_play=True,
                can_expand=False,
            )
        if matches:
            return list(matches.values()) if len(matches) == 1 else []
    return []
