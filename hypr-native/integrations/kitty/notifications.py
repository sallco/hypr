"""Preserve Kitty's per-terminal actions and focus its originating OS window."""

import os
from pathlib import Path
import subprocess

from kitty.fast_data_types import get_boss, get_os_window_title


def main(notification):
    if not notification.focus_requested or not notification.channel_id:
        return False
    original_action = notification.on_activation

    def on_activation(command, button):
        if original_action:
            original_action(command, button)
        window = get_boss().window_id_map.get(command.channel_id)
        if window:
            title = get_os_window_title(window.os_window_id) or ""
            helper = Path(__file__).resolve().parents[2] / "scripts" / "focus-notification.py"
            subprocess.Popen(
                ["/usr/bin/python3", str(helper), "--kitty", str(os.getpid()), title],
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
            )

    notification.on_activation = on_activation
    return False
