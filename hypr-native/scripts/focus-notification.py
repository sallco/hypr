"""Focus the single open window identified by a SwayNC notification."""

import json
import os
import re
import shlex
import subprocess
import sys

from gi.repository import Gio, GioUnix


def identifier(value):
    return (value or "").strip().casefold().removesuffix(".desktop")


def desktop_identifiers(app):
    return {
        identifier(app.get_id()),
        identifier(app.get_startup_wm_class()),
    } - {""}


def browser_origin(body):
    header, separator, _ = body.partition("\n\n")
    if not separator:
        return set()
    match = re.fullmatch(r"(?:https?://)?([a-z\d-]+(?:\.[a-z\d-]+)+)(?::\d+)?/?", header.strip(), re.IGNORECASE)
    return set(match[1].casefold().split(".")[:-1]) if match else set()


def web_app_identifiers(apps, browser, origin):
    if not origin:
        return set()
    executable = os.path.basename(browser.get_executable() or "")
    if not executable:
        return set()
    candidates = set()
    for app in apps:
        if os.path.basename(app.get_executable() or "") != executable:
            continue
        try:
            command = shlex.split(app.get_commandline() or "")
        except ValueError:
            continue
        if not any(arg.startswith("--app-id=") for arg in command):
            continue
        name = re.match(r"[a-z\d]+", identifier(app.get_name()))
        if name and name[0] in origin:
            candidates.update(desktop_identifiers(app))
    return candidates


def window_for_notification(windows, app_name, desktop_entry, body=""):
    windows = [window for window in windows if window.get("mapped") and not window.get("hidden")]
    name = identifier(app_name)
    entry = identifier(desktop_entry)
    by_name = {name} - {""}
    by_entry = {entry} - {""}
    browser = None
    apps = [app for app in Gio.AppInfo.get_all() if isinstance(app, GioUnix.DesktopAppInfo)]
    for app in apps:
        identities = desktop_identifiers(app)
        if name and name in {identifier(app.get_name()), identifier(app.get_display_name())}:
            by_name.update(identities)
        if entry and entry == identifier(app.get_id()):
            by_entry.update(identities)
            if "WebBrowser" in (app.get_categories() or "").split(";"):
                browser = app

    def matches(identifiers):
        return [
            window for window in windows
            if identifiers.intersection(identifier(window.get(key)) for key in ("class", "initialClass"))
        ]

    entry_matches = matches(by_entry)
    name_matches = matches(by_name)
    if browser:
        # The browser's launcher identifies a process, which may host several web apps.
        browser_windows = {window["address"] for window in entry_matches}
        specific = [window for window in name_matches if window["address"] not in browser_windows]
        if specific:
            return specific[0]["address"] if len(specific) == 1 else None
        origin = browser_origin(body)
        if origin:
            specific = matches(web_app_identifiers(apps, browser, origin))
            return specific[0]["address"] if len(specific) == 1 else None
        browser_pids = {window.get("pid") for window in entry_matches}
        if any(window.get("pid") in browser_pids and window["address"] not in browser_windows for window in windows):
            return None  # Let the browser pick the tab or installed web app.

    candidates = entry_matches or name_matches
    if len(candidates) == 1:
        return candidates[0]["address"]
    return None


def kitty_window(windows, pid, title):
    matches = [window for window in windows if str(window.get("pid")) == pid]
    if len(matches) > 1:
        matches = [window for window in matches if window.get("title") == title]
    return matches[0]["address"] if len(matches) == 1 else None


def main():
    name = os.environ.get("SWAYNC_APP_NAME")
    entry = os.environ.get("SWAYNC_DESKTOP_ENTRY")
    kitty_target = sys.argv[2:] if sys.argv[1:2] == ["--kitty"] and len(sys.argv) == 4 else None
    if not (name or entry or kitty_target):
        return
    try:
        windows = json.loads(subprocess.check_output(["hyprctl", "-j", "clients"], timeout=2))
        if kitty_target:
            address = kitty_window(windows, *kitty_target)
        else:
            body = os.environ.get("SWAYNC_BODY", "")
            address = window_for_notification(windows, name, entry, body)
        if address and re.fullmatch(r"0x[0-9a-fA-F]+", address):
            if not kitty_target:
                subprocess.run(["swaync-client", "--close-panel"], timeout=2, stdout=subprocess.DEVNULL)
            command = f'require("utils.focus-notification")("address:{address}")'
            subprocess.run(["hyprctl", "eval", command], check=True, timeout=2, stdout=subprocess.DEVNULL)
    except (OSError, ValueError, subprocess.SubprocessError):
        # The notification's native action remains available if the session has changed.
        return


if __name__ == "__main__":
    main()
