"""Exercise the release helper on a private D-Bus and a simulated compositor.

Requires dbus-daemon and Python dbus-next 0.2.3 for this test only.
Run as a regular user after cargo build --release --locked.

    python3 tests/portal.py target/release/bluefin-remote-wayland
"""
import asyncio
import json
from pathlib import Path
import struct
import sys
from tempfile import TemporaryDirectory

from dbus_next import Message, MessageType, Variant
from dbus_next.aio import MessageBus

PORTAL = "/org/freedesktop/portal/desktop"


def uint(n):
    return struct.pack("=I", n)


def event(obj, opcode, data=b""):
    return uint(obj) + uint(((8 + len(data)) << 16) | opcode) + data


def announce(name):
    return uint(name) + uint(10) + b"wl_output\0\0\0" + uint(2)


class Fixture:
    def __init__(self, bus):
        self.bus = bus
        self.mode = None
        self.events = []

    async def compositor(self, reader, writer):
        try:
            while True:
                obj, word = struct.unpack("=II", await reader.readexactly(8))
                data = await reader.readexactly((word >> 16) - 8)
                op = word & 65535
                if (obj, op) == (1, 1):  # wl_display.get_registry
                    self.registry, = struct.unpack("=I", data)
                    writer.write(event(self.registry, 0, announce(42)))
                    if self.mode == "multiple":
                        writer.write(event(self.registry, 0, announce(43)))
                elif (obj, op) == (1, 0):  # wl_display.sync
                    callback, = struct.unpack("=I", data)
                    writer.write(event(callback, 0, uint(0)) + event(1, 1, data))
                elif (obj, op) == (self.registry, 0):  # wl_registry.bind
                    output, = struct.unpack("=I", data[-4:])
                    writer.write(event(output, 2))  # wl_output.done
                    self.writer = writer
                else:
                    raise AssertionError((obj, op))
                await writer.drain()
        except (ConnectionError, asyncio.IncompleteReadError):
            pass
        finally:
            writer.close()

    def approval(self):
        stream = {
            "size": Variant("(ii)", [799 if self.mode == "size" else 800, 600]),
            "position": Variant("(ii)", [0, 0]),
            "source_type": Variant("u", 2 if self.mode == "window" else 1),
        }
        if self.mode == "missing":
            del stream["position"]
        data = {
            "devices": Variant("u", 1 if self.mode == "keyboard" else 3),
            "streams": Variant("a(ua{sv})", [[12, stream]]),
        }
        if self.mode == "clipboard":
            data["clipboard_enabled"] = Variant("b", True)
        if self.mode == "restore":
            data["restore_token"] = Variant("s", "fixture")
        return data

    def portal(self, msg):
        if msg.message_type != MessageType.METHOD_CALL:
            return
        member = msg.member
        if member == "GetAll":
            return Message.new_method_return(msg, "a{sv}", [{"version": Variant("u", 5)}])
        if member == "Get":
            return Message.new_method_return(msg, "v", [Variant("u", 5)])
        if member == "Close":
            self.events.append("Close")
            return Message.new_method_return(msg)
        if member.startswith("Notify"):
            assert msg.body[0] == self.session
            self.events.append((member, msg.body[2:]))
            return Message.new_method_return(msg)

        options = msg.body[-1]
        sender = msg.sender[1:].replace(".", "_")
        handle = f"{PORTAL}/request/{sender}/" + options["handle_token"].value
        data = {}
        if member == "CreateSession":
            self.session = f"{PORTAL}/session/{sender}/" + options["session_handle_token"].value
            data["session_handle"] = Variant("s", self.session)
        else:
            assert msg.body[0] == self.session
            assert "restore_token" not in options
            if member == "SelectDevices":
                assert options["types"].value == 3
                assert options["persist_mode"].value == 0
            elif member == "SelectSources":
                assert options["types"].value == 1
                assert not options["multiple"].value
                assert "persist_mode" not in options
            elif member == "Start":
                data = self.approval()
            else:
                raise AssertionError(member)
        code = int(self.mode == "deny" and member == "Start")
        self.bus.send(Message.new_signal(handle, "org.freedesktop.portal.Request",
                                         "Response", "ua{sv}", [code, data]))
        return Message.new_method_return(msg, "o", [handle])

    async def run(self, binary, env, mode):
        self.mode = mode
        self.events.clear()
        child = await asyncio.create_subprocess_exec(
            binary, "bluefin-desktop/1", "0,0,800,600", env=env,
            stdin=asyncio.subprocess.PIPE, stdout=asyncio.subprocess.PIPE)

        async def frame(action):
            payload = json.dumps(action, separators=(",", ":")).encode("ascii")
            child.stdin.write(uint(len(payload)) + payload)
            await child.stdin.drain()
            assert await asyncio.wait_for(child.stdout.readexactly(7), 2) == uint(3) + b"[0]"

        try:
            if mode in ("success", "hotplug", "revoke", "silent"):
                assert await asyncio.wait_for(child.stdout.readexactly(7), 3) == uint(3) + b"[6]"
                await frame([2, 4, 1])
                if mode == "success":
                    for action in ([4, 255, 255, 0, 0], [3, 1, 1], [5, 9], [1], [2, 224, 1]):
                        await frame(action)
                    child.stdin.close()
                if mode == "hotplug":
                    self.writer.write(event(self.registry, 0, announce(44)))
                    await self.writer.drain()
                if mode == "revoke":
                    await self.bus.send(Message.new_signal(self.session,
                        "org.freedesktop.portal.Session", "Closed", "a{sv}", [{}]))
            await asyncio.wait_for(child.wait(), 7 if mode == "silent" else 3)
            assert not await child.stdout.read()
            assert child.returncode == 0
        finally:
            if child.returncode is None:
                child.kill()
                await child.wait()

        press = ("NotifyKeyboardKeycode", [30, 1])
        release = ("NotifyKeyboardKeycode", [30, 0])
        if mode == "success":
            assert self.events == [
                press, ("NotifyPointerMotionAbsolute", [12, 799.0, 0.0]),
                ("NotifyPointerButton", [274, 1]), ("NotifyPointerAxisDiscrete", [0, 1]),
                ("NotifyPointerButton", [274, 0]), release,
                ("NotifyKeyboardKeycode", [29, 1]), ("NotifyKeyboardKeycode", [29, 0]), "Close"]
        elif mode in ("hotplug", "silent"):
            assert self.events == [press, release, "Close"]
        elif mode == "revoke":
            assert self.events == [press, "Close"]
        else:
            assert all(e == "Close" for e in self.events)
        print(mode, "passed")


async def test(binary, directory):
    address = "unix:path=" + str(directory / "bus")
    daemon = await asyncio.create_subprocess_exec(
        "dbus-daemon", "--session", "--nofork", "--address=" + address, "--print-address=1",
        stdout=asyncio.subprocess.PIPE)
    try:
        assert (await asyncio.wait_for(daemon.stdout.readline(), 3)).startswith(address.encode())
        bus = await MessageBus(bus_address=address).connect()
        await bus.request_name("org.freedesktop.portal.Desktop")
        fixture = Fixture(bus)
        bus.add_message_handler(fixture.portal)
        socket = str(directory / "display")
        env = {"WAYLAND_DISPLAY": socket, "XDG_SESSION_TYPE": "wayland",
               "DBUS_SESSION_BUS_ADDRESS": address, "XDG_RUNTIME_DIR": str(directory)}
        async with await asyncio.start_unix_server(fixture.compositor, path=socket):
            for mode in ("success", "deny", "size", "window", "keyboard", "restore",
                         "clipboard", "missing", "multiple", "revoke", "hotplug", "silent"):
                await fixture.run(binary, env, mode)
        bus.disconnect()
    finally:
        daemon.terminate()
        await daemon.wait()


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("Assertions must be enabled")
    with TemporaryDirectory() as tmp:
        asyncio.run(test(Path(sys.argv[1]).resolve(), Path(tmp)))
