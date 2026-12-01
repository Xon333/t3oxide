"""Run the Loupe v1.8.0 report contract on a disposable copy of its schema fixture."""
import argparse
from contextlib import closing
import json
from pathlib import Path
import sqlite3
import subprocess
from tempfile import TemporaryDirectory

FIXTURE = Path(__file__).parent / "fixtures" / "loupe-activity.json"
NOW_MS = "1794398640000"  # 2026-11-11 12:04 UTC, inside the fixture's report week.
PRIVATE = ("ARG_FIXTURE", "OUTPUT_FIXTURE", "SECRET_FIXTURE", "PROMPT_FIXTURE", "RESULT_FIXTURE")


def populate(db, projection):
    thread = projection["thread"]
    thread_id = thread["id"]

    def put(table, payload, **columns):
        columns.update(thread_id=thread_id, payload_json=json.dumps(dict(payload, threadId=thread_id)))
        fields = ", ".join(columns)
        params = ", ".join("?" for _ in columns)
        db.execute(f"INSERT INTO orchestration_v2_projection_{table} ({fields}) VALUES ({params})",
                   tuple(columns.values()))

    created = projection["runs"][0]["requestedAt"]
    put("threads", dict(thread, createdAt=created, updatedAt=created), project_id=thread["projectId"],
        title=thread["title"], default_provider="codex", runtime_mode="default",
        interaction_mode="default", created_at=created, updated_at=created)
    for run in projection["runs"]:
        put("runs", dict(run, providerInstanceId="codex"), run_id=run["id"], ordinal=run["ordinal"],
            provider="codex", status=run["status"], requested_at=run["requestedAt"],
            completed_at=run["completedAt"])
    for ordinal, item in enumerate(projection["turnItems"], start=1):
        put("turn_items", item, turn_item_id=item["id"], run_id=item["runId"], ordinal=ordinal,
            type=item["type"], status=item["status"], updated_at=item["updatedAt"],
            node_id=item.get("nodeId"))
        if item["type"] == "assistant_message":
            put("messages", item, message_id=item["messageId"], run_id=item["runId"], role="assistant",
                streaming=0, created_at=item["updatedAt"], updated_at=item["updatedAt"])
    for agent in projection["subagents"]:
        put("subagents", agent, subagent_id=agent["id"], run_id=agent["runId"], provider="codex",
            parent_node_id=agent["parentNodeId"], child_thread_id=agent["childThreadId"],
            origin=agent["origin"], status=agent["status"], started_at=agent["startedAt"],
            completed_at=agent["completedAt"], updated_at=agent["startedAt"])
    for request in projection["runtimeRequests"]:
        item = next(i for i in projection["turnItems"] if i.get("requestId") == request["id"])
        node_id = request["nodeId"]
        put("nodes", {"id": node_id, "runId": item["runId"]}, node_id=node_id, run_id=item["runId"],
            root_node_id=node_id, kind="runtime_request", status="waiting")
        put("runtime_requests", request, runtime_request_id=request["id"], node_id=node_id,
            kind=request["kind"], status=request["status"], created_at=request["createdAt"])


def check(binary, schema, folder):
    database = folder / "fixture.sqlite"
    with closing(sqlite3.connect(database)) as db:
        with db:
            db.executescript(schema.read_text())
            for projection in json.loads(FIXTURE.read_text()).values():
                populate(db, projection)

    def report(*options):
        result = subprocess.run(
            [binary, "--db", database, "--now-ms", NOW_MS, *options], check=True,
            text=True, capture_output=True, timeout=30,
            env={"HOME": str(folder), "T3CODE_HOME": str(folder / "empty"), "TZ": "UTC",
                 "LOUPE_NO_CACHE": "1", "PATH": "/usr/bin:/bin"},
        )
        for marker in PRIVATE:
            assert marker not in result.stdout + result.stderr, (options, marker)
        return json.loads(result.stdout)

    trace = report("--trace", "resume", "--json")
    assert [(r["id"], r["continuation"]) for r in trace["runs"]] == [("first", False), ("resume", True)]
    tools = [s for s in trace["spans"] if s["kind"] == "tool"]
    assert [(s["key"], s["label"], s["end"] - s["start"]) for s in tools] == [("timed", "cargo", 60000)]
    delegates = [s for s in trace["spans"] if s["kind"] == "delegate"]
    assert [(s["key"], s["delegate"]["child_thread"]) for s in delegates] == [("dispatch", "child")]
    status = report("--status")
    assert status["openAsks"] == 1 and status["estimatedAsks"] == 1, status
    asks = [(a["state"], a["openAsks"], a["estimatedAsks"]) for a in status["agents"]]
    assert sorted(asks) == [("running", 0, 1), ("waiting", 1, 0)], asks
    assert trace["title"] == "LABEL_FIXTURE"
    assert any(agent["title"] == "LABEL_FIXTURE" for agent in status["agents"])
    tools_report = report("--tools", "--this-week", "--json")
    recap = report("--recap", "--this-week", "--json")
    assert tools_report["calls"] == 1 and tools_report["programs"][0]["name"] == "cargo"
    assert recap["threads"] == 2 and recap["runs"] == 3
    assert "LABEL_FIXTURE" not in json.dumps([tools_report, recap])
    print("Trace, status, Tools and Recap passed on the synthetic task.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path, help="Loupe v1.8.0 loupe-term executable")
    parser.add_argument("schema", type=Path, help="Loupe v1.8.0 t3-schema-main-096.sql fixture")
    args = parser.parse_args()
    with TemporaryDirectory() as work:
        check(args.binary.resolve(), args.schema, Path(work))
