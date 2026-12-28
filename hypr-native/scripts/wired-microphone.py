"""Follow the wired headphone jack when the analog microphone is in use."""
import fcntl
from itertools import chain
from pathlib import Path
import json
import os
import re
import subprocess
import sys

INTERNAL = "analog-input-internal-mic"
HEADSET = "analog-input-headset-mic"
ENV = {**os.environ, "LC_ALL": "C"}


def command(*args, timeout=4):
    return subprocess.check_output(args, text=True, env=ENV, timeout=timeout).strip()


def update(previous):
    default = command("pactl", "get-default-source")
    for source in json.loads(command("pactl", "-f", "json", "list", "sources")):
        if source["name"] != default:
            continue
        ports = {port["name"]: port for port in source.get("ports", [])}
        card = source.get("properties", {}).get("alsa.card")
        if not card or not {HEADSET, INTERNAL} <= ports.keys():
            return None

        jack = command("amixer", "-c", card, "cget", "iface=CARD,name=Headphone Jack")
        state = re.search(r"^\s*:\s*values=(on|off)\s*$", jack, re.MULTILINE)
        if not state:
            return previous

        connected = state[1] == "on"
        current = (default, connected)
        if current != previous:
            desired = HEADSET if connected else INTERNAL
            if source.get("active_port") == desired:
                return current
            if ports[desired].get("availability") == "not available":
                return previous

            lock = Path(os.environ["XDG_RUNTIME_DIR"]) / "hypr-native-mic-mute.lock"
            with lock.open("a") as handle:
                fcntl.flock(handle, fcntl.LOCK_EX)
                if command("pactl", "get-default-source", timeout=0.25) != default:
                    return previous
                muted = command("pactl", "get-source-mute", default, timeout=0.25) == "Mute: yes"
                try:
                    command("pactl", "set-source-port", default, desired, timeout=0.25)
                finally:
                    if muted:
                        command("pactl", "set-source-mute", default, "1", timeout=0.25)
            print(f"Entrada de audio: {desired}", flush=True)
        return current

    return None


def main():
    # PipeWire reports the headphone route change as a sink event. Listen
    # without polling and read ALSA's jack state independently of the output.
    previous = None
    with subprocess.Popen(["pactl", "subscribe"], stdout=subprocess.PIPE, text=True, env=ENV) as events:
        for event in chain(("",), events.stdout):
            if event and not any(kind in event for kind in (" on sink ", " on server ", "Event 'new' on source ")):
                continue
            try:
                previous = update(previous)
            except (subprocess.SubprocessError, json.JSONDecodeError) as error:
                print(f"No se pudo revisar el micrófono: {error}", file=sys.stderr, flush=True)
    return 1


if __name__ == "__main__":
    sys.exit(main())
