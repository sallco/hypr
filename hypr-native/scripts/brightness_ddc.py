"""Optional persistent libddcutil transport. The helper owns the native handle."""
import asyncio
import ctypes as c
import logging
import os
from pathlib import Path
import sys
from time import monotonic

VCP_BRIGHTNESS = 0x10
ABI_LIBRARY = "libddcutil.so.5"
TIMEOUT = 2.5
BUS_RETRY_DELAY = 5
STARTUP_RETRY_DELAY = 30


class VcpValue(c.Structure):
    _fields_ = [(name, c.c_uint8) for name in ("mh", "ml", "sh", "sl")]


def helper(reply):
    library = c.CDLL(ABI_LIBRARY)
    pointer = c.POINTER(c.c_void_p)

    def bind(name, types, result=c.c_int):
        function = getattr(library, name)
        function.argtypes = types
        function.restype = result
        return function

    def check(result, action):
        if result:
            raise OSError(f"{action}: libddcutil devolvió {result}")

    init = bind("ddca_init2", [c.c_char_p, c.c_int, c.c_int, c.c_void_p])
    identifier = bind("ddca_create_busno_display_identifier", [c.c_int, pointer])
    reference = bind("ddca_get_display_ref", [c.c_void_p, pointer])
    free_identifier = bind("ddca_free_display_identifier", [c.c_void_p])
    open_display = bind("ddca_open_display2", [c.c_void_p, c.c_bool, pointer])
    close_display = bind("ddca_close_display", [c.c_void_p])
    verify = bind("ddca_enable_verify", [c.c_bool], c.c_bool)
    get = bind("ddca_get_non_table_vcp_value", [c.c_void_p, c.c_uint8, c.POINTER(VcpValue)])
    set_value = bind("ddca_set_non_table_vcp_value", [c.c_void_p, c.c_uint8, c.c_uint8, c.c_uint8])

    check(init(None, 0, 0, None), "Inicialización")
    handles = {}

    def open_bus(bus):
        if bus in handles:
            return
        display_id, ref, handle = c.c_void_p(), c.c_void_p(), c.c_void_p()
        check(identifier(bus, c.byref(display_id)), "Identificación")
        try:
            check(reference(display_id, c.byref(ref)), "Búsqueda del monitor")
        finally:
            free_identifier(display_id)
        check(open_display(ref, False, c.byref(handle)), "Apertura del monitor")
        handles[bus] = handle

    def close_bus(bus):
        if bus in handles:
            close_display(handles.pop(bus))

    verify(True)
    print("ready", file=reply, flush=True)
    try:
        for line in sys.stdin:
            action, bus, *args = line.strip().split()
            bus = int(bus)
            try:
                if action == "open":
                    open_bus(bus)
                    print("ready", file=reply, flush=True)
                elif action == "get":
                    value = VcpValue()
                    check(get(handles[bus], VCP_BRIGHTNESS, c.byref(value)), "Lectura del brillo")
                    print(value.sh * 256 + value.sl, value.mh * 256 + value.ml, file=reply, flush=True)
                elif action == "set":
                    level = int(args[0])
                    if not 0 <= level <= 65535:
                        raise ValueError("Nivel DDC inválido")
                    check(set_value(handles[bus], VCP_BRIGHTNESS, level >> 8, level & 255), "Escritura verificada")
                    print(level, file=reply, flush=True)
                else:
                    raise ValueError("Operación DDC inválida")
            except (OSError, ValueError, KeyError) as error:
                close_bus(bus)
                print(f"error {error}", file=reply, flush=True)
    finally:
        for bus in tuple(handles):
            close_bus(bus)


class OperationError(OSError):
    """The helper completed the operation with an error and closed the affected bus."""


class NativeDisplays:
    """One isolated, serialized library instance for each connected topology."""

    def __init__(self):
        self.process = None
        self.generation = None
        self.open_buses = set()
        self.retry_buses_at = {}
        self.retry_startup_at = 0

    def abort(self):
        if self.process and self.process.returncode is None:
            try:
                self.process.kill()
            except ProcessLookupError:
                pass

    async def close(self):
        self.abort()
        if self.process:
            await self.process.wait()
        self.process = None
        self.open_buses.clear()

    async def response(self):
        line = await asyncio.wait_for(self.process.stdout.readline(), TIMEOUT)
        if not line:
            raise OSError("El proceso libddcutil terminó")
        value = line.decode().strip()
        if value.startswith("error "):
            raise OperationError(value[6:])
        return value

    async def discard_transport(self, bus):
        self.retry_buses_at[bus] = monotonic() + BUS_RETRY_DELAY
        await self.close()

    async def open(self, bus, generation):
        if self.generation != generation:
            await self.close()
            self.generation = generation
            self.retry_buses_at.clear()
            self.retry_startup_at = 0
        now = monotonic()
        if now < self.retry_startup_at or now < self.retry_buses_at.get(bus, 0):
            return False
        if not self.process:
            try:
                self.process = await asyncio.create_subprocess_exec(
                    sys.executable, str(Path(__file__).resolve()),
                    stdin=asyncio.subprocess.PIPE, stdout=asyncio.subprocess.PIPE,
                    stderr=asyncio.subprocess.DEVNULL,
                )
                if await self.response() != "ready":
                    raise OSError("No se pudo iniciar libddcutil")
            except (OSError, ValueError) as error:
                logging.info("Respaldo ddcutil: %s", error or "sin respuesta de libddcutil")
                self.retry_startup_at = monotonic() + STARTUP_RETRY_DELAY
                await self.close()
                return False
        if bus not in self.open_buses:
            try:
                if await self.request(bus, "open") != "ready":
                    await self.discard_transport(bus)
                    raise ValueError("Respuesta inesperada al abrir el bus")
                self.open_buses.add(bus)
                self.retry_buses_at.pop(bus, None)
                logging.info("DDC/CI en bus %s: libddcutil activo", bus)
            except (OSError, ValueError) as error:
                logging.info("DDC/CI en bus %s: respaldo ddcutil (%s)", bus, error or "sin respuesta")
                return False
        return True

    async def request(self, bus, action, value=None):
        try:
            message = f"{action} {bus}" if value is None else f"{action} {bus} {value}"
            self.process.stdin.write((message + "\n").encode())
            await asyncio.wait_for(self.process.stdin.drain(), TIMEOUT)
            return await self.response()
        except OperationError:
            self.open_buses.discard(bus)
            self.retry_buses_at[bus] = monotonic() + BUS_RETRY_DELAY
            raise
        except (OSError, ValueError):
            await self.discard_transport(bus)
            raise

    async def scan(self):
        # Global ddcutil discovery can take locks on any bus, including our own.
        await self.close()


if __name__ == "__main__":
    # Native diagnostics may write to stdout. Keep those off the response pipe.
    with os.fdopen(os.dup(1), "w", encoding="utf-8") as reply:
        os.dup2(2, 1)
        try:
            helper(reply)
        except (OSError, ValueError, AttributeError) as error:
            print(f"error {error}", file=reply, flush=True)
            sys.exit(1)
