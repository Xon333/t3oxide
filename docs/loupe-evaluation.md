# Loupe and the terminal Activity view

**Run Loupe alongside t3oxide for host-local diagnostics and historical reports.** For t3oxide, the first useful addition is a read-only task trace in F5 Activity. A person could see which run resumed, which delegate worked, and which recorded step took time, then open the source item. The trace requires a new, optional companion read. [Issue #16](https://github.com/Xon333/t3oxide/issues/16)

The comparison uses Loupe v1.8.0 and t3oxide `082c6f7`. The current client opens Activity for one exact thread and reads earlier pages through its authenticated companion. Each page carries up to 24 activity items within 24 KiB. It can include command arguments and omit clocks even when T3 recorded them. [Loupe release][release] · [Activity projection](../adapter/activity.mjs) · [Client architecture](architecture.md)

## Product decisions

| Loupe area | Fit with t3oxide | Decision and maintenance cost |
| --- | --- | --- |
| Agent tree, project and thread scopes, shared activity lane | Browse already has native lineage, pins, Needs you and paged metadata. Loupe can show recorded remote delegates and unknown parents. | Adapt folding and source drill-down in SLT. Count children from native family metadata. A shared time axis requires clocks and coverage for every displayed source. |
| Recorded asks, prose estimates and stalls | Loupe distinguishes open asks from inferred questions. Quiet time can also mean model work or a long tool call. An open request can coexist with a running agent. | Keep estimates and stall thresholds in Loupe. t3oxide forms require a native offer with an ID, revision and supported response. An inferred wait can never admit Answer or Stop. |
| Live refresh and terminal output | Loupe polls SQLite's change counter, reads event sequences for dirty threads and falls back to a snapshot. Its presenter diffs cell grids. | Reuse the fallback rule. The companion already sends snapshots and revision-bound deltas. SLT owns input, wakes and drawing. Importing Loupe's poller or presenter would add a second refresh or terminal loop. |
| Trace, delegates and task recap | Loupe follows continuation runs, shows overlapping calls and separates observed model output from inferred time. Its final trace recaps a single task. The Recap report covers a week or month. | Propose a trace for the selected task. Reuse interval math and overlap cases only once the adapter can supply the inputs. Each new native span kind needs a projection and a fixture. |
| Insights, Tools, weekly/monthly Recap and JSON reports | Period totals need history beyond the bounded window. Loupe can cache finished-run facts on supported Linux filesystems. | Run these reports in Loupe. A partial Activity page cannot supply a week, an end-of-task total or a comparable fleet-wide rate. Keep a period report deferred until T3 offers bounded aggregate reads. |
| Themes, calm mode, status watcher and Omarchy widget | Loupe offers quiet motion, compact layouts and a change-only status stream for its QML bar. t3oxide uses SLT themes and publishes Rex OSC 7501 status. | Adapt stable selection, quiet updates and explicit missing values. Keep the widget, Hyprland window following and Omarchy usage meters with Loupe. A second status publisher would duplicate Rex notifications. |
| Telemetry and storage | Telemetry Check inspects local configuration on Linux and macOS. Storage measures allocated blocks and free space on Linux. An explicit fixture database skips live host inspection. | Keep both in Loupe. t3oxide's doctor covers companion connectivity. Remote filesystem scans, policy discovery and storage attribution would add host permissions and separate OS maintenance. |
| Open, launch and nudge | Loupe opens T3 links and can start or send through the native CLI after confirmation. Its demo and explicit database modes disable those writes. | Use the existing source inspector for Activity drill-down. Launch, send, answers and Stop enter the reviewed native flow with its durable operation ID and receipt. No new mutation is needed. |

[Dashboard and reports][features] · [Refresh, diagnostics, handoffs and platform limits][how] · [Native operations and recovery](state-recovery.md)

## Proposed companion contract

1. **Read one task.** Negotiate an optional read capability in the companion handshake. Request the selected thread and run on the verified environment. Resolve the host through the existing local process or SSH route. An older host keeps ordinary Activity. Loupe's local reader sees the remote state recorded on that host. Read a remote thread through its own authenticated companion to inspect the source.
2. **Preserve source identity.** Carry native environment, source thread, run and item IDs as separate fields. Key an item by environment, source thread and item ID. A later run association can update that row. A provider child may lack an app run. Preserve that absence. Restore selection by identity after reorder or reconnect. Resolve a remote delegate only against its named environment. Show an unresolved reference when the target is unavailable.
3. **Prove continuation.** Use explicit native relations such as `restartContinuationOfRunId` or a correlated delegated completion with `parentRunId`. Loupe also uses `workStartedAt` or a completion marker and run order. A timestamp or adjacent run alone cannot identify a predecessor for a cross-host drill-down. Leave a missing parent link open.
4. **Describe timing and coverage.** For a run, return native `requestedAt`, `startedAt` and `completedAt` when present. For an item, return its available start and completion fields. Measure queue time from request to start. For a live open span, label elapsed time as provisional. Show **timing unavailable** for missing or reversed endpoints in a finished span. Count it once and exclude it from duration totals. `updatedAt` validates an item revision and `observedAt` dates a read.
5. **Account for overlap.** Within a measured run, count the union of blocking human waits first, then tool intervals outside those waits. A message-answerable question may stay open while the run works. Show observed model activity separately from unaccounted time. Display delegates on their own lanes. Adding their durations to the parent's elapsed time would double-count parallel work.
6. **Bound updates.** Use the Activity row/byte limits and the companion frame limit. Return a partial flag and an opaque cursor for another explicit read. A revision gap or reconnect discards the old base, obtains a fresh snapshot and waits for synchronization. Cancel superseded reads. Mark an unavailable host or truncated interval range on screen. Totals apply only to the covered window.

For example, the proposed detail view on environment `env-a` would retain this untimed item. Its source IDs let the operator inspect it even though it contributes no duration.

```json
{"sourceThreadId":"root","runId":"resume","itemId":"shell","kind":"command_execution",
 "startedAt":null,"completedAt":null,"timing":"unavailable"}
```

Use a separate, allowlisted host projection for aggregates. Return enumerated kinds and states, counts, coverage and validated times. Exact source IDs belong in the interactive drill-down. Exclude titles, dynamic tool names, summaries, paths, command arguments, provider output and secrets from exported totals, errors and logs. For a selected item, pass the view thread, source thread, item ID and displayed revision to the companion inspector. On a stale revision, refresh the offer. A report never supplies an answer, approval or replay. [Native run and item fields][native] · [Authenticated reads and exact inspection](../adapter/t3.mjs) · [Projection and reconnect](architecture.md#verified-transport)

## What the fixture showed

Both readers used the same synthetic parent, continuation and waiting child. The parent had one command with a 60-second interval, a second command with no endpoints, and a question in assistant prose. The child had one formal input request. [Fixture](../tests/fixtures/loupe-activity.json)

| Observation | Result |
| --- | --- |
| Timing | Both root commands reached t3oxide Activity. Neither row carried start or completion. Loupe Trace joined `first` and `resume`, timed `timed` at 60 seconds and linked `dispatch` to `child`. The untimed `shell` was absent from its tool spans. Tools counted one command. |
| Formal versus inferred | Loupe status counted one open ask and one estimated ask. The companion exposed an actionable offer only on the child. Reading the parent's prose created no offer. |
| Identity and reconnect | Two companion peers reused identical thread, run and item IDs with different tool outcomes. After disconnect the child kept its IDs and offer revision. The old subscription's completion marker could not make the new view live. |
| Privacy | Loupe Trace, status, Tools and Recap kept the argument, output, prompt, result and synthetic secret markers out of stdout and stderr. Trace and status did emit the free-text title. The current t3oxide Activity summary contained the argument. Raw status, trace and Activity JSON are unsuitable as aggregate exports. |

On Apple silicon the published universal macOS preview matched its release checksum and passed the four report checks. The upstream Trace tests also exercised stable span keys, overlap, continuations and command privacy. Intel macOS, live user stores, desktop handoff and Linux storage were outside this fixture run. The universal preview targets macOS 11 or later on Intel and Apple silicon. The Omarchy bar and Hyprland window tracking require their Linux desktop components. [macOS release][release] · [Trace reader and tests][trace] · [Adapter fixture checks](../tests/activity-trace-contract.test.mjs)

## Source reuse and integration gates

Loupe's core and terminal crates are unpublished. Linking the core would pull in `rusqlite` with bundled SQLite, SQL functions and version-specific T3 projection queries. Its custom terminal would also own input and output. Running it separately leaves release, schema drift and platform fixes with upstream. Its schema and golden fixtures supply independent expected results. The optional report check takes the upstream schema as an input. [Manifests][manifest] · [Schema fixtures][fixtures]

For the proposed SLT trace, the narrow source candidate is `anatomy.rs` (`merged`, `union`, `outside`). Verify it against measured, open, incomplete and concurrent spans before adoption. Retain the copyright and full MIT permission notice with any copied source or fixture, record the upstream revision in NOTICE, and review bundled third-party notices for any redistributed component. The checked-in scenario and test drivers are original to this evaluation. [Interval code][anatomy] · [MIT license][license] · [Third-party notices][notices]

A future implementation must pass the shared fixture with an older companion, a host with timing support, and a dropped subscription. It must keep partial windows visible, retain the untimed command, reject stale source selections and exclude all payload markers from aggregate output. Enable the SLT trace only for capable hosts. If the person acts, checkpoint the exact operation ID and payload before dispatch. Retire it on a matching receipt. Resolve an uncertain write through explicit same-ID recovery. Stop retains its independent lane. [Exact mutation identity](adr/0002-type-mutation-identity.md)

[release]: https://github.com/0xBreadguy/loupe/releases/tag/v1.8.0
[features]: https://github.com/0xBreadguy/loupe/blob/d096962b51f859c55189e16b0a5a5da204e3385b/docs/features.md
[how]: https://github.com/0xBreadguy/loupe/blob/d096962b51f859c55189e16b0a5a5da204e3385b/docs/how-it-works.md
[trace]: https://github.com/0xBreadguy/loupe/blob/d096962b51f859c55189e16b0a5a5da204e3385b/crates/core/src/trace.rs
[anatomy]: https://github.com/0xBreadguy/loupe/blob/d096962b51f859c55189e16b0a5a5da204e3385b/crates/core/src/anatomy.rs
[manifest]: https://github.com/0xBreadguy/loupe/blob/d096962b51f859c55189e16b0a5a5da204e3385b/Cargo.toml
[fixtures]: https://github.com/0xBreadguy/loupe/tree/d096962b51f859c55189e16b0a5a5da204e3385b/checks/fixtures
[license]: https://github.com/0xBreadguy/loupe/blob/d096962b51f859c55189e16b0a5a5da204e3385b/LICENSE
[notices]: https://github.com/0xBreadguy/loupe/blob/d096962b51f859c55189e16b0a5a5da204e3385b/THIRD-PARTY-NOTICES.md
[native]: https://github.com/pingdotgg/t3code/blob/ac8dce0cc3abd8a337f2d806b5082a6834b9b81a/packages/contracts/src/orchestrationV2.ts
