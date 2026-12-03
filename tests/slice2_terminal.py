#!/usr/bin/env python3
"""Exercise Slice 2 through the SLT PTY and real companion with synthetic inputs.

Run with uv run --offline --no-project --with-requirements tests/requirements-pty.txt
python tests/slice2_terminal.py --binary target/debug/t3oxide.
"""
import argparse
from copy import deepcopy
from datetime import datetime, timezone
import json
import re
from pathlib import Path
import subprocess
import sys
import tempfile
import time
from textwrap import dedent

from rust_terminal import native_calls
from slt_terminal import CTRL_ENTER, ESC, Terminal, click, fixture, native_payloads, private_json, wait_file


PIN_COUNT = 36
HUB_THREAD = "b-1"
REVIEW = "Review fixture schema"
FAILING = "Repair fixture CI"
MERGED = "Merged fixture cleanup"
ENABLED = "Fixture nightly sync"
DISABLED = "Fixture paused sync"
NOTE = "Keep this local note · café"
DRAFT = "Scratch draft · 日本語"


def build_profiles(directory):
    enabled = {
        "id": "fixture-on", "title": ENABLED, "projectId": "project-a",
        "threadId": None, "enabled": True, "schedule": {"type": "fixed_time", "timeOfDay": "14:37"},
        "nextRunAt": "2099-01-03T14:37:00.000Z",
    }
    primary = fixture(
        directory / "desk", stream=False, browseFixture=True, persistInitialState=True,
        scheduledTasks=[enabled, {**enabled, "id": "fixture-off", "title": DISABLED, "enabled": False}],
    )
    secondary = fixture(
        directory / "remote", stream=False, browseFixture=True,
        persistInitialState=True, environment_id="fixture-remote", scheduledTasks=False,
    )
    profiles = []
    observed_now = datetime.now(timezone.utc).isoformat()
    for paths, profile_id, label in [
        (primary, "fixture", "Desk T3"), (secondary, "remote", "Remote T3"),
    ]:
        profile = json.loads(paths["config"].read_text())["environments"][0]
        profile.update(id=profile_id, label=label)
        profiles.append(profile)
        subprocess.run(
            [profile["node"], profile["adapter"], "--config", profile["hostConfig"]],
            input=b"", check=True, capture_output=True, timeout=8,
        )
        native = json.loads(paths["native"].read_text())
        rows = native["projections"]
        hub = rows[HUB_THREAD]
        if paths == primary:
            # Keep the native requests inside the dashboard's relative freshness window.
            for key in ["thread-a", "thread-approval", "thread-question"]:
                rows[key]["thread"]["updatedAt"] = observed_now
                request = rows[key]["thread"].get("pendingRuntimeRequest")
                if request:
                    request["createdAt"] = observed_now
            for key in [f"{prefix}-{index}" for prefix, total in [("a", 4), ("b", 5)]
                        for index in range(1, total + 1)]:
                del rows[key]
            rows[HUB_THREAD] = hub
            for index in range(1, PIN_COUNT + 1):
                pin = deepcopy(hub)
                thread_id = f"shelf-{index:02}"
                pin["thread"].update(id=thread_id, title=f"Shelf pin {index:02}",
                                     pinOrderKey=f"a{index:02}", lineage={"rootThreadId": thread_id})
                # Shelf navigation only needs the exact native attach and an empty transcript.
                pin.update(visibleTurnItems=[], turnItems=[], runs=[])
                rows[thread_id] = pin
            # These still carry a native pin, and each has an older pending question.
            for rationale, fields in [
                ("snoozed", {"snoozedAt": observed_now, "snoozedUntil": "2099-01-03T14:37:00.000Z"}),
                ("archived", {"archivedAt": observed_now}),
                ("deleted", {"deletedAt": observed_now}),
                ("settled", {"settledOverride": "settled"}),
            ]:
                key = f"hidden-{rationale}"
                hidden = deepcopy(rows["thread-question"])
                hidden["thread"].update(id=key, title=key, pinnedAt=observed_now, pinOrderKey="0",
                                        lineage={"rootThreadId": key}, **fields)
                rows[key] = hidden
        else:
            native["projections"] = {HUB_THREAD: hub}
        private_json(paths["native"], native)

    private_json(primary["config"], {"version": 1, "environments": profiles})
    routing = directory / "hub-routing.json"
    private_json(routing, {
        "hubs": {
            "desk": {"name": "Desk hub", "pin": "Fixture hub 1", "project": "desk"},
            "remote": {"name": "Remote hub", "pin": "Fixture hub 1", "project": "remote"},
        },
        "projects": {
            "desk": {"id": "project-a", "environment": "fixture"},
            "remote": {"id": "project-a", "environment": "remote"},
        },
    })
    return primary, secondary, routing


def fake_github(directory):
    executable = directory / "gh"
    executable.write_text(f"#!{sys.executable}\n" + dedent(f"""\
        import json
        from pathlib import Path
        import sys
        import time

        root = Path(__file__).parent
        args = sys.argv[1:]
        with (root / "gh-calls.ndjson").open("a") as log:
            print(json.dumps(args), file=log)
        if len(args) < 6 or args[:5] != ["api", "--hostname", "github.com", "--method", "GET"]:
            sys.exit("Unexpected fixture gh invocation")
        if (root / "gh-offline").exists():
            sys.exit("network is unreachable")
        if args[5] == "user":
            # PTY startup and schedules must remain usable while this call is pending.
            while not (root / "gh-release").exists():
                time.sleep(0.01)
            print(json.dumps({{"login": "fixture-reviewer"}}))
        elif args[5] == "search/issues":
            query = next(arg for arg in args[6:] if arg.startswith("q="))
            if "repo:example/synthetic" not in query.split():
                sys.exit("Unexpected fixture repository scope")
            for qualifier, number, title in [
                ("review-requested:fixture-reviewer", 41, {REVIEW!r}),
                ("status:failure", 42, {FAILING!r}),
                ("merged:>=", 43, {MERGED!r}),
            ]:
                if qualifier in query:
                    total = 267 if number == 43 else 1
                    limit = int(next(arg.split("=")[1] for arg in args[6:] if arg.startswith("per_page=")))
                    items = [
                        {{
                            "repository_url": "https://api.github.com/repos/example/synthetic",
                            "number": number + offset,
                            "title": title if offset == 0 else f"Other merged change {{offset}}",
                        }}
                        for offset in range(min(total, limit))
                    ]
                    print(json.dumps({{"total_count": total, "incomplete_results": False, "items": items}}))
                    break
            else:
                sys.exit("Unexpected fixture GitHub query")
        else:
            sys.exit("Unexpected fixture GitHub endpoint")
        """), encoding="utf-8")
    executable.chmod(0o700)


def start(binary, primary, routing, *, view=None):
    root = routing.parent
    home = root / "home"
    home.mkdir(exist_ok=True, mode=0o700)
    return Terminal(
        binary, primary["config"], primary["state"], thread=None, profile="",
        columns=150, rows=40,
        view=view, environment={
            "HOME": str(home), "XDG_CONFIG_HOME": str(home / "config"),
            "XDG_CACHE_HOME": str(home / "cache"), "GH_CONFIG_DIR": str(home / "gh"),
            "PATH": str(root), "REX_BLOCK": "", "T3OXIDE_HUB_ROUTING": str(routing),
            "T3OXIDE_GITHUB_REPO": "example/synthetic", "TZ": "UTC",
            "GH_TOKEN": "", "GITHUB_TOKEN": "", "NODE_OPTIONS": "",
        },
    )


def dashboard_queue(binary, primary, secondary, routing):
    root = routing.parent
    terminal = start(binary, primary, routing)
    try:
        for label in ["Desk hub", "Remote hub", "Active implementation", "Question to answer",
                      "Permission needed", "Schedules ON", ENABLED, "14:37"]:
            terminal.wait(label)
        assert not (root / "gh-release").exists()
        terminal.wait("33 more pins")
        assert "hidden-snoozed" not in terminal.text
        assert "hidden-settled" not in terminal.text
        assert "hidden-archived" not in terminal.text
        assert "hidden-deleted" not in terminal.text
        assert DISABLED not in terminal.text
        assert REVIEW not in terminal.text
        assert any("Desk hub" in line and "Desk T3" in line for line in terminal.lines)
        assert any("Remote hub" in line and "Remote T3" in line for line in terminal.lines)
        assert native_calls(primary, "scheduledTasks.subscribe")
        wait_native_call(terminal, secondary, "scheduledTasks.subscribe")
        terminal.wait("Remote T3 · schedules unsupported")

        (root / "gh-release").touch()
        for label in ["2 running · Needs you 2 · PRs waiting 1 · Schedules ON 1",
                      "Pull requests", REVIEW, "CI failures", FAILING, "Recently merged (25 of 267)"]:
            terminal.wait(label)
        terminal.wait("2/2 online")
        for title in ["Active implementation", "Hidden child needle"]:
            agent_y = next(row for row, line in enumerate(terminal.lines) if f"◉ {title}" in line)
            line = terminal.lines[agent_y]
            assert "Desk T3" in line, terminal.text
            assert terminal.screen.buffer[agent_y][line.index("◉")].fg == "brightgreen"
        for heading in ["Needs you", "Pull requests", "Schedules ON", "Active agents"]:
            assert any(f"{heading} ─" in line for line in terminal.lines), terminal.text
        pr_y = next(row for row, line in enumerate(terminal.lines) if "Pull requests ─" in line)
        merged_y = next(row for row, line in enumerate(terminal.lines) if "Recently merged" in line)
        schedules_y = next(row for row, line in enumerate(terminal.lines) if "Schedules ON ─" in line)
        assert pr_y < merged_y < schedules_y, terminal.text
        assert "╭" in terminal.lines[pr_y] and "╮" in terminal.lines[pr_y]
        assert "╰" in terminal.lines[schedules_y - 1] and "╯" in terminal.lines[schedules_y - 1]
        assert terminal.text.count("Recently merged") == 1, terminal.text
        terminal.resize(54, 32)
        terminal.wait("2 run · 2 act · 1 PR · 1 ON")
        terminal.wait("F1 Actions")
        terminal.wait("F3 Browse")
        assert "Pull requests ─" in terminal.text, terminal.text
        terminal.resize(150, 40)
        terminal.wait("Pull requests ─")
        assert MERGED not in terminal.text
        click(terminal, "Recently merged")
        terminal.wait(MERGED)
        click(terminal, "Recently merged")
        assert MERGED not in terminal.text

        # Force the normal refresh while this process still owns its in-memory cache.
        (root / "gh-offline").touch()
        terminal.send(b"\x12")
        terminal.wait("Review requested cached")
        terminal.wait("PRs waiting –")
        terminal.wait(REVIEW)
        terminal.wait(FAILING)
        click(terminal, "Recently merged")
        terminal.wait(MERGED)
        assert terminal.close() == 0
    finally:
        (root / "gh-release").touch()
        terminal.close()

    cold = start(binary, primary, routing)
    try:
        cold.wait("GitHub is unreachable")
        cold.wait(ENABLED)
        assert REVIEW not in cold.text and FAILING not in cold.text and MERGED not in cold.text
        assert cold.close() == 0
    finally:
        cold.close()


def wait_native_call(terminal, paths, name, *, since=0):
    deadline = time.monotonic() + 8
    while time.monotonic() < deadline:
        calls = native_calls(paths, name)[since:]
        if calls:
            return calls[0]
        terminal.pump()
    raise AssertionError(f"Missing native call {name!r}\n{terminal.text}")


def dashboard_pins_and_hubs(binary, primary, secondary, routing):
    for fixture_paths, label in [(primary, "Desk hub"), (secondary, "Remote hub")]:
        prior = len(native_calls(fixture_paths, "orchestration.subscribeThread"))
        terminal = start(binary, primary, routing)
        try:
            terminal.wait("Desk hub")
            terminal.wait("Remote hub")
            click(terminal, label)
            terminal.wait("Inspect Fixture hub 1.")
            call = wait_native_call(terminal, fixture_paths, "orchestration.subscribeThread", since=prior)
            assert call["threadId"] == HUB_THREAD, call
            assert terminal.close() == 0
        finally:
            terminal.close()

    terminal = start(binary, primary, routing)
    try:
        terminal.wait("Shelf pin 01")
        assert "Shelf pin 36" not in terminal.text
        click(terminal, "more pins")
        first_page = re.findall(r"Shelf pin \d{2}", terminal.text)
        assert first_page == [f"Shelf pin {index:02}" for index in range(1, 10)], terminal.text
        click(terminal, "Next pins")
        assert "Previous pins" in terminal.text
        click(terminal, "Previous pins")
        assert re.findall(r"Shelf pin \d{2}", terminal.text) == first_page
        for _ in range((PIN_COUNT - 4) // 6):
            click(terminal, "Next pins")
        terminal.wait("Shelf pin 36")
        assert sum("Shelf pin" in line for line in terminal.lines) <= 9, terminal.text
        prior = len(native_calls(primary, "orchestration.subscribeThread"))
        click(terminal, "Shelf pin 36")
        call = wait_native_call(terminal, primary, "orchestration.subscribeThread", since=prior)
        assert call["threadId"] == "shelf-36", call
        assert terminal.close() == 0
    finally:
        terminal.close()


def focus_scratchpad(terminal, *, mini=False):
    terminal.wait("Scratchpad")
    row = next(index for index, line in enumerate(terminal.lines) if "Scratchpad" in line)
    terminal.click(6, row if mini else row + 2)


def scratchpad_roundtrip(binary, primary, secondary, routing):
    (routing.parent / "gh-offline").unlink()
    terminal = start(binary, primary, routing)
    try:
        terminal.wait("Scratchpad")
        click(terminal, "Scratchpad")
        terminal.wait("⌘B Backlog")
        terminal.wait("╭─────────╮")
        terminal.send(b"\x1b[98;9:1u\x1b[98;9:3u")
        terminal.wait("Backlog is empty")
        assert "╭─────────╮" not in terminal.text
        click(terminal, "Dashboard")
        terminal.wait("Active agents")
        assert "/backlog" not in terminal.text, terminal.text
        focus_scratchpad(terminal, mini=True)
        terminal.wait("/backlog · /pr · /find · /open")
        terminal.wait("^⏎ Run")
        assert "[ Run ]" not in terminal.text, terminal.text
        terminal.paste(DRAFT)
        wait_file(terminal, primary["state"], lambda state:
                  state.get("scratchpad", {}).get("draft", {}).get("text") == DRAFT)
        assert terminal.close() == 0
    finally:
        terminal.close()

    scratch = start(binary, primary, routing, view="scratchpad")
    try:
        scratch.wait(DRAFT)
        assert "╭" in scratch.lines[0] and "╮" in scratch.lines[0], scratch.text
        assert "/backlog" not in scratch.text, scratch.text
        click(scratch, DRAFT)
        scratch.wait("/backlog · /pr · /find · /open")
        scratch.send(b"\x01")  # Select the restored scratchpad draft.
        scratch.paste(f"/backlog {NOTE}")
        scratch.send(CTRL_ENTER)
        scratch.wait("Review and capture to Backlog")
        staged = json.loads(primary["state"].read_text())["scratchpad"]
        assert staged["entries"] == [], staged
        click(scratch, "Capture locally")
        scratch.wait(f"Note · {NOTE}")
        wait_file(scratch, primary["state"], lambda state:
                  [entry["text"] for entry in state["scratchpad"]["entries"]] == [NOTE]
                  and state["scratchpad"]["draft"]["text"] == "")
        assert scratch.close() == 0
    finally:
        scratch.close()

    launcher = start(binary, primary, routing)
    try:
        launcher.wait(REVIEW)
        focus_scratchpad(launcher, mini=True)
        launcher.paste("/backlog")
        launcher.send(CTRL_ENTER)
        launcher.wait(f"Note · {NOTE}")
        assert "╭" in launcher.lines[0] and "╮" in launcher.lines[0], launcher.text
        launcher.wait("Dashboard")
        replace_pointer(launcher, f"/pr merged {MERGED}")
        launcher.wait("Pull requests")
        launcher.wait(MERGED)
        launcher.wait("Recently merged: 25 of 267")
        launcher.send(ESC)

        prior = len(native_calls(primary, "orchestration.subscribeThread"))
        replace_pointer(launcher, "/find Question to answer")
        launcher.wait("Switch")
        launcher.send(b"\r")
        call = wait_native_call(launcher, primary, "orchestration.subscribeThread", since=prior)
        assert call["threadId"] == "thread-question", call
        assert launcher.close() == 0
    finally:
        launcher.close()

    scratch = start(binary, primary, routing, view="scratchpad")
    try:
        scratch.wait("/find Question to answer")
        prior = len(native_calls(secondary, "orchestration.subscribeThread"))
        replace_pointer(scratch, f"/open t3-thread://v2/fixture-remote/{HUB_THREAD}")
        scratch.wait("Inspect Fixture hub 1.")
        call = wait_native_call(scratch, secondary, "orchestration.subscribeThread", since=prior)
        assert call["threadId"] == HUB_THREAD, call
        assert scratch.close() == 0
    finally:
        scratch.close()


def replace_pointer(terminal, text):
    focus_scratchpad(terminal)
    terminal.send(b"\x01")
    terminal.paste(text)
    terminal.send(CTRL_ENTER)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    binary = parser.parse_args().binary.resolve()
    with tempfile.TemporaryDirectory(prefix="t3oxide-slice2-pty-") as directory:
        root = Path(directory)
        primary, secondary, routing = build_profiles(root)
        fake_github(root)
        dashboard_queue(binary, primary, secondary, routing)
        dashboard_pins_and_hubs(binary, primary, secondary, routing)
        scratchpad_roundtrip(binary, primary, secondary, routing)
        calls = [json.loads(line) for line in (root / "gh-calls.ndjson").read_text().splitlines()]
        assert calls and all(
            args[:5] == ["api", "--hostname", "github.com", "--method", "GET"]
            and args[5] in {"user", "search/issues"} for args in calls
        ), calls
        for paths in [primary, secondary]:
            assert not native_payloads(paths)
            assert not native_calls(paths, "orchestration.launchThread")
    print("Slice 2 PTY passed: dashboard queue, schedules, offline cache, pins, hubs and scratchpad")


if __name__ == "__main__":
    main()
