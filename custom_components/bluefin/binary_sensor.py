"""A commercial break requires a marked interval on this exact media timeline."""

import asyncio
from uuid import UUID

from homeassistant.components.binary_sensor import BinarySensorEntity
from homeassistant.core import callback
from homeassistant.helpers.update_coordinator import CoordinatorEntity

from . import Playback
from .api import InvalidAuth, Unavailable

MAX_SEGMENTS = 512
TICKS_PER_SECOND = 10_000_000


def intervals(payload, item: UUID) -> tuple[tuple[int, int], ...]:
    if (
        not isinstance(payload, dict)
        or not isinstance(rows := payload.get("Items"), list)
        or len(rows) > MAX_SEGMENTS
    ):
        raise Unavailable
    result = []
    for row in rows:
        if (
            not isinstance(row, dict)
            or row.get("Type") not in ("Commercial", 1)
            or type(row.get("Type")) not in (str, int)
        ):
            continue
        try:
            if UUID(row.get("ItemId")) != item:
                continue
        except (ValueError, TypeError, AttributeError):
            continue
        start, end = row.get("StartTicks"), row.get("EndTicks")
        if (
            type(start) is int
            and type(end) is int
            and 0 <= start < end < 2**63
            and end - start <= 15 * 60 * TICKS_PER_SECOND
        ):
            result.append((start, end))
    return tuple(result)


async def async_setup_entry(hass, entry, async_add_entities):
    if not entry.options.get("commercials", False):
        return
    coordinator: Playback = entry.runtime_data
    known = set()

    @callback
    def discover():
        if new := coordinator.data.keys() - known:
            known.update(new)
            async_add_entities(CommercialBreak(coordinator, sid) for sid in new)

    entry.async_on_unload(coordinator.async_add_listener(discover))
    discover()


class CommercialBreak(CoordinatorEntity[Playback], BinarySensorEntity):
    """Use reported positions, never elapsed wall time or the loudness of the audio."""

    _attr_icon = "mdi:television-pause"

    def __init__(self, coordinator: Playback, sid: str):
        super().__init__(coordinator)
        self.sid = sid
        self._attr_unique_id = coordinator.player_id(sid) + "_commercial"
        self._attr_name = f"Bluefin {coordinator.data[sid].name} commercial break"
        self._item = None
        self._ranges = ()
        self._pending = None
        self._next = 0

    @property
    def available(self):
        return super().available and self.sid in self.coordinator.data

    @property
    def is_on(self):
        player = self.coordinator.data.get(self.sid)
        if not player or not player.item:
            return False
        if player.position is None or not self._ranges:
            return None
        return any(start <= player.position < end for start, end in self._ranges)

    async def async_added_to_hass(self):
        await super().async_added_to_hass()
        self.async_on_remove(self._cancel)
        self._sync()

    @callback
    def _cancel(self):
        if self._pending:
            self._pending.cancel()
            self._pending = None
        self._ranges = ()
        self._item = None
        self._next = 0

    @callback
    def _handle_coordinator_update(self):
        self._sync()
        super()._handle_coordinator_update()

    @callback
    def _sync(self):
        player = self.coordinator.data.get(self.sid)
        if (
            not self.available
            or not player
            or not player.item
            or player.kind in {"Audio", "AudioBook"}
        ):
            self._cancel()
            return
        if self._item != player.item:
            self._cancel()
            self._item = player.item
        if (
            self._pending
            or player.position is None
            or self.hass.loop.time() < self._next
        ):
            return
        try:
            item = UUID(player.item)
        except ValueError:
            return
        self._pending = self.coordinator.entry.async_create_background_task(
            self.hass,
            self._fetch(
                item, player.kind in {"TvChannel", "LiveTvChannel", "Recording"}
            ),
            "Bluefin commercial markers",
        )

    async def _fetch(self, item, live):
        try:
            async with self.coordinator.segment_slots:
                result = await self.coordinator.client.request(
                    f"/MediaSegments/{item.hex}",
                    params={"includeSegmentTypes": "Commercial"},
                )
                markers = intervals(result, item)
            delay = 30 if live else float("inf")
        except (Unavailable, InvalidAuth):
            delay = 60
            markers = ()
        if self._pending is not asyncio.current_task():
            return
        self._next = self.hass.loop.time() + delay
        self._pending = None
        self._ranges = markers
        self.async_write_ha_state()
