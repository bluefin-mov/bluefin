"""Represent active Bluefin sessions with their advertised transport controls."""

from math import isfinite
from uuid import UUID

from homeassistant.components.media_player import (
    MediaPlayerEntity,
    MediaPlayerState,
    SearchMedia,
    SearchMediaQuery,
)
from homeassistant.components.media_player import MediaPlayerEntityFeature as Feature
from homeassistant.core import callback
from homeassistant.exceptions import HomeAssistantError
from homeassistant.helpers.update_coordinator import CoordinatorEntity

from . import Playback
from .api import InvalidAuth, Unavailable
from .library import KINDS, search

PARALLEL_UPDATES = 1


async def async_setup_entry(hass, entry, async_add_entities):
    coordinator: Playback = entry.runtime_data
    known = set()

    @callback
    def discover():
        if new := coordinator.data.keys() - known:
            known.update(new)
            async_add_entities(BluefinPlayer(coordinator, sid) for sid in new)

    entry.async_on_unload(coordinator.async_add_listener(discover))
    discover()


class BluefinPlayer(CoordinatorEntity[Playback], MediaPlayerEntity):
    """Keep media titles and raw IDs out of entity state and history."""

    def __init__(self, coordinator: Playback, sid: str):
        super().__init__(coordinator)
        self.sid = sid
        self._attr_name = f"Bluefin {coordinator.data[sid].name}"
        self._attr_unique_id = coordinator.player_id(sid)

    @property
    def extra_state_attributes(self):
        return {
            "player_id": self._attr_unique_id,
            "voice_ready": bool(self.supported_features & Feature.SEARCH_MEDIA),
        }

    @property
    def media_content_type(self):
        player = self.coordinator.data.get(self.sid)
        kind = KINDS.get(player.kind) if player else None
        return kind.content if kind else None

    @property
    def is_volume_muted(self):
        player = self.coordinator.data.get(self.sid)
        return player.muted if player and player.can_mute else None

    @property
    def available(self):
        return super().available and self.sid in self.coordinator.data

    @property
    def state(self):
        player = self.coordinator.data.get(self.sid)
        if not player or not player.item:
            return MediaPlayerState.IDLE
        return MediaPlayerState.PAUSED if player.paused else MediaPlayerState.PLAYING

    @property
    def supported_features(self):
        player = self.coordinator.data.get(self.sid)
        if not (
            self.available
            and self.coordinator.entry.options["controls"]
            and player.remote
        ):
            return Feature(0)
        features = Feature.PLAY_MEDIA
        if self.coordinator.entry.options.get("search", False):
            features |= Feature.SEARCH_MEDIA
        if player.can_mute and player.muted is not None:
            features |= Feature.VOLUME_MUTE
        if player.item:
            features |= (
                Feature.PAUSE
                | Feature.PLAY
                | Feature.STOP
                | Feature.NEXT_TRACK
                | Feature.PREVIOUS_TRACK
            )
            if player.seekable:
                features |= Feature.SEEK
        return features

    async def _send(self, feature, command="", **params):
        if not self.supported_features & feature:
            raise HomeAssistantError("Bluefin player cannot perform this action")
        try:
            # A session ID can survive an account change on a shared TV.
            # Check its current owner and the advertised capabilities again.
            current = (await self.coordinator.client.snapshot()).get(self.sid)
            if (
                not current
                or not current.remote
                or not self.supported_features & feature
            ):
                raise HomeAssistantError("Bluefin player is no longer available")
            if feature == Feature.VOLUME_MUTE and (
                not current.can_mute or current.muted is None
            ):
                raise HomeAssistantError("Bluefin player cannot report mute state")
            if (
                feature not in (Feature.PLAY_MEDIA, Feature.VOLUME_MUTE)
                and current.item != self.coordinator.data[self.sid].item
            ):
                raise HomeAssistantError("Playback changed. Try the command again.")
            if feature == Feature.SEEK and not current.seekable:
                raise HomeAssistantError("Bluefin player cannot seek")
            route = "Command" if feature == Feature.VOLUME_MUTE else "Playing"
            await self.coordinator.client.request(
                f"/Sessions/{self.sid}/{route}{command}", post=True, params=params
            )
        except InvalidAuth:
            self.coordinator.entry.async_start_reauth(self.hass)
            raise HomeAssistantError("Bluefin sign-in required") from None
        except Unavailable:
            raise HomeAssistantError("Bluefin command could not be confirmed") from None

    async def async_media_play(self):
        await self._send(Feature.PLAY, "/Unpause")

    async def async_media_pause(self):
        await self._send(Feature.PAUSE, "/Pause")

    async def async_media_stop(self):
        await self._send(Feature.STOP, "/Stop")

    async def async_media_next_track(self):
        await self._send(Feature.NEXT_TRACK, "/NextTrack")

    async def async_media_previous_track(self):
        await self._send(Feature.PREVIOUS_TRACK, "/PreviousTrack")

    async def async_media_seek(self, position):
        if not isfinite(position) or not 0 <= position <= 922337203685:
            raise HomeAssistantError("Invalid Bluefin seek position")
        await self._send(
            Feature.SEEK, "/Seek", seekPositionTicks=str(round(position * 10_000_000))
        )

    async def async_mute_volume(self, mute: bool):
        await self._send(Feature.VOLUME_MUTE, "/Mute" if mute else "/Unmute")

    async def async_search_media(self, query: SearchMediaQuery) -> SearchMedia:
        if not self.supported_features & Feature.SEARCH_MEDIA:
            raise HomeAssistantError(
                "Enable Bluefin controls and library search for this player"
            )
        try:
            matches = await search(
                self.coordinator.client, self.coordinator.data[self.sid], query
            )
        except InvalidAuth:
            self.coordinator.entry.async_start_reauth(self.hass)
            raise HomeAssistantError("Bluefin sign-in required") from None
        except Unavailable:
            raise HomeAssistantError("Bluefin search is unavailable") from None
        return SearchMedia(result=matches)

    async def async_play_media(self, media_type, media_id, **kwargs):
        try:
            item = UUID(media_id).hex
        except (ValueError, AttributeError):
            matches = await self.async_search_media(
                SearchMediaQuery(search_query=media_id, media_content_type=media_type)
            )
            if not matches.result:
                raise HomeAssistantError(
                    "No unique Bluefin match. Include the artist or narrow the media type."
                ) from None
            item = matches.result[0].media_content_id
        await self._send(Feature.PLAY_MEDIA, playCommand="PlayNow", itemIds=item)
