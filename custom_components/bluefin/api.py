"""Small, authenticated client for Bluefin playback sessions."""

import asyncio
import json
import re
from collections.abc import Mapping
from dataclasses import dataclass
from typing import Any
from uuid import uuid4

import aiohttp
from yarl import URL

DOMAIN = "bluefin"
MAX_BYTES = 4 * 1024 * 1024


class InvalidAuth(Exception):
    """A user session must be renewed."""


class Unavailable(Exception):
    """No usable response from Bluefin."""


def server_url(value: str) -> str:
    """Require TLS except for same-host testing, with optional proxy prefix."""
    url = URL(value.strip())
    if (
        not url.host
        or url.raw_user is not None
        or url.query_string
        or url.fragment
        or not url.port
        or (
            url.scheme != "https"
            and not (url.scheme == "http" and url.host in {"127.0.0.1", "::1"})
        )
    ):
        raise ValueError
    return str(url).rstrip("/")


def identifier(value: Any) -> str:
    if not isinstance(value, str) or not re.fullmatch(r"[a-zA-Z0-9_-]{1,128}", value):
        raise Unavailable
    return value


@dataclass(frozen=True)
class Player:
    """Retain only data needed by the integration."""

    name: str
    item: str | None
    paused: bool
    remote: bool
    seekable: bool


def players(rows: Any, config: Mapping[str, Any]) -> dict[str, Player]:
    if not isinstance(rows, list):
        raise Unavailable
    result = {}
    for row in rows:
        if not isinstance(row, dict):
            raise Unavailable
        if (
            row.get("UserId") != config["user_id"]
            or row.get("ServerId") != config["server_id"]
            or row.get("DeviceId") == config["device_id"]
        ):
            continue
        session_id = identifier(row.get("Id"))
        state = row.get("PlayState") or {}
        item = row.get("NowPlayingItem")
        if not isinstance(state, dict) or (
            item is not None and not isinstance(item, dict)
        ):
            raise Unavailable
        result[session_id] = Player(
            name=str(row.get("DeviceName") or "Player")[:64],
            item=identifier(item.get("Id")) if item is not None else None,
            paused=state.get("IsPaused") is True,
            remote=row.get("SupportsRemoteControl") is True,
            seekable=state.get("CanSeek") is True,
        )
    return result


class Client:
    def __init__(self, http: aiohttp.ClientSession, config: Mapping[str, Any]):
        self.http = http
        self.config = config
        self.url = server_url(config["url"])
        identity = (
            'MediaBrowser Client="Bluefin Home Assistant", Device="Home Assistant", '
            f'DeviceId="{identifier(config["device_id"])}", Version="1.0.0"'
        )
        if token := config.get("access_token"):
            identity += f', Token="{identifier(token)}"'
        self.headers = {"Authorization": identity}

    async def request(self, path: str, *, post=False, body=None, params=None) -> Any:
        try:
            async with (
                asyncio.timeout(10),
                self.http.request(
                    "POST" if post else "GET",
                    self.url + path,
                    json=body,
                    params=params,
                    headers=self.headers,
                    allow_redirects=False,
                ) as response,
            ):
                if response.status in (401, 403):
                    raise InvalidAuth
                if response.status == 204:
                    return None
                if response.status != 200:
                    raise Unavailable
                data = bytearray()
                async for chunk in response.content.iter_chunked(65536):
                    data.extend(chunk)
                    if len(data) > MAX_BYTES:
                        raise Unavailable
                return json.loads(data)
        except (aiohttp.ClientError, TimeoutError, ValueError, RecursionError):
            raise Unavailable from None

    async def logout(self) -> None:
        try:
            await self.request("/Sessions/Logout", post=True)
        except (InvalidAuth, Unavailable):
            pass  # Removal must work even when the server is offline.

    async def snapshot(self) -> dict[str, Player]:
        return players(await self.request("/Sessions"), self.config)


async def login(http: aiohttp.ClientSession, form: Mapping[str, Any]) -> dict:
    data = {"url": server_url(form["url"]), "device_id": uuid4().hex}
    response = await Client(http, data).request(
        "/Users/AuthenticateByName",
        post=True,
        body={"Username": form["username"], "Pw": form["password"]},
    )
    if not isinstance(response, dict) or not isinstance(response.get("User"), dict):
        raise Unavailable
    data.update(
        access_token=identifier(response.get("AccessToken")),
        server_id=identifier(response.get("ServerId")),
        user_id=identifier(response["User"].get("Id")),
    )
    return data
