"""Hardware brightness routing and per-output write queues."""
from __future__ import annotations

import argparse
import fcntl
from collections import namedtuple
import json
import logging
import os
from pathlib import Path
import re
import socket
import subprocess
import sys
from time import CLOCK_BOOTTIME, clock_gettime, monotonic

DRM = Path("/sys/class/drm")
BACKLIGHT = Path("/sys/class/backlight")
INTERNAL = ("eDP-", "LVDS-", "DSI-")
SOCKET_NAME = "hypr-native-brightness.sock"
REFRESH_SECONDS = 10
DDC_QUIET_SECONDS = 0.045
DDC_BATCH_LIMIT = 0.120
I2C_SLAVE = 0x0703
EDID_ADDRESS = 0x50
IO_ERRORS = (OSError, ValueError, subprocess.SubprocessError)


class DiscoveryRequired(ValueError):
    pass


def command(*args):
    return subprocess.check_output(
        args, text=True, stderr=subprocess.DEVNULL, timeout=3,
        env={**os.environ, "LC_ALL": "C"},
    ).strip()


def topology():
    displays = []
    for connector in sorted(DRM.glob("card*-*")):
        try:
            if (connector / "status").read_text().strip() == "connected":
                try:
                    edid = (connector / "edid").read_bytes()[:128]
                except OSError:
                    edid = b""
                displays.append((connector, connector.stat().st_ino, edid))
        except OSError:
            continue
    return tuple(displays)


def connector_name(connector):
    return connector.name.split("-", 1)[1]


def focused_output():
    monitors = json.loads(command("hyprctl", "-j", "monitors"))
    return next((monitor["name"] for monitor in monitors if monitor["focused"]), "")


def resolve(output, displays, detected=None):
    matches = [path for path, _, _ in displays if connector_name(path) == output]
    if len(matches) != 1:
        raise ValueError("Pantalla no disponible")
    connector, = matches
    if output.startswith(INTERNAL):
        devices = list(connector.glob("*/backlight/*")) + list(connector.glob("backlight/*"))
        if not devices and sum(connector_name(path).startswith(INTERNAL) for path, _, _ in displays) == 1:
            devices = list(BACKLIGHT.iterdir())
            if len(devices) > 1:
                name = command("brightnessctl", "-c", "backlight", "-m", "info").split(",", 1)[0]
                devices = [device for device in devices if device.name == name]
        if len(devices) != 1:
            raise ValueError("No se pudo identificar la retroiluminación interna")
        return "backlight", devices[0]

    bus = connector_bus(connector, detected)
    adapter = Path(f"/sys/class/i2c-dev/i2c-{bus}/device").stat()
    return "ddc", (bus, connector, (adapter.st_dev, adapter.st_ino))


def connector_bus(connector, detected=None):
    direct = (connector / "ddc").resolve().name
    if re.fullmatch(r"i2c-\d+", direct):
        return direct.split("-", 1)[1]
    if detected is None:
        detected = command("ddcutil", "detect", "--brief")
    for display in re.split(r"\n\s*\n", detected):
        drm = re.search(r"^\s*DRM connector:\s+(\S+)", display, re.MULTILINE)
        bus = re.search(r"^\s*I2C bus:\s+/dev/i2c-(\d+)", display, re.MULTILINE)
        if display.startswith("Display ") and drm and bus and drm[1] == connector.name:
            return bus[1]
    raise ValueError("El monitor no responde a DDC/CI")


def read_level(backend, device):
    if backend == "backlight":
        return (int((device / "brightness").read_text()), int((device / "max_brightness").read_text()))
    response = command("ddcutil", "--bus", device[0], "--terse", "getvcp", "10")
    match = re.search(r"^VCP 10 C (\d+) (\d+)$", response, re.MULTILINE)
    if not match:
        raise ValueError("El monitor no reporta su brillo")
    return tuple(map(int, match.groups()))


def validate_route(route, identity, allow_scan=True):
    if topology() != identity:
        raise ValueError("Cambió la conexión de pantallas")
    backend, device = route
    if backend == "backlight":
        return
    bus, connector, adapter_id = device
    adapter = Path(f"/sys/class/i2c-dev/i2c-{bus}/device").stat()
    if (adapter.st_dev, adapter.st_ino) != adapter_id:
        raise ValueError("Cambió el bus del monitor")
    match = mapped_to(bus, connector, identity, allow_scan)
    if match is None:
        raise DiscoveryRequired("Se necesita comprobar el bus del monitor")
    if not match:
        raise ValueError("Cambió el conector del monitor")


def write_level(route, level):
    backend, device = route
    if backend == "backlight":
        command("brightnessctl", "-q", "-d", device.name, "set", str(level))
        return int((device / "brightness").read_text())
    command("ddcutil", "--bus", device[0], "--verify", "setvcp", "10", str(level))
    return level


def mapped_to(bus, connector, identity, allow_scan=True):
    direct = (connector / "ddc").resolve().name
    if re.fullmatch(r"i2c-\d+", direct):
        return direct == f"i2c-{bus}"
    edid = next(edid for path, _, edid in identity if path == connector)
    if len(edid) == 128 and sum(data == edid for _, _, data in identity) == 1:
        try:
            # Verify the monitor on the cached bus without another full DDC scan.
            with open(f"/dev/i2c-{bus}", "r+b", buffering=0) as device:
                fcntl.ioctl(device, I2C_SLAVE, EDID_ADDRESS)
                device.write(b"\0")
                observed = device.read(128)
            if len(observed) == 128:
                return observed == edid
        except OSError:
            pass
    return connector_bus(connector) == bus if allow_scan else None


def refresh_waybar():
    subprocess.Popen(
        ["pkill", "-RTMIN+10", "-u", str(os.getuid()), "-x", "waybar"],
        stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
    )


def publish(output, level, *, osd):
    refresh_waybar()
    if osd:
        variant = f"({json.dumps(output)}, uint32 {level})"
        subprocess.Popen(
            ["gapplication", "action", "local.hyprnative.panels", "brightness-changed", variant],
            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
        )


Request = namedtuple("Request", ("action", "value", "result"))

class Output:
    def __init__(self, name, identity, locks, reconcile, native_displays, generation, discover, check_resume):
        self.name = name
        self.identity = identity
        self.locks = locks
        self.reconcile = reconcile
        self.native_displays = native_displays
        self.generation = generation
        self.discover = discover
        self.check_resume = check_resume
        self.native_allowed = None
        self.route = None
        self.level = None
        self.maximum = None
        self.sampled_at = 0
        self.pending = []
        self.last_change = 0.0
        self.task = None
        self.valid = True

    def invalidate(self):
        self.valid = False
        self.fail(self.pending, "Cambió la conexión de pantallas")
        self.pending.clear()

    def confirm_identity(self):
        self.check_resume()
        if not self.valid:
            raise ValueError("Cambió la conexión de pantallas")

    @staticmethod
    def fail(batch, error):
        for item in batch:
            if not item.result.done():
                item.result.set_result({"error": str(error)})

    def percent(self):
        return min(100, max(0, round(self.level * 100 / self.maximum)))

    def submit(self, action, value=0):
        result = asyncio.get_running_loop().create_future()
        self.pending.append(Request(action, value, result))
        if action in ("set", "step"):
            self.last_change = monotonic()
        if self.task is None:
            self.task = asyncio.create_task(self.run())
        return result

    async def native(self):
        backend, device = self.route
        if backend != "ddc":
            return None
        bus, connector, _ = device
        if self.native_allowed is None:
            # Never ask the CLI to rediscover a bus held by our own native helper.
            self.native_allowed = await asyncio.to_thread(mapped_to, bus, connector, self.identity, False)
        if not self.native_allowed:
            return None
        self.confirm_identity()
        opened = await self.native_displays.open(bus, self.generation)
        self.confirm_identity()
        return bus if opened else None

    async def validate_hardware(self):
        try:
            await asyncio.to_thread(validate_route, self.route, self.identity, False)
            self.confirm_identity()
            return True
        except DiscoveryRequired:
            # Discovery can inspect any bus. Release all persistent handles before it.
            await self.native_displays.scan()
            await asyncio.to_thread(validate_route, self.route, self.identity, True)
            self.confirm_identity()
            self.native_allowed = False
            return False

    async def read_hardware(self):
        bus = await self.native()
        if bus is not None:
            try:
                current, maximum = map(int, (await self.native_displays.request(bus, "get")).split())
                return current, maximum
            except (OSError, ValueError) as error:
                self.confirm_identity()
                logging.warning("%s: lectura nativa fallida, se usará ddcutil: %s", self.name, error)
                if bus in self.native_displays.open_buses:
                    # Invalid protocol output is different from a reported per-bus error.
                    await self.native_displays.discard_transport(bus)
        await self.validate_hardware()
        return await asyncio.to_thread(read_level, *self.route)

    async def write_hardware(self, target):
        bus = await self.native()
        native_safe = await self.validate_hardware()
        self.confirm_identity()
        if bus is not None and native_safe:
            response = await self.native_displays.request(bus, "set", target)
            if response != str(target):
                await self.native_displays.discard_transport(bus)
                raise ValueError("libddcutil no confirmó el brillo solicitado")
            return target
        return await asyncio.to_thread(write_level, self.route, target)

    async def run(self):
        while self.pending and self.valid:
            if not self.name.startswith(INTERNAL):
                deadline = monotonic() + DDC_BATCH_LIMIT
                while self.valid:
                    delay = min(deadline, self.last_change + DDC_QUIET_SECONDS) - monotonic()
                    if delay <= 0:
                        break
                    await asyncio.sleep(delay)
            batch = None
            previous = None if self.level is None else self.percent()
            try:
                self.confirm_identity()
                if self.route is None:
                    self.route = await self.discover(self)
                backend, device = self.route
                key = ("ddc",) if backend == "ddc" else (backend, device)
                async with self.locks.setdefault(key, asyncio.Lock()):
                    self.confirm_identity()
                    if backend == "backlight" or self.level is None or monotonic() - self.sampled_at >= REFRESH_SECONDS:
                        self.level, self.maximum = await self.read_hardware()
                        if self.maximum <= 0:
                            raise ValueError("Brillo máximo no válido")
                        self.sampled_at = monotonic()
                    self.confirm_identity()
                    # Include events that arrived while the device was busy.
                    batch = [item for item in self.pending if not item.result.cancelled()]
                    self.pending.clear()
                    target = self.level
                    minimum = int(backend == "backlight")
                    for item in batch:
                        if item.action in ("set", "step"):
                            amount = round(self.maximum * item.value / 100)
                            new = target + amount if item.action == "step" else amount
                            target = min(self.maximum, max(minimum, new))
                    if target != self.level:
                        started = monotonic()
                        self.level = await self.write_hardware(target)
                        self.sampled_at = monotonic()
                        logging.debug("%s: %d solicitudes, escritura verificada en %.0f ms",
                                      self.name, len(batch), (self.sampled_at - started) * 1000)
                    self.confirm_identity()
                    level = self.percent()
            except IO_ERRORS as error:
                self.route = None
                self.native_allowed = None
                self.level = None
                if batch is None:
                    batch, self.pending = self.pending, []
                self.fail(batch, error)
                self.reconcile()
                logging.warning("%s: %s", self.name, error)
                if previous is not None and self.valid:
                    self.publish(previous, osd=False)
                continue
            for item in batch:
                if not item.result.done():
                    item.result.set_result({"level": level})
            osd = any(item.action == "step" for item in batch)
            if previous != level or osd:
                self.publish(level, osd=osd)
        self.task = None

    def publish(self, level, *, osd):
        try:
            publish(self.name, level, osd=osd)
        except OSError as error:
            logging.warning("Aviso de brillo: %s", error)


async def serve():
    from brightness_ddc import NativeDisplays

    outputs = {}
    locks = {}
    identity = topology()
    generation = 0
    native_displays = NativeDisplays()
    ddc_lock = locks[("ddc",)] = asyncio.Lock()
    detected = None
    sleep_offset = clock_gettime(CLOCK_BOOTTIME) - monotonic()

    async def discover(state):
        nonlocal detected
        connector = next((path for path, _, _ in state.identity if connector_name(path) == state.name), None)
        if connector is None or state.name.startswith(INTERNAL) or re.fullmatch(
            r"i2c-\d+", (connector / "ddc").resolve().name
        ):
            return await asyncio.to_thread(resolve, state.name, state.identity)
        async with ddc_lock:
            state.confirm_identity()
            if detected is None:
                await native_displays.scan()
                result = await asyncio.to_thread(command, "ddcutil", "detect", "--brief")
                state.confirm_identity()
                detected = result
            return await asyncio.to_thread(resolve, state.name, state.identity, detected)

    def reconcile(force=False):
        nonlocal identity, generation, detected
        current = topology()
        if force or current != identity:
            identity = current
            detected = None
            generation += 1
            native_displays.abort()
            for output in outputs.values():
                output.invalidate()
            outputs.clear()
            try:
                refresh_waybar()
            except OSError:
                pass

    async def watch_hotplug():
        watcher = await asyncio.create_subprocess_exec(
            "udevadm", "monitor", "--udev", "--property", "--subsystem-match=drm",
            stdout=asyncio.subprocess.PIPE,
        )
        try:
            while line := await watcher.stdout.readline():
                if line.strip() == b"HOTPLUG=1":
                    reconcile(force=True)
                elif line.strip() in (b"ACTION=add", b"ACTION=remove"):
                    reconcile()
            raise RuntimeError("Se perdió el monitor de conexión DRM")
        finally:
            if watcher.returncode is None:
                watcher.terminate()
                await watcher.wait()

    def check_resume():
        nonlocal sleep_offset
        offset = clock_gettime(CLOCK_BOOTTIME) - monotonic()
        if offset > sleep_offset + 0.5:
            sleep_offset = offset
            reconcile(force=True)

    async def handle(reader, writer):
        try:
            request = json.loads(await asyncio.wait_for(reader.readline(), timeout=2))
            name, action, value = (request[key] for key in ("output", "action", "value"))
            if not re.fullmatch(r"[\w.-]+", name) or action not in ("get", "status", "set", "step"):
                raise ValueError("Solicitud de brillo no válida")
            if type(value) is not int or abs(value) > 100:
                raise ValueError("Nivel de brillo no válido")
            check_resume()
            state = outputs.get(name)
            if state is None:
                state = outputs[name] = Output(name, identity, locks, reconcile, native_displays, generation, discover, check_resume)
            if action == "status" and state.level is not None and not name.startswith(INTERNAL):
                response = {"level": state.percent()}
                if state.task is None and monotonic() - state.sampled_at >= REFRESH_SECONDS:
                    state.submit("get")
            elif action == "step":
                logging.debug("%s: recibido paso %d", name, value)
                state.submit(action, value)
                response = {"queued": True}
            else:
                response = await asyncio.wait_for(state.submit(action, value), timeout=7)
        except (KeyError, TypeError, TimeoutError, ValueError) as error:
            response = {"error": str(error) or "Sin respuesta del monitor"}
        try:
            writer.write((json.dumps(response) + "\n").encode())
            await writer.drain()
        except OSError:
            pass
        finally:
            writer.close()

    try:
        async with await asyncio.start_unix_server(handle, sock=socket.socket(fileno=3)) as server:
            async with asyncio.TaskGroup() as tasks:
                tasks.create_task(watch_hotplug())
                tasks.create_task(server.serve_forever())
    finally:
        await native_displays.close()


def client(action, value, output):
    address = Path(os.environ["XDG_RUNTIME_DIR"]) / SOCKET_NAME
    with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as connection:
        connection.settimeout(8)
        connection.connect(str(address))
        connection.sendall((json.dumps({"action": action, "value": value, "output": output}) + "\n").encode())
        with connection.makefile("rb") as reply:
            response = json.loads(reply.readline())
    if "error" in response:
        raise ValueError(response["error"])
    return response


def main():
    if sys.argv[1:] == ["serve"]:
        global asyncio
        import asyncio

        if os.environ.get("HYPR_NATIVE_BRIGHTNESS_DEBUG"):
            logging.basicConfig(level=logging.DEBUG)
        asyncio.run(serve())
        return 0
    parser = argparse.ArgumentParser()
    parser.add_argument("action", choices=("get", "status", "set", "step"))
    parser.add_argument("value", nargs="?", type=int, default=0)
    parser.add_argument("--output")
    args = parser.parse_args()
    output = args.output or (os.environ.get("WAYBAR_OUTPUT_NAME") if args.action == "status" else None)
    try:
        if args.action == "status" and not output:
            raise ValueError("Waybar no identificó su salida")
        response = client(args.action, args.value, output or focused_output())
        if args.action == "status":
            percent = response["level"]
            print(json.dumps({"text": "󰃠", "class": f"level-{percent}", "tooltip": f"Brillo · {percent}%"}))
        elif "level" in response:
            print(response["level"])
    except IO_ERRORS as error:
        if args.action == "status":
            print(json.dumps({"text": "󰃠", "class": "unavailable", "tooltip": "Brillo no disponible en esta pantalla"}))
            return 0
        print(f"No se pudo controlar el brillo de {output or 'la pantalla'}: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
