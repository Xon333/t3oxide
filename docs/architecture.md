# Terminal client architecture

The application is one event-driven Rust client. T3 remains the authority for native threads, agents, execution, permissions, queues, worktrees, requests and settings. t3oxide stores only presentation preferences, human drafts and exact client-side recovery records. Its Node companion remains a compatibility and durable receipt boundary on the host; it is not another agent service.

The reduced client is based on adopted Rust/SLT main `4543e73`, preserving the selected runtime and native boundary. The historical Go reference is `e73caacd673d1a9bbceea8a7ed240b2a068ba5a7`. The retained T3 source review is `ac8dce0cc3abd8a337f2d806b5082a6834b9b81a`; [contract evidence](rust-contracts.md) pins the exact upstream files. [Source decisions](rust-source-reuse.md) records every supplied source and its licensing boundary.

## Modules and ownership

| Module | Responsibility |
| --- | --- |
| `src/main.rs`, `src/cli.rs` | Entry point, validated arguments and read-only headless commands. |
| `src/config.rs` | Existing environment profiles, exact identity policy, local process/OpenSSH construction. |
| `src/wire.rs` | Bounded companion-v1 NDJSON transport, negotiated handshake, request identity, process lifetime, independent Stop admission and cancellation. |
| `src/operation.rs`, `src/app/operations.rs` | Mutation names, source and capability checks, pre-dispatch journaling, and receipt handling. |
| `src/projection.rs` | Atomic bounded snapshots and revision-checked deltas; native source IDs remain intact. |
| `src/domain.rs` | Source-qualified metadata tree, native attention/review projections and discoverable action catalog. |
| `src/state.rs`, `src/state/lock.rs` | Draft and operation ownership, atomic state transactions, exact recovery and migration. |
| `src/rex.rs` | Rex session, tab, split, float and focus calls. Program status mapping. |
| `src/app.rs` | Controller state, asynchronous reads, connection generations, draft saves, and navigation. |
| `src/app/slt.rs`, `src/slt_ui.rs` | Active SLT runtime, terminal presentation, exclusive input routing and controller intents. |
| `src/attention.rs` | Actual native question admission, stable controls, revision-bound drafts and receipt validation. |
| `src/app/actions.rs`, `src/app/native.rs` | Action dispatch, model/request/launch forms, native capability checks and reviewed operations. |
| `src/app/workspace.rs` | Project scope, retained recovery inputs, reading coordinates, loaded-content navigation and source copying. |
| `src/ui.rs` | Frame data and measured transcript geometry shared by the controller and SLT. |
| `adapter/` | Existing verified native integration, bounded source projection and durable host receipts. |

An unattached conversation pane opens the launcher. It projects hubs, pins, active agents and native requests from loaded shell metadata. A separate bounded worker reads authored open PRs, head CI status, review requests, failed CI and recent merges through the authenticated CLI. Each category retains its last successful snapshot in memory. An optional companion-v1 `scheduled-tasks` read takes the first native `scheduledTasks.subscribe` list and closes the stream. Each profile reports its own readiness.

The launcher and Scratchpad float share a revisioned draft in the client state. A conflicting save keeps the exact edit as a local backlog entry. Local capture appends a note and clears only its matching draft revision in the same transaction. Thread jumps use the existing source checks and Rex placement. The visible launcher refreshes the first metadata page once a minute.

A writable pane owns one active conversation, its editor and its T3 subscription. The Threads panel combines pinned hubs, Needs you and project groups. The native question queue and revision-bound form open on demand. The tab, split and float layout lives in Rex.

## Component decisions

SLT 0.26.0 owns the terminal loop, rendering, focus, and editing. The controller
holds the exact draft text needed for autosave and dispatch. SLT retains caret,
selection, wrapping, and undo for the active editor. Ratatui style types and
`tui-markdown` 0.3.13 support Markdown tables. `nucleo-matcher` 0.3.1 scores
fuzzy action queries without its threaded index.

Ordinary threads and bounded Crossbeam channels are sufficient for this process/stdio transport. Separate pools handle two foreground reads, one metadata read per configured source (at most eight), one storage task and one Rex request at a time. Their bounded queues hold 16, 16, 4 and 4 tasks respectively. Each metadata source has an available slot even when other hosts hang, and unavailable sources cannot occupy the workers needed to attach a conversation or save a draft; the UI receives typed background events. SLT’s existing async wake bridge is retained; no HTTP proxy, terminal multiplexer, database, scheduler or additional UI runtime is introduced. Pingora does not address a missing transport need. Herdr and TUIOS supply useful interaction principles while their daemon and PTY ownership remain outside this client's scope. Restricted FrankenTUI code is not incorporated.

Cargo.lock pins the complete dependency graph. `docs/dependencies.json` records source archives/checksums and `LICENSES/rust-third-party.txt` retains license texts. The MPL-covered fuzzy matcher is an unmodified library with its corresponding source link supplied; no covered source file is copied into t3oxide's own modules.

## SLT surfaces and flow map

The active runtime is pinned `subinium/SuperLightTUI@d4537d74f4b42188e06cb224fbfe7684397897fb`, v0.26.0 (MIT). `src/app/slt.rs` owns the SLT session handle and joins it to observe I/O/panic results. Its bridge forwards bounded worker messages through the wake-aware sender; it never reads terminal input. `idle_redraw(false)` uses async-message wakes and explicit draft deadlines.

| Surface / flow | State owner | Update / invalidation | Rendering and input |
| --- | --- | --- | --- |
| Navigator A1–A3, S1–S3 | Native shell + durable source/event read markers | Host generations; meaningful reply/request/failure/run activity | SLT virtual list with compact rows and stable source keys. The Threads panel shows configured hubs first, a short pin shelf, and collapsed owner actions and a single collapsed Projects group. |
| Conversation A4, S4 | Native source-qualified projection; one writable pane per exact source | Exact snapshot/delta revision; reconnect resets projection base | SLT Markdown and scroll region; cached item revision and geometry; bounded excerpt; exact IDs retained |
| Prompt A4–A5 | Conversation draft + SLT TextareaState | Human edits, 200ms durable save, source switch/exit flush | SLT focus; public indexed key consumption before textarea for command/send; plain Enter newline |
| Models A4 | Native catalog and exact thread/provider selection | Native catalog revision and acknowledgement | Existing native review controls; defaults require a separate explicit action |
| Human queue B1–B3, S5–S6 | Actual native request summary, full offer and revision | Native pending-request changes; failure/prose alone never creates a question | On-demand project/question list; open the exact originating conversation |
| Form B3 | Exact environment/thread/request/revision draft | Every field edit/choice; current-offer validation; explicit Submit | Stable field/choice values; local completion never delivery |
| Supporting content B3 | Existing native source items | Source/content revision and excerpt flags, geometry and renderer process inputs | Separate SLT Markdown + TermiFlow flowcharts; unsupported/overflow preserves original source |
| Recovery S6 | Client pending records + host durable receipt journal | Explicit original-ID reconciliation only | Matched acknowledgement; independent Stop; no automatic retries |

Read state, native run state and settlement are separate. Source-qualified observed events survive lifecycle-only shells and restart; evicting an observation also expires its read markers conservatively. Open verifies a live source before recording its event as read, and never settles it. Running includes running/needs-input/failed even after reading. The Threads panel shows open and running work with unread markers. Native and legacy pins keep their own source membership. Settled opens on demand. Host pagination and local ordering use meaningful activity, excluding shell `updatedAt`/token/tool churn. The compact shell cannot expose unseen mid-run replies it omits; it cannot be treated as a full transcript. Only complete families report `knownChildCount`. Project inventory is bounded to 200 entries / 48 KiB of record content and reports whether it is incomplete.

The focused editor's command layer uses public SLT `key_presses_when` and `consume_event(index)` after its named focus registration and before textarea. Unlike shortcut queries, that indexed API can consume owned Enter exclusively. Tests settle focus before checking plain Enter, every accepted modified Enter, command completion and literal paste. Rex can intercept keys before SLT; native key delivery remains a separate acceptance boundary.

## Rex interaction

- The launcher sends direct process arguments to Rex. It checks the native session and block before focusing an existing writer by exact environment and thread. Tabs use `session.new_window`, splits use `session.new_split`, and floats use `session.new_layer`. [Server API](https://www.superlogical.com/rex/docs/automate/server-api)
- A read-only Threads or Details float can coexist with the writer. Activity inspects the bounded authenticated projection. No companion view claims an editor or publishes a duplicate status record.
- SLT emits `OSC 7501` for the verified live source. It reports working, done, error, and typed blocked states for supported requests. The Rex client owns the status UI and notification policies. [Program status](https://www.superlogical.com/rex/docs/build/program-status)
- [Rex shortcuts](shortcuts.md#rex) describe the optional [Fleet editing mode](https://github.com/Xon333/fleet-terminal/blob/main/dotfiles/shared/rex/interaction.lua).

## Presentation and source identity

Rex Native uses the terminal's foreground, background and ANSI palette roles.
SLT applies the current theme to every frame. The client state stores the
selected preset, and the optional custom theme file overrides named roles. At or below 60 columns, the conversation uses the full width. The sidebar adjusts at 65, 110 and 140 columns. Focus uses SLT's named controls. The Actions and Switch pickers render only their current result window.

The terminal opts into the companion’s `transcriptCards` feature on watch. Other clients retain their existing message window and history cursor. The companion can include an optional `card` field on a transcript row. Source, item, run and page coordinates still use the existing row fields. SLT folds adjacent tools and retains the loaded member text for expansion. A tool-only page can show a bounded excerpt from the preceding turn. The excerpt keeps its source identity outside the paging cursor. Reviews require a live offer on the attached source. Older companions continue to provide their existing readable transcript and on-demand Activity view.

The controller reuses its row projection between source revisions. It computes a new content digest only for changed or newly loaded items. The renderer retains the parsed report and measured rows for reused revisions. Resize invalidates width-dependent geometry. The terminal paints the visible range and nearby items.

## Source identity and independent hosts

A native thread ID is meaningful only within its environment. Profiles must have unique client IDs and native environment IDs. Navigator keys qualify a native thread by profile; item display keys also contain the attached thread and connection generation. Drawn navigator actions carry exact source identities through row reordering. Native source thread/item IDs are retained separately and are the IDs sent to the companion.

Each metadata result carries a host generation. Each active transcript/read result carries the connection generation; modal reads also have an action serial. Replies from obsolete scopes are ignored. Dismissing a modal cancels its read or closes its temporary helper. Switching source closes the previous owned subscription and saves its draft/reading position. Preview uses an independent read and cannot acquire mutation authority.

Metadata reads run independently across configured hosts. A host failure leaves its error visible and does not replace another source's identity or status. Root/child relationships use authoritative lineage. The [companion contract](rust-contracts.md#required-companion-features) distinguishes the lightweight dashboard from inclusive lists. Collapsed loaded children remain searchable. Pagination and search incompleteness are explicit. More remains bound to the original native page query even after local filtering. Loaded metadata uses a rolling 1,600-row bound per environment; Refresh returns to the newest page. Live run/request lifecycle changes refresh only their source and merge into the loaded window. Text chunks do not cause metadata reads, and lifecycle refreshes do not overwrite an explicit server-search page.

## Verified transport

The Rust process either starts the configured Node executable directly or invokes `/usr/bin/ssh` with a validated destination, strict host-key checking, batch authentication and a bounded connection timeout. Local process invocation does not use a shell. Remote executable/configuration paths are quoted for the single remote `exec` command. Tokens and native loopback authentication remain host-local.

A connection owns only its adapter child and pipes. The adapter rejects requests until it returns a successful `hello` reply. The client checks protocol versions, environment identity, and required companion features before using the connection. NDJSON lines, input payloads, queued events and pending requests are bounded. Nonblocking pipe writes have a deadline, so an unresponsive helper cannot block the UI indefinitely. Reading never races a partially consumed line against a timer. Final acknowledgements are drained even if the helper exits immediately afterward.

The adapter advertises `viewDeflate` during the companion v1 handshake. A
client can opt in on `watch`. The adapter then uses a zlib envelope for view
and delta events of at least 2 KiB when the envelope saves bytes. Other frames
use plain NDJSON. The client checks both packet identities, caps decoded
frames at 384 KiB, and charges decoded bytes to the event queue.

Transport failures distinguish known rejection from uncertain acceptance. Reconnect establishes a new projection base. It does not replay writes. Read cancellation carries the original request identity and does not apply to mutations.

The retained companion handles native descriptor/authentication, WebSocket tickets, Effect RPC acknowledgements, compact snapshot restoration, request revisions, project defaults and recovery from matching host journal receipts. T3 does not require Node as its client language. This boundary is retained because replacing the verified native codec, journals and remote installation contract would add another integration migration without improving UI ownership or eliminating a T3 responsibility. There is no new background host service.

## Projection and browsing limits

| Boundary | Enforced limit |
| --- | --- |
| Configured environments | 8 profiles; native and client identities unique. |
| Environment configuration | 64 KiB. |
| Full conversation metadata | 32 MiB per authenticated shell snapshot before paging. Other upstream responses and WebSocket frames retain the 16 MiB limit. |
| Native metadata page | 200 rows, with explicit continuation. |
| Companion output frame | 384 KiB. |
| Companion input / saved operation payload | 96 KiB. |
| Buffered event bytes | 2 MiB per connection. |
| Transcript projection | 80 rows, 144 KiB serialized rows, 24 KiB text per row. |
| Latest companion page | 24 rows / 48 KiB; earlier pages use the larger history budget. |
| Composer | 64 KiB / 9,999 lines. |
| Client state | 2 MiB; bounded draft, operation, preset and history collections. |

The limits prevent a disconnected host, huge result or long transcript from turning into unbounded frontend work. Truncated item display is explicit. Exact inspection can read the supported native source within its own bounds; complete material remains in T3. Historical pages do not authorize ordinary writes until a verified latest-live view is re-established.

Snapshots and deltas validate complete candidate state before replacing the current projection. Revision gaps, duplicate row keys, wrong sources and invalid order reject atomically. A gap requests resynchronization rather than guessing the missing changes.

The [Loupe evaluation](loupe-evaluation.md) proposes a read-only task trace for Activity. It specifies the host capability, timing coverage and source identity needed for that view.

## Human mutation path

An explicit action first verifies source, live navigation state, offered capability and provider policy. New launches use a chosen native project and a reviewed defaults revision. Existing-thread operations use the attached thread; approvals and questions retain the offered request ID/revision. Stop retains the reviewed run ID and native queue hold. Local labels, highlights and browser scope cannot substitute for these identities.

Before transport admission, the state transaction saves the operation's original ID, operation name, exact environment and complete payload. The operation then uses the verified connection or an exactly matched source connection. One typed operation name feeds admission, wire encoding, and receipt validation. Each exact native source has separate ordinary-operation and Stop admission and recovery lanes. This lets Stop proceed while another operation is uncertain without changing either identity.

Acknowledgement must match the operation that was sent. One atomic transaction clears the corresponding client pending record and preserves any newer draft generation. Only the submitted edit generation and exact bytes may be retired; even clearing and retyping identical text creates a distinct draft that survives. Draft edits made after dispatch survive. Native launch acknowledgement must identify the generated thread; conflicting thread identity is not accepted as completion. Batch filing advances only the acknowledged human text slice and retains the rest.

An uncertain result leaves the original record available. [Recovery](shortcuts.md#recovery) shows the action identity and offers full payload inspection and explicit same-ID reconciliation against the original environment. It cannot substitute a new host, change payload fields or invent a new ID. Clearing a record is a separately reviewed local action; it is not native cancellation. Viewing conversations never marks them settled. Native review, pin and snooze operations revalidate the displayed revision.

The host journal holds 4,096 operation records per journal directory. Each record
stores the original operation fingerprint and native payload. An acknowledgement
is stored beside its record and uses the same slot. At capacity, the adapter
rejects new operations with `backpressure` before dispatch. It keeps both pending
and acknowledged records so exact same-ID recovery remains available.

If the journal is full or unavailable, preserve the entire directory. Inspect
host storage and repair any access or storage fault. The adapter has no automatic
eviction or rotation. Do not delete individual records or use new operation IDs
to bypass the limit. Use [state recovery](state-recovery.md) to review the saved
action and reconcile it against the original environment. A matching durable
acknowledgement can satisfy that recovery without resending the mutation. A
prepared record alone gives no acceptance evidence.

## Durable client state

Compatible panes [share the state file](state-recovery.md#files-and-ownership). Under a transaction lock, the client refreshes the current state and validates changes on a copy. It writes and synchronizes a private temporary file, renames it atomically and synchronizes the directory. Failures preserve the previous recoverable state. Updates retain unknown fields. The client rejects symlinks for state and lock files.

The previous terminal state is imported only when the Rust file is absent, after taking a shared source lock and validating supported drafts, prompt checkpoints and inbox preferences. Its contents and host journals remain unchanged. Existing Rust state, including intentionally empty state, is never overwritten by migration.

Composer autosaves are debounced and versioned. Launch-form autosaves are also debounced; leaving a form, losing focus or quitting flushes applicable edits. Acknowledgements use the current version/text, not a stale editor snapshot. The external editor temporarily restores the terminal, keeps native background events flowing and returns text only to the original draft. Failure or oversized output is retained for recovery rather than silently discarded.

Drafts and one-message model overrides use a typed environment/thread pair.
The state store encodes the pair as a JSON array key and keeps a format version.
It migrates unambiguous legacy keys under the state lock. Recovery exposes
ambiguous original records as unassigned input. The exact saved operation
payload and original journal lane remain the acknowledgement identity.

Unsent launch forms use `rustLaunchForms`, keyed by canonical `[profileId, environmentId, projectId]` identity, with a local revision and a 40-form bound. When that slot preserves a historical batch form, ordinary native New uses the separate `[profileId, environmentId, projectId, "native-conversation"]` slot. The original form and any unresolved operation remain intact; subsequent saves and acknowledgements retain their exact selected slot. A pending launch carries the exact form key and digest; its acknowledgement retires only that unchanged form in the same atomic transaction. Supported imported launch forms remain reachable through Saved launch forms.

Local project scope, reading anchors and review coordinates describe presentation only. Historical priority fields remain preserved but do not filter or rank native rows. Transcript anchors restore a wrapped offset only when the same source row and content digest remain on the loaded page; diff anchors require the same complete native source hashes. Exact source and content digests prevent an old coordinate or click from becoming a different native action. They neither schedule native work nor replace its state.

## Reduced ownership and retained history

Native T3 supplies context, orchestration, questions, graphs and queues. The
terminal has no local Context store, project graph or dependency-ranking pass.

The command catalog omits local priority/preset management and batch creation.
Existing saved launch forms, batch receipts, drafts and exact uncertain operations
remain readable/recoverable. They are protected human input and effect evidence,
not a reason to restart the removed creation loop. Ordinary sends carry reviewed
human text with no client-owned orchestration suffix.

Git history retains the former Rust Context, graph and ranking implementations.
The optional Markdown and Mermaid renderers remain available. Historical Context
controls in [context-controls](context-controls.md) document the former commands.

Native previews/annotations are the default shared UI feedback surface. Optional
Rex image review uses the existing local utility and file/history persistence,
with a deliberate handback to the pinned original native thread. It has no
Artifact API dependency, second native writer or automatic completion inference.

## Verification boundaries

Rust unit tests exercise parser bounds, source identity, revision application, persistence/acknowledgement, keyboard semantics and rendering. Process tests exercise real child pipes, handshake rejection, deadlines, cancellation and Stop precedence. Deterministic native fixtures and PTY tests exercise conversation and question surfaces, resize, streaming, forms, native requests, failures and recovery through actual terminal bytes. Node/loopback tests exercise the retained native boundary and crash windows.

These tests are implementation evidence, not claims that a user's machine has a particular credential, native version, SSH route, terminal keyboard mode or provider account. [Verification](rust-verification.md) records the commands and actual results separately from the remaining installed-host checks. Those checks require integration access; no unfinished frontend implementation is delegated to a local native agent.

## Refactor decisions

[SLT ownership](adr/0001-slt-owns-terminal-state.md) ·
[Mutation identity](adr/0002-type-mutation-identity.md) ·
[Navigation sources](adr/0003-carry-native-source-in-navigation.md) ·
[Audit and progress](refactor-progress.md)
