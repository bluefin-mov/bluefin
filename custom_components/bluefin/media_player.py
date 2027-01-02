"""Represent active Bluefin sessions with their advertised transport controls."""

from math import isfinite
from uuid import UUID

from homeassistant.components.media_player import (
    MediaPlayerEntity,
    MediaPlayerState,
)
from homeassistant.components.media_player import MediaPlayerEntityFeature as Feature
from homeassistant.core import callback
from homeassistant.exceptions import HomeAssistantError
from homeassistant.helpers.update_coordinator import CoordinatorEntity

from . import Playback
from .api import InvalidAuth, Unavailable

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
    """Expose no media titles, account names, server addresses or raw IDs."""

    def __init__(self, coordinator: Playback, sid: str):
        super().__init__(coordinator)
        self.sid = sid
        self._attr_name = f"Bluefin {coordinator.data[sid].name}"
        self._attr_unique_id = coordinator.player_id(sid)
        self._attr_extra_state_attributes = {"player_id": self._attr_unique_id}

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
            await self.coordinator.client.request(
                f"/Sessions/{self.sid}/Playing{command}", post=True, params=params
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

    async def async_play_media(self, media_type, media_id, **kwargs):
        try:
            item = UUID(media_id)
        except (ValueError, AttributeError):
            raise HomeAssistantError("Use a Bluefin library item UUID") from None
        await self._send(Feature.PLAY_MEDIA, playCommand="PlayNow", itemIds=item.hex)
