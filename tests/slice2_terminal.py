#!/usr/bin/env python3
"""Exercise Slice 2 through the SLT PTY and real companion with synthetic inputs.

Run with uv run --offline --no-project --with-requirements tests/requirements-pty.txt
python tests/slice2_terminal.py --binary target/debug/t3oxide.
"""
import argparse
from copy import deepcopy
from datetime import datetime, timedelta, timezone
import json
import re
from pathlib import Path
import subprocess
import sys
import tempfile
import time
from textwrap import dedent

from rust_terminal import native_calls
from slt_terminal import click_composer, draft_key, F3, CTRL_ENTER, DOWN, ESC, Terminal, click, fixture, native_payloads, private_json, wait_file


LOCAL_ICON = "\uf179" if sys.platform == "darwin" else "\uf17c"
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
    tomorrow = (datetime.now(timezone.utc) + timedelta(days=1)).replace(hour=14, minute=37, second=0, microsecond=0)
    enabled = {
        "id": "fixture-on", "title": ENABLED, "projectId": "project-a",
        "threadId": None, "enabled": True, "schedule": {"type": "fixed_time", "timeOfDay": "14:37"},
        "nextRunAt": tomorrow.isoformat(),
    }
    primary = fixture(
        directory / "desk", stream=False, browseFixture=True, persistInitialState=True,
        scheduledTasks=[enabled, *[
            {**enabled, "id": f"job-{i}", "title": f"Upcoming sync {i}",
             "nextRunAt": (tomorrow + timedelta(days=i)).isoformat()}
            for i in range(1, 5)
        ], {**enabled, "id": "fixture-off", "title": DISABLED, "enabled": False}],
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
            # Match the compact native watch receipt: a URL summary and an omitted output body.
            thread = rows["thread-a"]
            item = {"type": "dynamic_tool", "toolName": "watch_pull_request", "id": "watch",
                    "threadId": "thread-a", "runId": "run-thread-a", "status": "completed",
                    "input": {"url": "https://github.com/example/synthetic/pull/42"}, "outputOmitted": True}
            thread["visibleTurnItems"].append({"sourceThreadId": "thread-a", "sourceItemId": "watch",
                "visibility": "local", "position": 3, "item": item})
            thread["turnItems"].append(item)
            # A remote delegate can lack local lineage and a pin.
            rows["remote-delegate"] = deepcopy(rows["thread-a"])
            rows["remote-delegate"]["thread"].update(id="remote-delegate", title="Nested remote worker",
                delegatedFrom={"environmentId": "fixture-remote", "threadId": HUB_THREAD})
            step = deepcopy(rows["thread-review"])
            step["thread"].update(id="workflow-step", title="Worker: shard/0",
                                  lineage={"rootThreadId": "workflow-step", "parentThreadId": None,
                                           "relationshipToParent": None, "workflowStep": True})
            rows["workflow-step"] = step
            closed = deepcopy(rows["thread-question"])
            closed["thread"].update(id="child-question", title="Completed helper question", status="completed",
                activeRunId=None, lineage={"rootThreadId": "thread-a", "parentThreadId": "thread-a",
                                          "relationshipToParent": "subagent"})
            rows["child-question"] = closed
            # These still carry a native pin, and each has an older pending question.
            for rationale, fields in [
                ("snoozed", {"snoozedAt": observed_now, "snoozedUntil": (datetime.now(timezone.utc) + timedelta(hours=4)).isoformat()}),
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
        if len(args) < 6 or args[:4] != ["api", "--hostname", "github.com", "--method"]:
            sys.exit("Unexpected fixture gh invocation")
        if (root / "gh-offline").exists():
            sys.exit("network is unreachable")
        if args[4:6] == ["POST", "graphql"]:
            assert args[7].startswith("query={{") and "mutation" not in args[7]
            commit = {{"oid": "fixture-head", "statusCheckRollup": {{"state": "FAILURE"}}}}
            pr = {{"headRefOid": "fixture-head", "commits": {{"nodes": [{{"commit": commit}}]}}}}
            print(json.dumps({{"data": {{"p0": {{"pullRequest": pr}}}}}}))
        elif args[4] != "GET":
            sys.exit("Unexpected fixture method")
        elif args[5] == "user":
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
                ("is:open author:", 42, {FAILING!r}),
            ]:
                if qualifier in query:
                    total = 267 if number == 43 else 1
                    if number == 41 and (root / "no-reviews").exists():
                        total = 0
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


def start(binary, primary, routing, *, view=None, environment=None, thread=None):
    root = routing.parent
    home = root / "home"
    home.mkdir(exist_ok=True, mode=0o700)
    return Terminal(
        binary, primary["config"], primary["state"], thread=thread, profile="fixture" if thread else "",
        columns=150, rows=40,
        view=view, environment={
            "HOME": str(home), "XDG_CONFIG_HOME": str(home / "config"),
            "XDG_CACHE_HOME": str(home / "cache"), "GH_CONFIG_DIR": str(home / "gh"),
            "PATH": str(root), "REX_BLOCK": "", "T3OXIDE_HUB_ROUTING": str(routing),
            "T3OXIDE_GITHUB_REPO": "example/synthetic", "TZ": "UTC",
            "GH_TOKEN": "", "GITHUB_TOKEN": "", "NODE_OPTIONS": "",
            "T3OXIDE_LEAF": "", **(environment or {}),
        },
    )


def dashboard_queue(binary, primary, secondary, routing):
    root = routing.parent
    terminal = start(binary, primary, routing)
    try:
        for label in ["Desk hub", "Remote hub", "Active implementation", "Question to answer",
                      "Permission needed", "WEEK", "☾ 1"]:
            terminal.wait(label)
        assert not (root / "gh-release").exists()
        terminal.wait("28 more pins")
        assert "hidden-snoozed" not in terminal.text
        assert "hidden-settled" not in terminal.text
        assert "hidden-archived" not in terminal.text
        assert "hidden-deleted" not in terminal.text
        assert DISABLED not in terminal.text
        assert REVIEW not in terminal.text
        assert any("Desk hub" in line and f"{LOCAL_ICON}1" in line and "Desk T3" not in line for line in terminal.lines)
        assert any("Remote hub" in line and f"{LOCAL_ICON}2" in line and "Remote T3" not in line for line in terminal.lines)
        assert native_calls(primary, "scheduledTasks.subscribe")
        wait_native_call(terminal, secondary, "scheduledTasks.subscribe")
        assert ENABLED not in terminal.text
        terminal.wait("14:37")
        click(terminal, "WEEK")
        for label in [ENABLED, "14:37", "↑↓ scroll"]:
            terminal.wait(label)
        assert "Desk T3 · Desk T3" not in terminal.text
        terminal.send(b"\x1b[F")  # End reaches the remaining schedule details.
        for label in ["Upcoming sync 4", "Remote T3 · schedules unsupported"]:
            terminal.wait(label)
        assert DISABLED not in terminal.text
        terminal.send(ESC)

        (root / "gh-release").touch()
        for label in ["1 running · Needs you 2 · PRs waiting 1 · Schedules ON 5",
                      "Pull requests", REVIEW, "Open PRs", FAILING, "Recently merged (6 of 267)"]:
            terminal.wait(label)
        terminal.wait("2/2 online")
        assert "Hidden child needle" not in terminal.text and "Nested remote worker" not in terminal.text
        assert f"{LOCAL_ICON}1 Desk T3" in terminal.text and f"{LOCAL_ICON}2 Remote T3" in terminal.text
        line = next(line for line in terminal.lines if "◉ Active implementation" in line)
        assert "↳ 2" in line and f"{LOCAL_ICON}1" in line and "Desk T3" not in line
        assert "Completed helper question" not in terminal.text
        assert "Loaded" not in terminal.lines[1]
        for metric, color in [("1 running", "brightgreen"), ("Needs you", "brightbrown"),
                              ("PRs waiting", "brightgreen"), ("Schedules ON", "brightblue")]:
            x = terminal.lines[1].index(metric)
            assert terminal.screen.buffer[1][x].fg == color, (metric, terminal.screen.buffer[1][x])
        y = next(i for i, line in enumerate(terminal.lines) if FAILING in line)
        line = terminal.lines[y]
        assert re.search(r"synthetic#42 +Repair fixture CI", line), line
        assert "example/" not in line
        assert terminal.screen.buffer[y][line.rindex("●")].fg == "brightgreen"
        assert terminal.screen.buffer[y][line.index("×")].fg == "brightred"
        click(terminal, FAILING)
        terminal.wait("CI failed")
        terminal.wait("Open on GitHub")
        assert "Inspect PR in Leaf" not in terminal.text
        assert "My open PRs" not in terminal.text and "↑↓ scroll" not in terminal.text
        header = next(i for i, line in enumerate(terminal.lines) if FAILING in line and "×  │" in line)
        footer = next(i for i, line in enumerate(terminal.lines) if "Esc close" in line)
        assert sum(line.count(FAILING) for line in terminal.lines[header:footer]) == 1
        opener = root / ("open" if sys.platform == "darwin" else "xdg-open")
        opener.write_text(f"#!{sys.executable}\nimport sys, json\nfrom pathlib import Path\n"
                          "Path(__file__).with_name('system-browser.json').write_text(json.dumps(sys.argv[1:]))\n")
        opener.chmod(0o700)
        click(terminal, "Open on GitHub")
        wait_file(terminal, root / "system-browser.json",
                  lambda args: args == ["https://github.com/example/synthetic/pull/42"])
        days_y = next(i for i, line in enumerate(terminal.lines)
                      if all(day in line for day in ("Mo", "Tu", "We", "Th", "Fr", "Sa", "Su")))
        days = terminal.lines[days_y]
        start_day = re.search(r"\b(Mo|Tu|We|Th|Fr|Sa|Su)\b", days).start()
        assert "●" not in days[start_day:] and "│" in days[start_day:]
        assert terminal.lines[days_y + 1][start_day:].count("14:37") == 5
        assert "Upcoming sync" not in terminal.text
        click(terminal, "☾ 1")
        terminal.wait("hidden-snoozed")
        assert any("hidden-snoozed" in line and "4h" in line for line in terminal.lines)
        terminal.send(ESC)
        assert "hidden-snoozed" not in terminal.text
        for heading in ["Needs you", "Pull requests", "Active agents"]:
            assert any(f"{heading} ─" in line for line in terminal.lines), terminal.text
        pr_y = next(row for row, line in enumerate(terminal.lines) if "Pull requests ─" in line)
        merged_y = next(row for row, line in enumerate(terminal.lines) if "Recently merged" in line)
        schedules_y = next(row for row, line in enumerate(terminal.lines) if "WEEK" in line)
        assert pr_y < merged_y < schedules_y, terminal.text
        assert "╭" in terminal.lines[pr_y] and "╮" in terminal.lines[pr_y]
        assert any("╯" in line for line in terminal.lines[merged_y:schedules_y])
        assert terminal.text.count("Recently merged") == 1, terminal.text
        terminal.resize(54, 44)
        terminal.wait("1 run · 2 act · 1 PR · 5 ON")
        terminal.wait("F1 Actions")
        terminal.wait("F3 Threads")
        assert "Pull requests ─" in terminal.text, terminal.text
        terminal.resize(150, 40)
        terminal.wait("Pull requests ─")
        assert "#43" not in terminal.text
        click(terminal, "Recently merged")
        terminal.wait("#43")
        y = next(i for i, line in enumerate(terminal.lines) if "#43" in line)
        assert terminal.screen.buffer[y][terminal.lines[y].rindex("●")].fg == "brightmagenta"
        assert sum("Other merged change" in line for line in terminal.lines) == 5
        click(terminal, "Recently merged")
        assert "#43" not in terminal.text

        (root / "no-reviews").touch()
        terminal.send(b"\x12")
        terminal.wait("PRs waiting 0")
        assert FAILING in terminal.text and REVIEW not in terminal.text
        assert terminal.screen.buffer[1][terminal.lines[1].index("PRs waiting")].fg == "white"

        # Force the normal refresh while this process still owns its in-memory cache.
        (root / "gh-offline").touch()
        terminal.send(b"\x12")
        terminal.wait("Review requested cached")
        terminal.wait("PRs waiting –")
        terminal.wait(FAILING)
        click(terminal, "Recently merged")
        terminal.wait("#43")
        assert terminal.close() == 0
    finally:
        (root / "gh-release").touch()
        terminal.close()

    cold = start(binary, primary, routing)
    try:
        (root / "no-reviews").unlink()
        cold.wait("GitHub is unreachable")
        cold.wait("WEEK")
        click(cold, "WEEK")
        cold.wait(ENABLED)
        assert REVIEW not in cold.text and FAILING not in cold.text and MERGED not in cold.text
        cold.send(ESC)
        click(cold, "☾ 1")
        prior = len(native_calls(primary, "orchestration.subscribeThread"))
        click(cold, "hidden-snoozed")
        call = wait_native_call(cold, primary, "orchestration.subscribeThread", since=prior)
        assert call["threadId"] == "hidden-snoozed", call
        assert cold.close() == 0
    finally:
        cold.close()


def transcript_cards(binary, primary, routing):
    terminal = start(binary, primary, routing)
    try:
        terminal.wait("Active implementation")
        click(terminal, "Active implementation")
        terminal.wait("Pull request · Watch pull request")
        y = next(i for i, line in enumerate(terminal.lines) if "Watch pull request" in line)
        assert "▸" not in terminal.lines[y] and "▾" not in terminal.lines[y]
        url = "https://github.com/example/synthetic/pull/42"
        terminal.wait_bytes(b"\x1b]8;;" + url.encode())
        assert url in terminal.text and "…" in terminal.lines[y + 3]
        assert "Excerpt" not in terminal.text and "Expand" not in terminal.text
        tool = next(line for line in terminal.lines if "⚒" in line)
        assert tool.count("▸") == 1
        click(terminal, "▸")
        terminal.wait("fixture tests passed")
        assert next(line for line in terminal.lines if "⚒" in line).count("▾") == 1
        terminal.send(b"\x1bOQ")  # F2 opens the full Needs you list.
        terminal.wait("Question to answer")
        assert "Completed helper question" not in terminal.text and "hidden-snoozed" not in terminal.text
        terminal.send(ESC)
        terminal.send(b"\x1bOR")  # F3 opens Threads in this conversation.
        click(terminal, "PROJECTS (")
        terminal.wait("Failed fixture")
        for hidden in ["Worker: shard", "Hidden child", "Nested remote", "Completed helper", "Settled work",
                       "hidden-snoozed", "hidden-archived", "hidden-deleted", "hidden-settled"]:
            assert hidden not in terminal.text, hidden
        assert terminal.close() == 0
    finally:
        terminal.close()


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
        assert first_page == [f"Shelf pin {index:02}" for index in range(1, 15)], terminal.text
        click(terminal, "Next pins")
        assert "Previous pins" in terminal.text
        click(terminal, "Previous pins")
        assert re.findall(r"Shelf pin \d{2}", terminal.text) == first_page
        for _ in range((PIN_COUNT - 9) // 6):
            click(terminal, "Next pins")
        terminal.wait("Shelf pin 36")
        assert sum("Shelf pin" in line for line in terminal.lines) <= 14, terminal.text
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
        terminal.wait("2/2 online")
        terminal.wait(REVIEW)
        terminal.wait("Scratchpad")
        click(terminal, "Scratchpad")
        terminal.wait("⌘B Backlog (0)")
        count_y = next(i for i, line in enumerate(terminal.lines) if "⌘B Backlog (0)" in line)
        empty_color = terminal.screen.buffer[count_y][terminal.lines[count_y].index("(0)")].fg
        body = terminal.lines[count_y + 2:-1]
        assert not any("/" in line or "\\" in line for line in body), terminal.text
        terminal.send(b"\x1b[98;9:1u\x1b[98;9:3u")
        terminal.wait("Backlog is empty")
        assert not any(line.count("/") + line.count("\\") > 10 for line in terminal.lines)
        click(terminal, "Dashboard")
        terminal.wait("Active agents")
        assert "/backlog" not in terminal.text, terminal.text
        focus_scratchpad(terminal, mini=True)
        terminal.wait("/backlog · /board · /pr · /find · /open")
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
        scratch.wait("/backlog · /board · /pr · /find · /open")
        scratch.send(b"\x01")  # Select the restored scratchpad draft.
        scratch.paste(f"/backlog {NOTE}")
        scratch.send(CTRL_ENTER)
        scratch.wait("Review and capture to Backlog")
        staged = json.loads(primary["state"].read_text())["scratchpad"]
        assert staged["entries"] == [], staged
        click(scratch, "Capture locally")
        scratch.wait(f"Note · {NOTE}")
        scratch.wait("⌘B Backlog (1)")
        count_y = next(i for i, line in enumerate(scratch.lines) if "⌘B Backlog (1)" in line)
        assert scratch.screen.buffer[count_y][scratch.lines[count_y].index("(1)")].fg != empty_color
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



def optional_leaf(binary, primary, routing):
    root = routing.parent
    program = root / "leaf ; with spaces"
    argv_log = root / "leaf-argv.json"
    program.write_text(f"#!{sys.executable}\n" + dedent("""\
        import json, sys
        from pathlib import Path
        root = Path(__file__).parent
        args = sys.argv[1:]
        if "--result" in args:
            Path(args[2]).write_text(json.dumps({"outcome":"sent", "verdict":"request_changes",
                "text":"Review the last step."}))
        (root / "leaf-argv.json").write_text(json.dumps(args))
        """))
    program.chmod(0o700)
    env = {"T3OXIDE_LEAF": str(program)}
    for present in (False, True):
        if present:
            (root / "leaf").symlink_to(program)
        scratch = start(binary, primary, routing, view="scratchpad")
        try:
            replace_pointer(scratch, "/board Release notes")
            if present:
                args = wait_file(scratch, argv_log, lambda value: value[0] == "board")
                path = Path(args[1])
                assert len(args) == 2 and path.is_absolute() and path.name == "Release notes.excalidraw"
                assert path.parent.parent == primary["state"].parent and json.loads(path.read_text())["elements"] == []
                scratch.wait("Scratchpad")
            else:
                scratch.wait("Board needs optional Leaf")
                replace_pointer(scratch, "/backlog")
                scratch.wait("Backlog")
        finally:
            scratch.close()

    url = "https://github.com/example/synthetic/pull/42"
    thread = "thread-a"
    key = draft_key("fixture-env", thread)
    terminal = start(binary, primary, routing, environment=env, thread=thread)
    try:
        click_composer(terminal)
        original = "Keep this draft."
        terminal.paste(original)
        wait_file(terminal, primary["state"], lambda state: state["drafts"].get(key) == original)
        click(terminal, "PR actions")
        click(terminal, "Inspect PR in Leaf")
        wait_file(terminal, argv_log, lambda args: args == ["pr", url])
        click(terminal, "PR actions")
        click(terminal, "Review PR in Leaf")
        args = wait_file(terminal, argv_log, lambda args: args[0] == "review")
        assert args == ["review", "--result", args[2], url]
        terminal.wait("Insert review into draft")
        assert json.loads(primary["state"].read_text())["drafts"][key] == original
        # The result survives a restart and an unrelated writable conversation.
        terminal.send(ESC)
    finally:
        terminal.close()

    native = json.loads(primary["native"].read_text())
    source = native["projections"]["thread-review"]
    plan = {"id":"plan-a", "threadId":"thread-review", "type":"proposed_plan", "streaming":False,
            "updatedAt":"2026-01-02T00:00:00Z", "status":"completed", "markdown":"Plan preview"}
    source["visibleTurnItems"] = [{"sourceThreadId":"thread-review", "sourceItemId":"plan-a",
                                    "position":0, "item":plan}]
    full = "Exact plan\n" + ("- Full step\n" * 2500) + "FINAL STEP\n"
    source["turnItems"] = [{**plan, "markdown":full}]
    private_json(primary["native"], native)
    terminal = start(binary, primary, routing, environment=env, thread="thread-review")
    try:
        terminal.wait("Plan preview")
        terminal.send(b"\x10leaf-returns\r")
        terminal.wait("No returned Leaf reviews")
        terminal.send(ESC)
        click(terminal, "Review plan in Leaf")
        args = wait_file(terminal, argv_log, lambda args: args[0] == "plan")
        result = Path(args[2])
        assert args == ["plan", "--result", str(result), str(result.with_name("plan.md"))]
        assert result.with_name("plan.md").read_text() == full
        terminal.wait("Insert review into draft")
        assert json.loads(primary["state"].read_text())["drafts"][key] == original
    finally:
        terminal.close()

    terminal = start(binary, primary, routing, environment=env, thread=thread)
    try:
        terminal.wait(original)
        terminal.send(b"\x10leaf-returns\r")
        click(terminal, "Insert review into draft")
        expected = original + "\n\nReview the last step."
        wait_file(terminal, primary["state"], lambda state: state["drafts"][key] == expected)
        header = b"diff --git a/src/main.rs b/src/main.rs\n--- a/src/main.rs\n+++ b/src/main.rs\n@@ -1 +1 @@\n"
        for scope, hunk in [("working tree", b"-old()\n+new()\n"), ("branch range", b"-base()\n+old()\n")]:
            argv_log.unlink(missing_ok=True)
            terminal.send(b"\x10review\r")
            terminal.wait("Review working tree in Leaf")
            if scope == "branch range":
                terminal.send(DOWN)
            click(terminal, f"Review {scope} in Leaf")
            args = wait_file(terminal, argv_log, lambda args: "--patch" in args)
            result = Path(args[2])
            assert args == ["review", "--result", str(result), "--patch", str(result.with_name("change.patch"))]
            assert result.with_name("change.patch").read_bytes() == header + hunk
            terminal.wait("Keep for later")
            terminal.send(ESC)
    finally:
        terminal.close()


def rex_pr_actions(binary, primary, routing):
    root = routing.parent
    rex = root / "rex"
    block = "block:12345678-1000-4000-8000-0123456789ab"
    session = "fixture-session"
    window = "fixture-window"
    rex.write_text(f"#!{sys.executable}\n" + dedent(f"""\
        import json, os, sys
        from pathlib import Path
        root = Path(__file__).parent
        args = sys.argv[1:]
        if "open" in args:
            (root / "browser.json").write_text(json.dumps(args[args.index("open"):]))
        elif "target.resolve" in args:
            print(json.dumps({{"results":[{{"target":{{"session_id":{session!r}, "window_id":{window!r}, "block_id":{block!r}}}}}]}}))
        elif "session.new_layer" in args:
            (root / "layer.json").write_text(args[-1])
            print(json.dumps({{"block_ids":["fixture-leaf"]}}))
        elif "wait" in args:
            assert "--json" in args
            if os.environ["FIXTURE_REX_WAIT"] == "child-exit":
                print(json.dumps({{"exit_code":3, "error":"exit status 3"}}))
            sys.exit(3)
        else:
            sys.exit(1)
        """))
    rex.chmod(0o700)
    env = {"REX_BLOCK":block, "REX_BIN_DIR":str(root), "REX_SERVER":"unix:///fixture.sock",
           "T3OXIDE_LEAF":str(root / "leaf ; with spaces")}
    terminal = start(binary, primary, routing, environment=env)
    try:
        click(terminal, FAILING)
        click(terminal, "Open on GitHub")
        url = "https://github.com/example/synthetic/pull/42"
        wait_file(terminal, root / "browser.json", lambda args: args == ["open", "--", url])
        click(terminal, FAILING)
        click(terminal, "Inspect PR in Leaf")
        layer = wait_file(terminal, root / "layer.json", lambda item: item["session_id"] == session)
        opts = layer["layout"]["block"]["options"]
        assert layer["window_id"] == window and opts["shell"] == "none"
        assert opts["command"] == [env["T3OXIDE_LEAF"], "pr", url]
    finally:
        terminal.close()

    rex_wait_reports_child_and_transport_failures(binary, primary, routing, env)


def rex_wait_reports_child_and_transport_failures(binary, primary, routing, env):
    # Both processes exit with status 3. Only the child case emits an exit event.
    for mode, notice in [("child-exit", "Leaf exited with exit status: 3"),
                         ("missing-block", "Rex wait failed with exit status: 3")]:
        terminal = start(binary, primary, routing,
                         environment={**env, "FIXTURE_REX_WAIT": mode}, thread="thread-a")
        try:
            click(terminal, "PR actions")
            click(terminal, "Review PR in Leaf")
            terminal.wait(notice)
            assert "Insert review into draft" not in terminal.text
            if mode == "missing-block":
                assert "Leaf exited" not in terminal.text
        finally:
            terminal.close()


def context_and_files(binary, root):
    name = "docs/日本語 file.md"
    mention = f'@"{name}" '
    popup_only = "docs/second-match.md"
    paths = fixture(root / "rail-files", stream=False, persistInitialState=True,
                    environment_id="remote-files", filePaths=[name, popup_only])
    local = fixture(root / "other-worktree", stream=False, filePaths=["wrong-host.md"])
    profile = json.loads(paths["config"].read_text())["environments"][0]
    subprocess.run([profile["node"], profile["adapter"], "--config", profile["hostConfig"]],
                   input=b"", check=True, capture_output=True)
    native = json.loads(paths["native"].read_text())
    thread = native["projections"]["thread-question"]
    thread["thread"].update(worktreePath="/remote/worktrees/question", pullRequests=[{
        "url": "https://github.com/example/synthetic/pull/42", "number": 42,
        "repository": "example/synthetic", "snapshot": {"title": "Linked fix", "checksState": "passing"},
    }])
    for body in [
        {"type": "proposed_plan", "markdown": "Test the native plan", "streaming": False},
        {"type": "checkpoint", "files": [{"path": "src/fixture.rs", "kind": "modified"}]},
    ]:
        item = {**body, "id": body["type"], "threadId": "thread-question", "status": "completed"}
        thread["visibleTurnItems"].append({"sourceThreadId": "thread-question", "sourceItemId": item["id"],
            "position": len(thread["visibleTurnItems"]), "item": item})
        thread["turnItems"].append(item)
    private_json(paths["native"], native)
    environments = json.loads(local["config"].read_text())["environments"]
    private_json(paths["config"], {"version": 1, "environments": [*environments, {**profile, "id": "remote"}]})
    key = draft_key("remote-files", "thread-question")
    term = Terminal(binary, paths["config"], paths["state"], thread="thread-question",
                    profile="remote", columns=165, rows=40)
    try:
        labels = ["Pending request", "Proposed plan", "Linked PR", "Checkpoint / files"]
        for label in labels + ["CI passing"]:
            term.wait(label)
        positions = [next(i for i, line in enumerate(term.lines) if label in line) for label in labels]
        assert positions == sorted(positions), term.text
        term.send(b"prefix @doc")
        term.wait(name)
        term.send(b"\r")
        wait_file(term, paths["state"], lambda state: state["drafts"].get(key) == "prefix " + mention)
        assert native_calls(paths, "projects.searchEntries")[-1] == {
            "cwd": "/remote/worktrees/question", "query": "doc", "kind": "file", "limit": 16}
        term.send(b"@alt")
        term.wait(popup_only)
        term.paste("literal\n@pasted")
        draft = "prefix " + mention + "@altliteral\n@pasted"
        wait_file(term, paths["state"], lambda state: state["drafts"].get(key) == draft)
        assert popup_only not in term.text
        term.send(b" @cancel")
        term.wait(popup_only)
        term.send(ESC)
        assert popup_only not in term.text
        term.send(b"!")
        draft += " @cancel!"
        wait_file(term, paths["state"], lambda state: state["drafts"].get(key) == draft)
        term.send(ESC)
        term.send(b"\x1b[17~")
        term.wait("F6 Show context")
        assert "Thread context" not in term.text
        term.send(b"\x1b[17~")
        term.wait("Thread context")
        term.send(F3)
        term.wait("F3 Hide Threads")
        term.resize(150, 40)
        assert "Thread context" not in term.text
        term.send(F3)
        term.wait("Thread context")
        term.resize(120, 40)
        assert "Thread context" not in term.text
        term.resize(165, 40)
        term.wait("Thread context")
        y = next(i for i, line in enumerate(term.lines) if "Review" in line[-32:])
        term.click(term.columns - 32 + term.lines[y][-32:].index("Review") + 1, y + 1)
        term.wait("What should happen next?")
        term.wait("Continue")
        term.resize(100, 34)
        term.wait("Continue")
        term.resize(165, 40)
        term.wait("Continue")
        term.send(ESC)
        assert json.loads(paths["state"].read_text())["drafts"][key] == draft
        assert not native_calls(local, "projects.searchEntries") and not native_payloads(paths)
    finally:
        term.close()

    old = fixture(root / "older-files-host", stream=False, fileSearch=False, filePaths=[name])
    term = Terminal(binary, old["config"], old["state"])
    try:
        term.wait("Ready for review")
        term.send(b"literal @query")
        wait_file(term, old["state"], lambda state:
                  state["drafts"].get(draft_key("fixture-env", "thread-a")) == "literal @query")
        assert not native_calls(old, "projects.searchEntries") and name not in term.text
    finally:
        term.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    binary = parser.parse_args().binary.resolve()
    with tempfile.TemporaryDirectory(prefix="t3oxide-slice2-pty-") as directory:
        root = Path(directory)
        context_and_files(binary, root)
        primary, secondary, routing = build_profiles(root)
        fake_github(root)
        dashboard_queue(binary, primary, secondary, routing)
        transcript_cards(binary, primary, routing)
        dashboard_pins_and_hubs(binary, primary, secondary, routing)
        scratchpad_roundtrip(binary, primary, secondary, routing)
        optional_leaf(binary, primary, routing)
        rex_pr_actions(binary, primary, routing)
        calls = [json.loads(line) for line in (root / "gh-calls.ndjson").read_text().splitlines()]
        assert calls and all(
            args[:4] == ["api", "--hostname", "github.com", "--method"]
            and ((args[4] == "GET" and args[5] in {"user", "search/issues"})
                 or (args[4:6] == ["POST", "graphql"] and args[7].startswith("query={")
                     and "mutation" not in args[7])) for args in calls
        ), calls
        for paths in [primary, secondary]:
            assert not native_payloads(paths)
            assert not native_calls(paths, "orchestration.launchThread")
    print("Slice 2 PTY passed: contextual rail, host file completion, dashboard, Scratchpad, boards, browser open and optional Leaf review returns")


if __name__ == "__main__":
    main()
