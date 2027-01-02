"""Bluefin playback in Home Assistant."""

import asyncio
import json
import logging
from uuid import UUID, uuid5

import aiohttp
from homeassistant.config_entries import ConfigEntry
from homeassistant.const import Platform
from homeassistant.core import HomeAssistant, callback
from homeassistant.exceptions import ConfigEntryAuthFailed, ConfigEntryNotReady
from homeassistant.helpers.aiohttp_client import (
    async_create_clientsession,
    async_get_clientsession,
)
from homeassistant.helpers.update_coordinator import DataUpdateCoordinator

from .api import DOMAIN, MAX_BYTES, Client, InvalidAuth, Player, Unavailable, players

PLATFORMS = [Platform.MEDIA_PLAYER, Platform.BINARY_SENSOR]
_LOGGER = logging.getLogger(__name__)


async def _refuse_redirect(*args):
    """aiohttp's WebSocket handshake lacks allow_redirects=False."""
    raise Unavailable


class Playback(DataUpdateCoordinator[dict[str, Player]]):
    def __init__(self, hass: HomeAssistant, entry: ConfigEntry):
        super().__init__(hass, _LOGGER, config_entry=entry, name=DOMAIN)
        self.entry = entry
        self.segment_slots = asyncio.Semaphore(4)
        trace = aiohttp.TraceConfig()
        trace.on_request_redirect.append(_refuse_redirect)
        http = async_create_clientsession(
            hass, trace_configs=[trace], cookie_jar=aiohttp.DummyCookieJar()
        )
        self.client = Client(
            http, entry.data, positions=entry.options.get("commercials", False)
        )

    def player_id(self, session_id: str) -> str:
        return uuid5(UUID(int=0), f"{self.entry.unique_id}:{session_id}").hex

    @callback
    def apply(self, current: dict[str, Player], *, baseline=False) -> None:
        """Only changes observed while connected should trigger automations."""
        previous = self.data
        if self.last_update_success and previous == current:
            return
        self.async_set_updated_data(current)
        if baseline:
            return
        for sid in current.keys() | previous.keys():
            old, new = previous.get(sid), current.get(sid)
            if not new or not new.item:
                if not old or not old.item:
                    continue
                action = "stopped"
            elif not old or old.item != new.item:
                action = "started"
            elif old.paused != new.paused:
                action = "paused" if new.paused else "resumed"
            else:
                continue
            self.hass.bus.async_fire(
                "bluefin_playback", {"player_id": self.player_id(sid), "action": action}
            )

    async def _open_socket(self):
        try:
            async with asyncio.timeout(10):
                return await self.client.http.ws_connect(
                    self.client.url + "/socket",
                    headers=self.client.headers,
                    max_msg_size=MAX_BYTES,
                    heartbeat=25,
                )
        except aiohttp.WSServerHandshakeError as error:
            if error.status in (401, 403):
                raise InvalidAuth from None
            raise Unavailable from None

    async def _receive(self, socket) -> None:
        deadline = self.hass.loop.time() + 60
        while True:
            # Recheck HTTP authorization even on a completely idle connection.
            if self.hass.loop.time() >= deadline:
                self.apply(await self.client.snapshot())
                deadline = self.hass.loop.time() + 60
            try:
                async with asyncio.timeout_at(deadline):
                    message = await socket.receive()
            except TimeoutError:
                continue
            if message.type != aiohttp.WSMsgType.TEXT:
                raise Unavailable
            frame = json.loads(message.data)
            if not isinstance(frame, dict):
                raise Unavailable
            if frame.get("MessageType") == "ForceKeepAlive":
                await socket.send_json({"MessageType": "KeepAlive"})
            elif frame.get("MessageType") == "Sessions":
                self.apply(
                    players(
                        frame.get("Data"),
                        self.entry.data,
                        positions=self.client.positions,
                    )
                )

    async def listen(self) -> None:
        """Rebaseline after a disconnect, backing off between attempts."""
        delay = 1
        while True:
            started = self.hass.loop.time()
            try:
                async with await self._open_socket() as socket:
                    await socket.send_json(
                        {"MessageType": "SessionsStart", "Data": "0,1000"}
                    )
                    self.apply(await self.client.snapshot(), baseline=True)
                    await self._receive(socket)
            except InvalidAuth:
                self.entry.async_start_reauth(self.hass)
                self.async_set_update_error(InvalidAuth("Sign in again"))
                return
            except (
                aiohttp.ClientError,
                TimeoutError,
                ValueError,
                RecursionError,
                Unavailable,
            ):
                pass
            self.async_set_update_error(Unavailable("Playback connection lost"))
            if self.hass.loop.time() - started >= 60:
                delay = 1
            await asyncio.sleep(delay)
            delay = min(60, delay * 2)


async def async_setup_entry(hass: HomeAssistant, entry: ConfigEntry) -> bool:
    coordinator = Playback(hass, entry)
    try:
        coordinator.apply(await coordinator.client.snapshot(), baseline=True)
    except InvalidAuth:
        raise ConfigEntryAuthFailed from None
    except Unavailable:
        raise ConfigEntryNotReady from None
    entry.runtime_data = coordinator
    await hass.config_entries.async_forward_entry_setups(entry, PLATFORMS)
    entry.async_create_background_task(hass, coordinator.listen(), "Bluefin sessions")
    return True


async def async_unload_entry(hass: HomeAssistant, entry: ConfigEntry) -> bool:
    return await hass.config_entries.async_unload_platforms(entry, PLATFORMS)


async def async_remove_entry(hass: HomeAssistant, entry: ConfigEntry) -> None:
    await Client(async_get_clientsession(hass), entry.data).logout()
