"""Run the distributed room, Assist and break automations in Home Assistant."""

import asyncio
from pathlib import Path

import pytest
from homeassistant.components.automation.config import AUTOMATION_BLUEPRINT_SCHEMA
from homeassistant.components.blueprint.models import Blueprint, BlueprintInputs
from homeassistant.components.conversation import async_converse
from homeassistant.core import Context, callback
from homeassistant.setup import async_setup_component
from homeassistant.util.yaml import load_yaml_dict

PLAYER = "media_player.bluefin_screen"
OUTPUT = "media_player.receiver"
SENSOR = "binary_sensor.bluefin_screen_commercial_break"


async def automation(hass, name, **inputs):
    path = (
        Path(__file__).parents[2]
        / "blueprints"
        / "automation"
        / "bluefin"
        / f"{name}.yaml"
    )
    data = await hass.async_add_executor_job(load_yaml_dict, path)
    bp = Blueprint(
        data, schema=AUTOMATION_BLUEPRINT_SCHEMA, expected_domain="automation"
    )
    selected = BlueprintInputs(
        bp,
        {
            "use_blueprint": {
                "input": inputs if name == "quiet" else dict(player=PLAYER, **inputs)
            }
        },
    )
    selected.validate()
    return {"alias": name, **selected.async_substitute()}


async def test_voice_and_scenes(hass):
    assert await async_setup_component(hass, "homeassistant", {})
    assert await async_setup_component(hass, "conversation", {})
    hass.states.async_set(PLAYER, "idle", {"voice_ready": True})
    calls = []

    @callback
    def record(event):
        calls.append(event.event_type)

    @callback
    def play(call):
        calls.append(dict(call.data))

    for name in ("wake_screen", "lower_shades", "pause_lighting", "restore_room"):
        hass.bus.async_listen(name, record)
    hass.services.async_register("media_player", "play_media", play)
    voice = await automation(
        hass, "voice", kind="track", prepare=[{"event": "wake_screen"}]
    )
    scenes = await automation(
        hass,
        "playback",
        playing=[{"event": "lower_shades"}],
        paused=[{"event": "pause_lighting"}],
        stopped=[{"event": "restore_room"}],
    )
    assert await async_setup_component(
        hass, "automation", {"automation": [voice, scenes]}
    )
    await hass.async_block_till_done()
    assert len(hass.states.async_all("automation")) == 2
    await async_converse(
        hass, "play test song in the living room", None, Context(), language="en"
    )
    await hass.async_block_till_done()
    assert calls == [
        "wake_screen",
        {
            "entity_id": [PLAYER],
            "media_content_type": "track",
            "media_content_id": "test song",
        },
    ]
    for state in ["playing", "paused", "playing", "idle", "unavailable", "playing"]:
        hass.states.async_set(PLAYER, state)
        await hass.async_block_till_done()
    assert calls[2:] == [
        "lower_shades",
        "pause_lighting",
        "lower_shades",
        "restore_room",
    ]


@pytest.mark.parametrize(
    "case",
    [
        "normal",
        "already_muted",
        "manual",
        "changed_input",
        "unknown_mute",
        "not_playing",
        "not_supported",
        "no_ack",
        "changed_app",
        "standby",
        "missing_end",
    ],
)
async def test_mute_automation(hass, case):
    calls = []

    def output(muted, source="Television"):
        hass.states.async_set(
            OUTPUT,
            "on",
            {
                "is_volume_muted": muted,
                "source": source,
                "supported_features": 0 if case == "not_supported" else 8,
            },
        )

    output(None if case == "unknown_mute" else case == "already_muted")
    hass.states.async_set(
        PLAYER, "idle" if case == "not_playing" else "playing", {"app_id": "watched"}
    )
    hass.states.async_set(SENSOR, "off")

    @callback
    def mute(call):
        assert call.data["entity_id"] == [OUTPUT]
        calls.append(call.data["is_volume_muted"])
        if case != "no_ack":
            output(calls[-1])

    hass.services.async_register("media_player", "volume_mute", mute)
    rule = await automation(hass, "commercials", marker=SENSOR, output=OUTPUT)
    assert await async_setup_component(hass, "automation", {"automation": [rule]})
    await hass.async_block_till_done()
    assert len(hass.states.async_all("automation")) == 1
    hass.states.async_set(SENSOR, "on")
    await asyncio.sleep(0.05)
    if case == "manual":
        output(False)
        await asyncio.sleep(0.05)
        output(True)
    elif case == "changed_app":
        hass.states.async_set(PLAYER, "playing", {"app_id": "different"})
    elif case == "standby":
        hass.states.async_set(OUTPUT, "standby")
    elif case == "changed_input":
        output(True, "Other")
    if case == "missing_end":
        from datetime import timedelta

        from homeassistant.util import dt as dt_util
        from pytest_homeassistant_custom_component.common import async_fire_time_changed

        async_fire_time_changed(hass, dt_util.utcnow() + timedelta(seconds=241))
    else:
        hass.states.async_set(SENSOR, "off")
    if case == "no_ack":
        await hass.services.async_call(
            "automation",
            "turn_off",
            {"entity_id": "automation.commercials"},
            blocking=True,
        )
    await hass.async_block_till_done()
    expected = {
        "normal": [True, False],
        "manual": [True],
        "changed_input": [True],
        "changed_app": [True],
        "standby": [True],
        "missing_end": [True, False],
        "no_ack": [True],
    }
    assert calls == expected.get(case, [])


async def test_quiet_timer(hass):
    assert await async_setup_component(hass, "homeassistant", {})
    assert await async_setup_component(hass, "conversation", {})
    assert await async_setup_component(hass, "timer", {"timer": {"break_timer": {}}})
    timer = "timer.break_timer"
    calls = []

    def output(value):
        hass.states.async_set(
            OUTPUT, "on", {"is_volume_muted": value, "supported_features": 8}
        )

    @callback
    def mute(call):
        calls.append(call.data["is_volume_muted"])
        output(calls[-1])

    hass.services.async_register("media_player", "volume_mute", mute)
    output(False)
    hass.states.async_set(PLAYER, "playing")
    rules = [
        await automation(hass, "commercials", marker=timer, output=OUTPUT),
        await automation(hass, "quiet", timer=timer),
    ]
    assert await async_setup_component(hass, "automation", {"automation": rules})
    await hass.async_block_till_done()
    await async_converse(
        hass, "quiet the living room for commercials", None, Context(), language="en"
    )
    for _ in range(100):
        if calls:
            break
        await asyncio.sleep(0.01)
    assert hass.states.get(timer).state == "active"
    assert calls == [True]
    await hass.services.async_call(
        "timer", "finish", {"entity_id": timer}, blocking=True
    )
    await hass.async_block_till_done()
    assert calls == [True, False]
