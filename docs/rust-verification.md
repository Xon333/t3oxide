# Scratchpad ASCII backdrop

The checks ran on M1 Pro (arm64). The terminal checks used a debug binary
and synthetic profiles with temporary state.

| Check | Result |
| --- | --- |
| `scripts/check-rust.sh` | Formatting, strict Clippy, 259 Rust tests and rustdoc passed. |
| `scripts/check.sh` | Syntax checks, 299 Node tests and five Python tests passed. |
| Dedicated Scratchpad PTY resize | One shard appeared at 40 columns, hid at 39 and returned at 40. Run stayed visible. |
| SLT PTY suite | All 35 checks passed. |
| Slice 2 PTY suite | All checks passed, including Scratchpad capture, search, thread links and boards. |

Render tests covered the Rex Native palette roles and a light palette. They
also checked that drafts, staged notes, the backlog and the standalone
dashboard editor keep the body clear.
The close-button regression reproduced the shard on the click frame before the
fix. The click frame and the settled dashboard both stayed clear after the fix.

# D2a · Local macOS clipboard images

The checks ran on Apple M1 Pro (arm64). The AppKit tests used unique named pasteboards. They covered empty and mixed text/image boards, native PNG, TIFF conversion at the 10 MiB input limit, and PNG and TIFF inputs one byte over the limit. They also verified that a replacement bitmap stays out of staging when its change count differs from the paste event.

| Check | Result |
| --- | --- |
| `scripts/check-rust.sh` | Formatting, strict Clippy, 262 Rust tests and rustdoc passed. The two AppKit tests ran separately. |
| `scripts/check.sh` | Syntax checks, 299 Node tests and five Python tests passed. |
| `cargo test --locked --lib macos_named_pasteboard -- --ignored` | Both tests passed on the M1 Pro pasteboard service. |
| `scripts/build-rust.sh` | Built the release binary. |
| `tests/slt_terminal.py --binary dist/t3oxide` | All 36 checks passed, including the SSH fallback and four image recovery cases. |

A Rust fixture held the Rex eligibility check open and verified that Send stayed blocked. With local access, Send also waited for staging to clear. With remote access, the fallback restored Send without saving the draft.

An extra PTY check supplied a simulated Rex server on a local socket. The remote display got the Attach image notice, and the draft stayed intact. The PTY checks used synthetic input. A physical Cmd+V through the installed Rex display was outside these checks.

# Phase 3 · Slice 3 · File-backed composer images

The Round 1 checks ran on OMV (Linux x86_64) through `t3-check` with `NO_COLOR` unset. Both PTY suites used the release binary, the real companion and disposable native HTTP/RPC fixtures.

| Check | Result |
| --- | --- |
| `scripts/check-rust.sh` | Formatting, strict Clippy, 254 Rust tests and rustdoc passed. |
| `scripts/check.sh` | Syntax checks, 298 Node tests and five Python tests passed. |
| `scripts/build-rust.sh` | Built t3oxide 0.11.0 with SLT. |
| `tests/slt_terminal.py --binary dist/t3oxide` | All 35 SLT PTY checks passed. |
| `tests/slice2_terminal.py --binary dist/t3oxide` | Rail, file completion, dashboard, Scratchpad, boards, browser open and optional Leaf review returns passed. |

| Recovery case | Observed result |
| --- | --- |
| Restart after staging | A host without upload support preserved the caption and chip. After the source file was removed, the next client uploaded the private copy with its original SHA-256 digest. |
| Expiry after mint | An expired URL produced zero POSTs. The chip returned to Staged. An explicit upload created the next mint. |
| Lost upload acknowledgement | The fixture stored the bytes and dropped the POST reply. After restart, Recovery verified the minted ID with `assets.createUrl`. The fixture recorded one POST in total. |
| Lost send acknowledgement | The fixture removed the pending upload before restart. Recovery matched the accepted message and claimed image metadata. The fixture recorded one dispatch for the send. |
| New draft before send acknowledgement | The next caption and image survived reconciliation of the older send. Remove acted on the remaining chip. |

The fixture held the upload POST open until the native Stop completed. The image exceeded the 96 KiB companion input limit and arrived in 48 KiB chunks. Staging tests covered valid, truncated and malformed PNG, JPEG, GIF and WebP files, the exact 10 MiB boundary, private permissions and digest mismatch. A failed state commit removed the private copy after a fresh read confirmed its record was absent. The journal test preserved the first durable receipt when a later snapshot had a different sequence.

The native contract cross-check used T3 revision `bf137e6b54356c15cbf3aaf913e7891dc8badbb3`. It covered the upload capability, metadata limits, signed route, HTTP 204 response, asset lookup and message attachment shape. The Round 1 cross-check confirmed that claim precedes dispatch and replaces pending IDs. [T3 message intake](https://github.com/pingdotgg/t3code/blob/98fd43f78b67e0a1088c0f33c568f2b3a2836072/apps/server/src/orchestration-v2/ThreadMessageIntake.ts) · [Attachment claims](https://github.com/pingdotgg/t3code/blob/98fd43f78b67e0a1088c0f33c568f2b3a2836072/apps/server/src/orchestration-v2/AttachmentClaims.ts)

## Sol-loop Round 2 fixes

The checks ran on OMV (Linux x86_64) through `t3-check` with `NO_COLOR` unset.
Both terminal suites used the release binary and synthetic native endpoints.

| Check | Result |
| --- | --- |
| `scripts/check-rust.sh` | Formatting, strict Clippy, 255 Rust tests and rustdoc passed. |
| `scripts/check.sh` | Syntax checks, 299 Node tests and five Python tests passed. |
| `scripts/build-rust.sh` | Built t3oxide 0.11.0 with SLT. |
| `tests/slt_terminal.py --binary dist/t3oxide` | All 35 SLT PTY checks passed. |
| `tests/slice2_terminal.py --binary dist/t3oxide` | Rail, file completion, dashboard, Scratchpad, boards, browser open and optional Leaf review returns passed. |

The send fixture lost the reply, expired the pending upload and moved the accepted
message out of the latest snapshot. Recovery used its saved message ID in the
native history lookup and saved a receipt after one dispatch in total. The history
query uses the native `throughEntryId` and `detach` options.
[Native history contract](https://github.com/pingdotgg/t3code/blob/98fd43f78b67e0a1088c0f33c568f2b3a2836072/packages/contracts/src/environmentHttp.ts#L758)

The JPEG fixture put an APP1 segment after scan data with a stuffed byte and a
restart marker. Validation rejected its overlong segment even though end-of-image
bytes were present. The same fixture passed with the correct segment length.

## Sol-loop Round 3 fix

The checks ran on OMV (Linux x86_64) through `t3-check` with `NO_COLOR` unset.
Both PTY suites used the release binary and synthetic native endpoints.

| Check | Result |
| --- | --- |
| `scripts/check.sh` | Syntax checks, 299 Node tests and five Python tests passed. |
| `scripts/check-rust.sh` | Formatting, strict Clippy, 255 Rust tests and rustdoc passed. |
| `scripts/build-rust.sh` | Built t3oxide 0.11.0 with SLT. |
| `tests/slt_terminal.py --binary dist/t3oxide` | All 35 SLT PTY checks passed. |
| `tests/slice2_terminal.py --binary dist/t3oxide` | Rail, file completion, dashboard, Scratchpad, boards, browser open and optional Leaf review returns passed. |

The journal fixture lost the reply and expired the pending upload. Recovery
followed `nextCursor` and saved the matching receipt from page two. The fixture
recorded one total dispatch. Repeated cursors, missing continuation cursors and
detached pages without a match kept the operation pending.

The native contract confirms that a detached page can skip rows between the
requested cursor and the target.
[Native history contract](https://github.com/pingdotgg/t3code/blob/98fd43f78b67e0a1088c0f33c568f2b3a2836072/packages/contracts/src/environmentHttp.ts#L758)

# Phase 3 · Slice 2 · Thread context and file completion

The checks ran on Apple M1 Pro (arm64) with `NO_COLOR` unset. Both PTY suites used the release binary, the real adapter and synthetic native endpoints.

| Check | Result |
| --- | --- |
| `scripts/check-rust.sh` | Formatting, strict Clippy, 246 Rust tests and rustdoc passed. |
| `scripts/check.sh` | Syntax checks, 294 Node tests and five Python tests passed. |
| `scripts/build-rust.sh` | Built t3oxide 0.11.0. `codesign --verify dist/t3oxide` passed. |
| `tests/slt_terminal.py --binary dist/t3oxide` | All 31 SLT PTY checks passed. |
| `tests/slice2_terminal.py --binary dist/t3oxide` | Rail, file completion, dashboard, Scratchpad, browser and optional Leaf workflows passed. |

The SLT frame tests crossed 124/125 columns with the navigator closed and 158/159 with it open. The same transcript item and inner row stayed at the top. Closing the rail widened the table and diff. Prose kept its 86-column limit.

The Slice 2 PTY opened a native question from the rail and resized the open form. The edited draft survived. Two host fixtures shared thread IDs. Only the selected host received `projects.searchEntries`, with its exact worktree and a 16-file limit. Escape dismissed the results. Bracketed paste preserved its literal newline and mention. The older companion accepted the draft without a search capability.

Separate tests replaced a token at a Unicode caret while preserving the suffix and the spaces in the selected path. They rejected late responses across query and thread changes, exercised native RPC cancellation, and retained the active plan and checkpoint after transcript paging.

## Sol-loop Round 1 fixes

All five checks passed on OMV (Linux x86_64) through `t3-check` with
`NO_COLOR` unset. Both PTY suites used the release binary and synthetic native
endpoints.

| Check | Result |
| --- | --- |
| `scripts/check-rust.sh` | Formatting, strict Clippy, 249 Rust tests and rustdoc passed. |
| `scripts/check.sh` | Syntax checks, 295 Node tests and five Python tests passed. |
| `scripts/build-rust.sh` | Built t3oxide 0.11.0 with SLT. |
| `tests/slt_terminal.py --binary dist/t3oxide` | All 31 PTY checks passed. |
| `tests/slice2_terminal.py --binary dist/t3oxide` | Rail, file completion, dashboard, Scratchpad, boards, browser open and optional Leaf review returns passed. |

The focused tests checked mention quoting and escaping, the reading anchor when
diffs rewrap at 100→132 columns, a native worktree change during a file search,
and Enter in a seven-row terminal. All 61 SLT unit tests also passed on M1 Pro.

## Sol-loop Round 2 fix

All five checks passed on OMV (Linux x86_64) through `t3-check` with
`NO_COLOR` unset. Both PTY suites used the release binary and synthetic native
endpoints.

| Check | Result |
| --- | --- |
| `scripts/check-rust.sh` | Formatting, strict Clippy, 250 Rust tests and rustdoc passed. |
| `scripts/check.sh` | Syntax checks, 295 Node tests and five Python tests passed. |
| `scripts/build-rust.sh` | Built t3oxide 0.11.0 with SLT. |
| `tests/slt_terminal.py --binary dist/t3oxide` | All 31 PTY checks passed. |
| `tests/slice2_terminal.py --binary dist/t3oxide` | Rail, file completion, dashboard, Scratchpad, boards, browser open and optional Leaf review returns passed. |

The U+FEFF filename test failed before the fix and passed after it. The
pinned T3 parser returned `file` for the bare mention and the full filename
for the quoted mention. [T3 mention parser](https://github.com/pingdotgg/t3code/blob/ac8dce0cc3abd8a337f2d806b5082a6834b9b81a/packages/shared/src/composerInlineTokens.ts)

# Optional Leaf reviews and Scratchpad boards

The following checks ran on Apple M1 Pro with `NO_COLOR` unset.

| Check | Result |
| --- | --- |
| `scripts/check-rust.sh` | Formatting, strict Clippy, 240 Rust tests and rustdoc passed. |
| `scripts/check.sh` | Syntax checks, 290 Node tests and five Python tests passed. |
| `scripts/build-rust.sh` | Built the release binary. macOS code-signature verification passed. |
| `tests/slt_terminal.py` | All 31 release PTY checks passed. |
| `tests/slice2_terminal.py` | The release passed the launcher, Scratchpad, browser and Leaf workflows. |

The Slice 2 fixture exercised a missing Leaf, a PATH lookup and an executable
path with spaces and a shell metacharacter. Command recorders checked the
GitHub URL, Rex float layout and argument boundaries. Temporary state retained
the existing draft across a restart and isolated returns from a second thread.
The plan file matched the full native item, including the last line beyond the
preview. Adapter tests rejected stale, oversized and incomplete review inputs.

Installed Leaf 0.20.0 reviewed a synthetic plan in a standalone PTY and in a
real Rex float. Both returned an approval. Selecting **Insert review into
draft** appended the exact returned text. The fixture recorded zero native sends.

## Leaf review fixes

On Apple M1 Pro ARM64 with `NO_COLOR` unset, `scripts/check-rust.sh`
passed formatting, strict Clippy, rustdoc and 241 tests.
`scripts/check.sh` passed syntax checks, 291 Node tests and five Python tests.
`scripts/build-rust.sh` built t3oxide 0.11.0, and `codesign --verify` passed.
The release passed all 31 SLT PTY checks and the Slice 2 PTY suite.
OMV Linux x86-64 passed the same five checks through `t3-check`, with
`NO_COLOR` unset.

The draft fixture queued an autosave and delayed a send acknowledgement.
Both preserved the appended Leaf verdict. The workspace fixture checked the
exact patch bytes for the working tree and branch range. The item fixture
rejected a multi-file change with a first-file patch. The Rex fixture reported
exit status 23 when Leaf returned no result file.

## Rex wait events and workspace patch transfer

On OMV Linux x86-64, all five checks passed through `t3-check` with
`NO_COLOR` unset.

| Check | Result |
| --- | --- |
| `scripts/check-rust.sh` | Formatting, strict Clippy, rustdoc and 242 Rust tests passed. |
| `scripts/check.sh` | Syntax checks, 291 Node tests and five Python tests passed. |
| `scripts/build-rust.sh` | Built t3oxide 0.11.0 for release. |
| `tests/slt_terminal.py` | All 31 release PTY checks passed. |
| `tests/slice2_terminal.py` | The release passed the full Slice 2 PTY suite. |

An isolated Rex server on OMV returned a JSON event with exit code 23 for a
synthetic child. A missing block returned status 3 with no JSON event. The
Slice 2 fixture uses status 3 for both cases and checks each notice.

The Rust fixture sends a large, escape-heavy patch and a branch patch through
the companion. It checks that both arrive once in full and display in source
order. The reading-position test checks matching source hashes and rejects
a changed hash.

## Rex close-tab diagnostic

An isolated M1 Pro Rex session ran each fixture twice. The direct-argv block
had `t3oxide` as its child. The shell-started block had `login` as its child.
Both reported `t3oxide` in the foreground and the title `T3oxide`.

| Fixture | Activity record in both blocks |
| --- | --- |
| Idle launcher | Empty |
| Completed conversation | `done` · T3 conversation completed |
| Pending question | `blocked` · `question` · T3 needs a response |

The read-only process, title and activity records gave no evidence of a false
t3oxide status transition. The probe did not exercise the Rex close dialog.

# Threads and compact Scratchpad

On M1 Pro ARM64, formatting, strict Clippy, rustdoc and all 237 Rust tests
passed. The adapter checks passed all 288 Node tests and five Python tests.
The rebuilt release passed code-signature verification, all 31 SLT PTY checks
and the Slice 2 PTY suite. The color checks ran with `NO_COLOR` unset.

SLT render tests checked that Threads keeps top-level dividers, gives pinned
hubs space and separates projects with a blank row. Compact Scratchpad tests
covered 16, 24 and 34 columns. They checked the full, clickable help label
and the clean body. The PTY checks used synthetic profiles and temporary state.

# Native Rex launcher and request forms

The M1 Pro ARM64 release passed 235 Rust tests, 288 Node tests and five Python
tests. Formatting, strict Clippy, rustdoc and code-signature verification passed.
The HTTP/WebSocket loopback fixture passed all 12 crash-recovery cases.

Both release PTY suites passed. The SLT suite opened a ten-question offer,
filtered thirty choices on the final page and checked the exact answers in one
native submission. An adapter fixture covered twelve questions, thirty choices
per question and a prompt longer than the queue preview. File-link clicks kept
the source path in the status bar. Thread-link clicks opened the exact source.

Launcher fixtures checked the right edge at 96 and 180 columns, display-only
counts, schedule locations and the Snoozed picker. An isolated native Rex
session on M1 Pro opened Scratchpad from the launcher in a floating layer.
Esc closed the layer and returned to the same launcher. The checks used
synthetic profiles and temporary state.

# WEEK, pull requests and Threads

The macOS ARM64 release passed 234 Rust tests, 287 Node tests and five Python
tests. Formatting, strict Clippy and rustdoc passed. The loopback fixture
passed all 12 Stop, approval and question crash-recovery cases.

All 31 SLT PTY checks and the Slice 2 PTY suite passed. Terminal fixtures
checked the seven local day columns, schedule details, snooze selection,
repository and PR number, CI marks, modal overflow, Scratchpad artwork,
backlog counts and F3 project visibility.

With two connected read-only profiles, the Launcher showed single-run times
and multi-run counts. A snoozed conversation opened in a second Rex tab.
PR details showed the title once and the close hint when the content fit.
The empty Scratchpad showed the horizon and a zero backlog count.

The original shard rows carried the native workflow-step flag even though
their parent thread field was empty. With the matching companion on both
hosts, the expanded F3 project lists showed zero shard rows. The live checks
used isolated client state and host journals.

# Launcher queues and transcript controls

The ARM64 release passed 227 Rust tests, 287 Node tests and five Python tests.
Formatting, strict Clippy and rustdoc passed. The loopback test covered all
12 crash and recovery cases for Stop, approval and question operations.

All 31 SLT terminal checks and the Slice 2 terminal suite passed. Synthetic
frames covered the eight-pin shelf, parent counts, environment icons, header
colors, seven local calendar days and snooze countdowns. The PR fixture
showed an authored PR with zero waiting reviews. It also checked CI status,
six visible merges, cached results and the cold offline state.

With two connected read-only profiles, the release showed five pins by
default. Each expanded Active agents row matched a top-level T3 source.
The live PR panel showed green open rows and six purple merged rows after
expansion. The schedules strip and snoozed drawer used native next-run and
wake times.

Three annotated question titles matched pending, nonblocking requests on
one host. Each belonged to a completed subagent with no live run. The other
host had no match. The launcher showed zero owner questions. The captures
contain titles and labels, so the exact historical request IDs remain unknown.
The annotated watch-PR card exposed one clickable URL and an ellipsis.
The adjacent tool card expanded with its own chevron.

# Launcher, conversation and Scratchpad polish

The macOS ARM64 release passed 220 Rust tests, 284 Node tests and five Python
tests. Formatting, strict Clippy and rustdoc passed. The loopback fixture
verified the native handshake and durable recovery across four crash points
for Stop, approval and question operations.

All 31 SLT terminal checks and the separate Slice 2 suite passed. They
checked panel grouping, keyboard and
pointer actions, focus hints, collapsed Browse, the slash popup, question
choices and the viewport row after Expand and Fold. Transcript fixtures
checked wrapped Markdown and exact OSC 8 destinations for native threads,
configured thread web links, GitHub links and files.

With two connected read-only environments, the Launcher showed four active
pins. Their identities and order matched T3. The other native pin markers
belonged to nested subagents. Fixtures also covered archived, deleted,
settled, snoozed and delegated threads. A linked parent beyond the first
page still hid its delegate from the shelf.

Connected terminal frames covered the Launcher, Scratchpad, conversation,
slash popup and a live question form. The question stayed unanswered.
A separate Rex session rendered the Scratchpad float. Its terminal capture
contained the configured thread web destination, a pull request URL and a
file URI. The native Quick Look action accepted the request. The preview
window itself was outside the background-session capture.

# Initial queue and shared Scratchpad

The initial Slice 2 PTY fixture opened the last of 36 pins, followed
source-qualified hub links, restored a dashboard draft in a separate
Scratchpad process and exercised cached results and a cold offline start.

# Launcher and native thread cards

On M1 Pro, all 191 Rust tests passed. Formatting, strict Clippy and rustdoc
passed. The adapter and script checks passed 271 Node tests and five Python
tests. The ARM64 release passed 28 synthetic PTY checks.

A terminal fixture opened the launcher at 112 columns, resized to 50 with
keyboard help open, found a thread by fuzzy search and expanded its command
output in place. The same suite exercised draft recovery and native request
controls. Render tests checked sheet boundaries at 40, 65 and 120 columns.
Installed Rex and ttyd sessions were outside this verification run.

# Browse, transcript and input

On M1 Pro, formatting, strict Clippy, rustdoc and all 177 Rust tests passed.
The adapter and script checks passed 267 Node tests and five Python tests.
The ARM64 release passed 27 synthetic PTY checks.

Browse kept two native requests above a collapsed Projects row with 24 failed
runs. Terminal checks covered the default canvas behind controls and selected
rows, the transcript gap, UTC time labels and a draft containing Unicode text,
bracketed paste and printable key repeats. Render tests checked table alignment
and linked cells at wide and narrow widths.

In an isolated Rex session, activating a Markdown thread link opened a second
tab with the target fixture conversation. The selected Rex dark palette used
a charcoal canvas and a gray terminal selection. These checks used private
fixture state. Human speech transcription was outside the fixture.

# Architecture follow-ups

On M1 Pro, formatting, strict Clippy and rustdoc passed. All 174 Rust tests
passed, including refusal to import while the Go writer owns the source and
rejection of companions that lack a required feature. The adapter and script
checks passed 266 Node tests and five Python tests.

The signed ARM64 release passed 26 synthetic SLT terminal checks. They covered
responsive panes, the retired layout command, and slash-containing draft keys
after restart. The ruleset contexts match all three GitHub Actions jobs on
[PR #30](https://github.com/Xon333/t3oxide/pull/30).

# Loupe Activity contract

The [Loupe evaluation](loupe-evaluation.md) uses one synthetic fixture for both readers. Run the companion test with `node --test tests/activity-trace-contract.test.mjs`. For Loupe, supply the v1.8.0 executable and the matching upstream schema. The Python check builds a private temporary SQLite database from that schema and the same fixture.

```sh
python3 tests/loupe_reports.py "$loupe_binary" "$loupe_source/checks/fixtures/t3-schema-main-096.sql"
```

On Apple silicon the checksum-verified universal preview passed Trace, status, Tools and Recap. The test checks the emitted JSON and checks stdout and stderr for private fixture values. The companion test passed with two simulated environments, equal native IDs and a fresh subscription after disconnect.

Upstream's `trace::tests::` suite passed 37 tests. It skips its load benchmark by default. The Recap reader privacy test passed. The upstream Tools fixture `la-dst-fall` matched its reference across 19 program runs. [Release and source](https://github.com/0xBreadguy/loupe/releases/tag/v1.8.0)

# Connection and terminal state transitions

On M1 Pro, formatting, strict Clippy and rustdoc passed. All 174 Rust tests
passed, including disconnects with pending requests, late verification and
historical navigation acknowledgements.

The adapter suite passed 265 Node tests and five Python tests. The release
passed 26 synthetic SLT PTY checks. The external editor case verified draft
return to the original conversation and recovery after an editor failure.

# Rex conversation and controls

On M1 Pro, formatting, strict Clippy, rustdoc and all 171 Rust tests passed.
The adapter checks passed 265 Node tests and five Python tests. The loopback
fixture passed its HTTP, WebSocket and stdio recovery checks.

The release passed all 25 SLT PTY checks. The fixture checked the You rail and
right padding, the Browse section gaps and selection inset, and every cell
behind the composer and footer controls. A Rust render test also checked the
longest line with Markdown, wide characters and wrapping. Pointer input opened
the model, effort and delivery controls. Changing delivery sent no message.

Rex rendered the release with the synthetic demo. A native 1120 × 700-point
window produced a 2240 × 1400 PNG at 2× scale. Pixel samples confirmed the
`#161719` canvas, the `#1F2227` cards and pills, and the canvas cells next to
the selection and around the composer and footer. The capture showed two turns
of each role, the focused composer and Browse with Needs you expanded. The
demo recorded zero native mutations.

# Hub-first Browse and Rex themes

On M1 Pro, formatting, strict Clippy, rustdoc and all 170 Rust tests passed.
The adapter checks passed 265 Node tests and five Python tests. The HTTP,
WebSocket and stdio fixture passed all 12 recovery cases.

The release build passed all 24 SLT PTY checks. At 60 columns, all five
fixture hubs appeared above the pin preview and 26 collapsed attention rows.
The picker applied a preset and a custom palette in place, kept the previous
theme on invalid input, and restored the saved theme after restart. The Node
fixture put an exact pinned hub on the first page ahead of 200 ordinary pins.

# Native metadata recovery

On OMV, T3 nightly `0.1.14-nightly.20261130.5492` returned 12.23 MB
of decoded JSON for the complete shell. Both omission flags reduced it to
1.50 MB and cut the read from 1,711 ms to 296 ms. That response omitted
223 pinned rows and 31 rows that needed attention. Browse still reads the
complete shell so it can discover those rows and count every family.

Four exact reads matched their complete-shell rows, including child counts.
The native family and project reads took 13–43 ms and returned 28–69 kB of
decoded response data. Complete-shell lookups for the same four rows took
1,361–1,487 ms each. The project-only read took 13 ms and returned 29 kB.
These are read-only loopback samples.

The HTTP/WebSocket fixture covers omitted pins, a failed child, a pending plan
review, exact and missing IDs, and child counts in Browse and search. The
adapter tests cover revision checks and post-acknowledgement refresh through
the native family RPC. The same operation ID refreshes stale metadata without
dispatching the action again.

# Concurrent Rex panes

The M1 Pro build used Rex preview.23, API revision 19 and macOS client
snapshot.2192. The tests used the worktree client and synthetic native fixtures. OMV repeated
the Rust, Node, Python, build and release PTY checks through `t3-check`.

| Check | Result |
| --- | --- |
| `scripts/check-rust.sh` | 168 tests passed. Formatting, strict Clippy and rustdoc passed. |
| `scripts/check.sh` | 263 Node tests and 5 Python tests passed. |
| `tests/loopback_fixture.py` | Real HTTP, WebSocket and stdio fixture passed. It covered lost acknowledgements across crash boundaries. |
| Release build and `tests/slt_terminal.py` | 22 PTY checks passed. Two processes kept separate drafts and pending sends in one environment. Duplicate editing was refused. Stop and explicit same-ID recovery preserved both next drafts. |
| M1 Rex session and focus | Rex reported two native tabs, a split and writable floats. Concurrent launches of one exact source reused one block. Focusing that source restored its minimized float. |
| M1 native close | Closing the block sent a hangup. The client flushed a draft that had yet to reach its autosave deadline. Reopening the exact source restored it. |
| M1 read-only floats | F3, F4 and F5 opened Browse, Details and Activity in native floating layers. Escape closed each. These views reported no duplicate program status. |
| M1 OSC 7501 | Rex parsed working, done, error, blocked/question and blocked/permission with `app=t3oxide`. The client accepted Rex's View Activity action. |

The exact-source synthetic metadata benchmark used 6,000 rows and 20 warm
in-process samples. Median projection time fell from 15.09 ms to 2.22 ms.
The samples exclude native network time.

Rex reported each width before exporting its terminal grid. At 48 and 60
columns, Browse opened on demand. At 65, 110 and 140 columns, pinned hubs and
Needs you appeared alongside the transcript and composer.

| Rex capture | Surface |
| --- | --- |
| [48 columns](screenshots/rex-native/conversation-48.png) · [60 columns](screenshots/rex-native/conversation-60.png) | Conversation and composer |
| [65 columns](screenshots/rex-native/conversation-65.png) · [110 columns](screenshots/rex-native/conversation-110.png) · [140 columns](screenshots/rex-native/conversation-140.png) | Hub-first Browse beside the conversation |
| [Actions](screenshots/rex-native/actions-65.png) · [Details](screenshots/rex-native/details-60.png) | Bounded picker and native Details float |

PNG files render Rex's native terminal export. macOS denied Screen Recording
to the task process, so the native tab chrome and notification banner could
not be captured on screen. Rex's native API verified the layout and status
records. The task closed its Rex sessions after verification.

## PR #22 review follow-up

The old release lost a Stop click when metadata finished loading after reopen.
The notice disappeared and the button moved one row. The PTY fixture now
pauses the metadata read, records the painted Stop position, then releases
the read and clicks that position while the second pane stays live. The old
release failed this case. The fixed M1 release passed 12 consecutive cases
with one native Stop effect each, same-ID recovery and intact drafts.
[Original macOS CI failure](https://github.com/Xon333/t3oxide/actions/runs/46387180128)

A later push run also showed that the transcript can paint before the native
program status arrives. The PTY fixture now waits for the exact OSC bytes
with a deadline. [macOS status assertion](https://github.com/Xon333/t3oxide/actions/runs/46390093450/job/141750093553)

The refreshed Rex captures show the rounded Actions popup and the aligned
Markdown bullet continuations at 65 columns.
[Actions](screenshots/rex-native/actions-65.png) · [Conversation](screenshots/rex-native/conversation-65.png)

# Companion metadata and composer footer

The installed M4 client reproduced the OMV metadata failure from an SSH
shell. On OMV, the configured Node runtime read the environment descriptor
over loopback in 42 ms. An authenticated shell read exceeded six seconds.
A subsequent completed read returned about 11.3 MB in 6.5 seconds. Later
M4 doctor reads succeeded in 21.6 seconds and 3.0 seconds overall. This
isolates the failure path to the companion's native read and shows variation
between requests. The original companion installation provided these live
results.

The transport fixture advances the existing 20-second deadline and checks the
host-scoped metadata message. It also verifies that caller cancellation stays
distinct from a host timeout. The SLT fixture checks footer spacing at column
widths 80, 86, and 140, including a visible Stop control at 80 columns.
On M1 Pro, strict Rust checks passed all 155 tests, the script suite passed
262 Node and 5 Python tests, and the signed release passed 20 SLT PTY checks.

---

# Rex interaction and companion support floor

Source candidate `8409fae0052a9bd06ab0f23b117e7d8ff7fc2d92`. M1 Pro produced
an ARM64 release with SHA-256
`0c9dc634345babb87ae4bf19788f69d9cc8329c96fbed8e73d073bc5cddd5869`.
`codesign --verify --strict` passed.

| Check | Observed result |
| --- | --- |
| `scripts/check-rust.sh` | 139 library and 16 integration tests passed. Format checks, strict Clippy, and rustdoc with warnings as errors passed. |
| `scripts/check.sh` | 261 Node tests and 5 Python tests passed. |
| Signed release PTY suite | All 20 checks passed, including Rex status bytes, focus return after resize, narrow-pane Stop, and slash-containing draft keys. |
| Minimum companion contract | Both installed build `4d11b0cfabafe6c3` instances passed the exact candidate's handshake, project inventory read, and live transcript read. Fixtures rejected older companions that lacked either required feature. |

## Rex and native routes

M1 Pro Rex 0.1.0 snapshot 2189 used server API revision 19. An isolated Rex
session verified 80×24 and 120×36 resize, focus after Help, literal Unicode and
multiline paste, Ctrl+Enter, native question submission, independent Stop,
and explicit recovery of one lost acknowledgement without a duplicate effect.
Rex recorded working and blocked program status for the expected sources and
cleared working on Stop. Reconnect resubscribed to the same fixture source.
These mutations used the synthetic native endpoint.

A second isolated session verified the exact Unicode and multiline
`clipboard_written` event in Rex. The two slash-containing sources kept
separate drafts through a source change and restart. The unassigned legacy
record remained available, and the trial dispatched zero native writes.

The candidate rendered an attached live M1 source inside Rex with its own
state file. Direct live reads passed on M1 and OMV. The configured OMV alias
returned `No route to host` from an isolated Rex block. A plain SSH probe
from that block showed the same error. The T3 Electron frontend was closed
on M1 while the native services answered both direct checks.

The installed M1 shell executable reported `0.10.1-bubbletea`. The trial ran
the release by its candidate path. Hardware keys, system clipboard delivery,
the OMV route from Rex, M4, and live provider mutations remain outside the
observed results.

## Paired performance sample

Five alternating M1 Pro runs per signed release used the same 110×36 fixture.
The baseline was PR #19 source `e5f6c8e1ff5047b414d77a1b3519d15d39644c9b`.
The idle sample held a completed conversation for two seconds. The active
sample ran 24 page movements over a 240-paragraph transcript. CPU and RSS
use the local process tree, including the companion. CPU is a percentage of
one logical core. These short medians include fixture and terminal overhead.

| Median | PR #19 baseline | Rex candidate |
| --- | ---: | ---: |
| First transcript | 145 ms | 139 ms |
| Third streaming update | 503 ms | 522 ms |
| Switch to a loaded conversation | 170 ms | 177 ms |
| First long-transcript PageUp paint | 28 ms | 28 ms |
| Idle CPU / RSS | 1.5% / 63.7 MiB | 1.5% / 63.7 MiB |
| Long-scroll CPU / RSS | 24.1% / 65.7 MiB | 24.1% / 65.6 MiB |
| Idle terminal output | 0 bytes | 0 bytes |

---

# Layout and durable identity follow-up

Based on `ee9623920ac97832e7987ef660c2a2941123f1c4`.

| Evidence | Observed result |
| --- | --- |
| M1 Pro Rust | `scripts/check-rust.sh` passed format checks, strict Clippy, 138 library tests, 16 integration tests, and rustdoc with warnings as errors. |
| M1 Pro adapter and scripts | `scripts/check.sh` passed 261 Node tests and 5 Python tests. |
| M1 Pro release | `scripts/build-rust.sh` built the ARM64 release. `codesign --verify --strict` passed. All 20 SLT PTY checks passed, including removed `/layout`, slash-containing identities, and copying unassigned text from Recovery. |
| Installed companion reads | Resolved the configured M1 Pro and OMV release paths and recomputed the installer content hash. Both matched `4d11b0cfabafe6c3`. Both passed `doctor --json` with companion protocol 1, orchestration protocol 2, and server `0.1.14-nightly.20261129.5438`. |

Both installed companions advertised the same feature set. It includes model
selection, one-message overrides, inclusive thread lists, server search,
thread navigation, activity, and read cancellation. Their handshake source
reference is `0e7346ccd9427c06161e222319e718e6bd70887f`. The installed reads
cover one build. The branch retains existing feature fallbacks and separately
verifies saved-data handling with synthetic fixtures.

Release SHA-256 `e9f67d3a981f7cd0228ec26af684c006d506f91110f777a11e7374a8134ba574`.

---

# Independent review fixes

The refresh regression test reproduced `Ctrl+R` failing when the state file
could not save the open diff's position. With the fix, `Ctrl+R` starts the native
metadata refresh and keeps the same diff and scroll offset. On M1 Pro,
`scripts/check-rust.sh` passed with 135 library tests and 16 integration tests,
plus format checks, strict Clippy, and rustdoc with warnings as errors.

Reviewed head `93d2b1fd20ac817da7efbea9c3c9ad61409aa754`. Fixes tested at
`1eb1e10d83b91c513d84fb06c4504a01ffe22963` on M1 Pro.

The new SLT controller tests reproduced both findings on the reviewed code.
Ctrl+P replaced an open diff review while offset 5 was still unsaved. Esc
returned an editor-limit error for an unchanged launch message with 9,999
newline separators. The fixed tests verify that Ctrl+P, F1, and Ctrl+F save
the live diff offset before opening their dialogs. They also check that Esc
preserves the exact saved legacy message and revision, that changed text over
the limit is rejected, and that a shortened edit is saved.

| Evidence | Observed result |
| --- | --- |
| Rust | `scripts/check-rust.sh` passed with Cargo 1.99.1. Format, strict Clippy, and rustdoc passed. 134 library and 16 integration tests passed. |
| Adapter and scripts | `scripts/check.sh` passed with Node 24.22.3 and Python 3.15.2. 261 Node and 5 Python tests passed. |
| Release | `scripts/build-rust.sh` built an ARM64 Mach-O. `codesign --verify --strict` passed. The release passed all 18 checks in `tests/slt_terminal.py` with the pinned PTY requirements. |
| Staged hook | The tracked pre-commit hook passed on the fix commit. |

Release SHA-256 `c7599381d83e50425f9a3cc2bd7338b3cf467d92a9784f92f723f3a8fa921bd6`.

---

# Architecture refactor — 2026-11-29

Source base `32f7f5be1285f89bc284b99c422f822c64d1d8c5`. Source and check
candidate `64341289cef148c632a21c5e7d18e4080f47a617`. The dedicated M1 Pro
worktree was clean at the verified remote main revision. The primary checkout
was dirty at `e73caac`, with 49 modified and 16 untracked paths.

| Evidence | Observed result |
| --- | --- |
| Baseline M1 Pro | Format and strict Clippy passed. 152 library and 16 integration tests passed. The debug SLT PTY suite passed 18 checks. |
| Baseline OMV | `t3-check -- scripts/check.sh` passed on the archived base. 260 Node and 5 Python tests passed. |
| Candidate M1 Pro Rust | Pinned Cargo 1.99.1. Format, strict Clippy, and rustdoc with warnings as errors passed. 132 library and 16 integration tests passed. |
| Candidate M1 Pro minimum Rust | `cargo +1.92.0 check --locked --offline --all-targets` passed. |
| Candidate M1 Pro release | `scripts/build-rust.sh` built a 7,910,336-byte ARM64 Mach-O. `codesign --verify --strict` passed. The release passed all 18 SLT PTY checks with Node 24.22.3. |
| Candidate M1 Pro Node 22 | The official Node 22.23.5 archive passed its published SHA-256 check. 261 Node and 5 Python tests passed, and the same release passed all 18 SLT PTY checks. |
| Candidate OMV adapter | The exact archive passed `scripts/check.sh` under `t3-check` with Node 24.22.3. 261 Node and 5 Python tests passed. |
| Candidate OMV Rust first two runs | The default run compiled and ran 132 library tests. 121 passed and 11 mutation fixtures timed out. The two-thread run ended at the 900-second wrapper deadline during compilation. Both used the same source archive. |
| Candidate OMV Rust | The same archive passed format checks, strict Clippy, and rustdoc with warnings as errors under `t3-check`. With one fixture thread and debug symbols disabled, 132 library and 16 integration tests passed. |
| Candidate OMV release | `scripts/build-rust.sh` produced an x86-64 ELF binary. The release passed 18 SLT PTY checks. |
| Final PTY fixture | The first Linux run timed out after a tab return. Focused probes dispatched exactly once. Commit `d5f8a6f` waits for the restored composer caret. The full updated suite passed 18 checks on each release binary. |
| Dependency notices | The maintained generator reproduced the checked-in inventory and notices for 273 packages. |
| Staged hook | A disposable index rejected bad Rust formatting and Node syntax while working copies were clean. The tracked hook accepted corrected staged bytes and ran on the CI-floor commit. |
| Workflow definition | `actionlint` v1.7.7 passed. The workflow runs the release PTY suite on Linux and macOS using the same pinned requirements file. |

Release SHA-256 values

- M1 Pro `bc0ffc4cc9977153faba38da242edf70036b9c36b51d26c86109cd8f56254771`
- OMV `f443dedadef81816e51fd7842fe0e7b5b94850d0932def5cd0f0c415d7e2a004`

The SLT checks cover A1–A5 conversation browsing, source-qualified tabs and
drafts, and ordered sends. They cover B1–B3 native question selection, answer
autosave, and explicit submission. Lifecycle and protocol fixtures cover
S1–S6 source isolation, settlement, navigation pins, stale targets, journals,
and explicit recovery. The fixture suite uses synthetic T3 endpoints.

The new failing-first checks reproduced a saved diff offset of 0 after
scrolling, loss of an unknown launch field, replacement of a 26-byte selected
draft by 65,538 bytes, and 260 activity source reads for a 128-row fixture.
The corrected checks observe offset 15, retain the unknown field and draft,
and reduce activity source reads to 131 for the same three-row page. Other
fixtures reject ambiguous recovery identities and preserve draft bytes when a
matching acknowledgement arrives late.

The minimum Rust check triggered a host rustup auto-update. The published
1.29.1 launcher archive passed checksum validation. Restoring it returned
the manager to 1.29.1. The project still resolved the pinned 1.99.1 toolchain.

Hosted Actions and installed Rex or native-provider acceptance remain pending.
[Progress and decisions](refactor-progress.md)

---

# Lean terminal interaction — 2026-11-15

This UX pass is based on public main `3a9e11ee6458ed714dbc11fda85a6244a1d70efb`.
It preserves the completed PR11 editor/reading mechanics and native T3 authority.

| Evidence | Observed result |
| --- | --- |
| M1 Rust checks | `scripts/check-rust.sh` passed: application/vendor formatting, strict all-target/all-feature Clippy, **152 library + 16 integration tests** |
| Rust documentation | `cargo doc --locked --no-deps` passed |
| Adapter/scripts | `scripts/check.sh` passed: **260 Node + 5 Python tests**, syntax and compile checks |
| M1 SLT PTY | **18 behavioral checks** passed on the debug candidate with `pyte==0.8.2` and synthetic native endpoints |
| Independent focused review | Terra Xhigh reviewed the implementation and rechecked corrections; reported input, geometry, reading-state and hyperlink findings were fixed and regression-covered |

Coverage includes compact Commands/Help at 40×12; actual menu arrow/Enter
behavior; multiline native answers; readable final review with deliberate
submission; keyboard paging of long reviews without a queued Enter submitting;
changed-wording dialog stamps; immediate search filtering and cancellation;
source-qualified equal-ID tab and model-override handling; visible project
grouping/collapse; source/revision-qualified question reading; pane-width
reflow after navigator changes; and bounded Markdown/table/code/source output
with native links and adjacent-pane isolation. The PTY suite also retains
Unicode/whitespace drafts, one-send activation boundaries, source switching,
copy, resize, manual reading and modal exclusivity checks.

The existing Node adapter and SLT vendor source are unchanged by this pass.
The content adaptation reuses the existing maintained Markdown/table libraries;
it adds no execution, graph, review-workflow or persistent-service owner.

These are source and synthetic terminal results, not new physical Rex,
provider-execution or human UX acceptance. The review server remains stopped.
Release build identity and staged adoption are reported separately after merge;
no installed launcher, canonical drafts/journals, credentials, Rex configuration
or M4 installation was changed by these checks.

---

# Reading and composer extraction — 2026-11-15

This focused change extracts terminal/editor behavior onto public main
`c59ca818a709057d2f6885e7073bf564254e7a9c`. The historical PR7 branch remains
closed and unmerged. Its broader layout, renderer and orchestration work is
not part of this extraction.

| Evidence | Observed result |
| --- | --- |
| M1 source checks | `scripts/check-rust.sh` passed: application/vendor formatting, strict Clippy, **135 library + 16 integration tests** |
| Adapter/scripts | `scripts/check.sh` passed: **260 Node + 5 Python tests**, syntax and compile checks; adapter source is unchanged |
| Release SLT PTY | `uv run --with pyte==0.8.2 python tests/slt_terminal.py --binary <candidate>` passed **18 behavioral checks** using synthetic native endpoints |
| M1 release build | `scripts/build-rust.sh` passed; ARM64 Mach-O; `codesign --verify --strict` passed |
| Independent focused review | Two introduced focus defects were corrected and covered; no outstanding must-fix findings |
| Existing local host read | Candidate `doctor` returned `ok: true` with authenticated metadata access; no live native writes |

Textarea tests reproduced the old whitespace/grapheme wrapping and coordinate
failures before the vendor fix. The report regression reproduced nested viewport
clipping, then passed with the full diagram owned by the outer scroll. Tests
also cover real size changes, bounded Unicode paste growth/reflow, source/caret
preservation, manual reading and tail-follow through source return/restart,
deliberate key/wheel return to the tail, and composer/modal key exclusivity.
Unchanged ordered-activation regressions still pass.

The candidate release SHA-256 is
`fd0bb005ffe0bdb4c04b7b664a0f14a5cc69b526ef349cb88e67120441caf9b7`.
It is available in an isolated M1 review session through temporary ttyd 1.7.7
(MIT) and the native T3 preview. Browser input verified Enter as newline, one
exact multiline Unicode fixture send through Ctrl+], the next retained draft,
and PTY resizing from 139×43 to 97×32 and back. Sending Ctrl+Q through the
terminal input channel exited with code 0, and the next session restored the
draft. Closing the browser pane alone disconnected ttyd but left the prior
client running after SIGHUP; its saved review state was preserved before the
task-owned process was stopped. This is not a claim of orderly shutdown on
browser disconnect.

Otis confirmed that the right-pane stream works and the native drawing/comment
annotation button is unavailable. Annotation support is a separate investigation.
The preview uses isolated fixture state, not canonical drafts or journals.
Normal launchers and the adopted M4 client were not changed. These checks do
not claim native OS clipboard receipt, M4 GUI acceptance or performance savings.
Hosted Actions were intentionally skipped.

---

# Reduced terminal candidate — 2026-11-15

This focused replacement starts at adopted Rust/SLT main `4543e73`. The large
PR7 expansion and later demo source remain historical inputs, not an accepted
merge. Unique local work, recovery inputs and the unfinished 17-card review deck
were preserved before this reduction.

The active crate excludes local Context/fael, project graph and dependency
ranking. B lists native projects/questions directly. Retired local context,
priority, preset and batch-creation commands reject dispatch; historical saved
inputs remain readable. Ordinary New uses a separate durable slot when a
historical batch form occupies its original slot. Sends preserve exact human
text; reconnect retains original uncertain-operation identities without replay.
Native T3 remains the owner of orchestration, graphs, context and requests.

Current M1 checks:

| Check | Result |
| --- | --- |
| `scripts/check-rust.sh` | Format and strict Clippy (application/vendor) passed; **129 library + 11 integration tests** passed after both review corrections |
| `scripts/check.sh` | **259 Node + 5 Python tests** passed; adapter source unchanged after that run |
| Dependency notices | Maintained generator recorded **274 upstream packages**; surviving locked versions were preserved |
| Whitespace | `git diff --check` passed |
| Release SLT PTY | **15 outcomes** passed with the rebuilt binary; synthetic native endpoints, no provider calls |
| M1 release | `scripts/build-rust.sh` passed; ARM64 Mach-O, `codesign --verify --strict` passed |

The release is **7,872,992 bytes**, SHA-256
`4056b0a7d4b93d89cc53625e47db4f25abb7a9d69181d5e75ffecea704425ed6`. Signature verification is
the build artifact’s ad-hoc integrity check, not notarization.

Toolchain: Rust/Cargo 1.99.1, Node 24.22.3 on macOS ARM64. Historical
results below remain evidence for their original source; they do not certify
this reduced candidate or installed-host adoption.

Follow-up native adoption on 2026-11-15 repaired the dedicated generic HTTP
credentials through the installed CLI on each execution host, preserving their
original files privately, intended environment/account and host configuration.
The grants retain `cli-issued-session` with only orchestration read/operate and
filesystem read scopes. The maintained Node executable path replaced the stale
M1 versioned path through a guarded one-field profile repair. The source's HTTP
401 guidance now describes rejection without prescribing renewal or asserting
expiry; its 26 focused adapter tests passed. Separately approved native MCP
profiles remained unchanged and independently passed reads on runtime `4695`.

M1's rebuilt candidate completed a live disposable conversation: one exact
multiline Unicode message was acknowledged, the next draft survived restart,
and the original native turn completed with the expected response. The user
answered its question through native T3 before the terminal driver opened the
form, so this does not claim a live terminal answer-form pass. The existing
source/fixture question tests remain their own evidence. The disposable source
was settled with an exact-source acknowledgement; no pending request or client
operation remained. Driver targeting failures before that send were retained;
they created no native message and affected only isolated test state.

M4's normal release pointer was guardedly published to the exact verified ARM64
binary above. Version, hash, signature integrity and authenticated doctor checks
through both existing execution-host routes passed. All existing draft/recovery
and other state-file bytes were preserved; only the intended profile Node path
changed. Previous release and exact profile bytes remain available for guarded
rollback. No GUI, physical key/clipboard, visual or audio checks ran on M4.
PR9's hosted Ubuntu Rust, macOS Rust and adapter/scripts checks all passed.
No performance-gain claim is made.

Native T3 preview/annotations are the default review surface. The optional local
Rex reviewer has no Artifact API dependency. Its unchanged single-fixture proof
covers draft/history persistence and deliberate return to the original thread;
PTY Kitty acknowledgements alone do not establish native pixels or key handling.
A fresh native M1 Rex check additionally received a real Kitty capability
acknowledgement, entered the card screen, saved/revisited a Unicode fixture
comment through native input and exited normally with code 0. Its exact owned
background tab was closed after saved-file readback; unrelated layout/focus was
unchanged. The live server was preview14/API12; the installed CLI was preview19.
This qualifies protocol acceptance and lifecycle, not physical image pixels or
keyboard chords. This thread has no callable Rex MCP connector; C supplied its
separate MCP/native Lua findings. No new renderer or layout framework was added.
The unfinished D01–D11/AM01–AM06 deck and user comments remain untouched.

---

# Revised Rust/SLT integration — 2026-11-05

Current source integrates maintained Rust `58cb5f8b0dc4df27a2b414fa95903112a58783c8`
and relevant later preserved UX behavior into the isolated SLT client. The
active runtime is `subinium/SuperLightTUI@d4537d74f4b42188e06cb224fbfe7684397897fb`,
v0.26.0, with maintained vendored patch `ordered-activation-v2`. The checked
implementation at `cb8decd` includes supported Env routing and accurate browsing
notices, persistent navigation Pins and exact
post-action metadata, retaining the `c0cee63` shutdown-lock correction and
`529d9ec` submission/compact controls, `5941463` geometry/modal/provenance and
`b58644d` search fixes. No installed
launcher, GUI, configuration or T3 service was changed by these checks.

| Check | Current result |
| --- | --- |
| Formatting and whitespace | `cargo fmt --all --check`, standalone vendor fmt, `git diff --check` passed |
| Clippy | `cargo clippy --locked --all-targets --all-features -- -D warnings` and `cargo clippy --locked -p superlighttui --lib -- -D warnings` passed |
| Rust tests | `cargo test --locked --all-targets`: **148 tests** passed across the library, forms, protocol and SLT activation suites |
| Adapter/scripts | `scripts/check.sh`: **257 Node + 5 Python** passed, including syntax/compile checks |
| Rust documentation | `RUSTDOCFLAGS='-D warnings' cargo doc --locked --no-deps` passed |
| Release | `cargo build --locked --release` passed on macOS ARM64 |
| Active SLT PTY | `uv run --with pyte==0.8.2 python tests/slt_terminal.py --binary target/release/t3oxide`: **15 outcomes** passed |
| Locked attribution | 290 upstream packages inventoried, including the local SLT base/patch and modified-file hashes; both upstream MIT notices retained; registry archives have Cargo checksums |

Actual toolchain: Rust/Cargo **1.99.1**, Node **24.21.0**, PTY Python **3.12.15**.
The manifest minimum is deliberately **1.92**, required by ascii-dag; this is not
a claim that a 1.92 toolchain was tested. The release is **8,933,104 bytes**;
SHA-256 `f057821d5957676a89b09ee21e83a45d5590c6da1f86f2babf20f94db6a2b4d2`
at `cb8decd`.
No current performance or resource-saving comparison is claimed.

The first hosted Ubuntu run failed two immediate state-reopen tests because a
parallel helper's inherited descriptor could retain the advisory lock after
the client owner closed. State teardown now explicitly releases its lock before
closing the descriptor. A deterministic duplicate-descriptor regression failed
before the fix and passes afterward: a live owner remains exclusive, owner exit
allows reopening, and closing an old inherited descriptor cannot unlock the new
owner. All 141 Rust tests, formatting and application Clippy passed locally after
this correction. All three hosted checks passed on `c0cee63`: Ubuntu Rust,
macOS Rust, and the native adapter/scripts. The corrected local release also
passed all 14 PTY outcomes. The native trial below used the separately frozen
`39c09d0` artifact, SHA-256
`8ec12829528ffeab999523c13526edc0330047318eff2b76161d1d7d541f0739`.

The release PTYs use the actual `run_async_with` entry point at the configured
60 FPS cap and synthetic native endpoints through the real adapter/journal.
One PTY write containing `first` + Ctrl+Enter Press/Release + `second` produces
payload `first` and next draft `second` before the delayed result. Accepted,
definitely rejected and lost-ACK cases retain the next draft across restart;
uncertainty retains the exact original pending record. No restart retries it.
Rejected attempted text remains source-qualified in Prompt recall, alongside
the existing host journal; it is never restored over the next draft.

The same suite verifies batched Ctrl+P + `help` + Enter and `/help` + Enter
without newline/send, pointer
Send around edits, keyboard and pointer modal Continue around edits and queued
tail, exact multiline Unicode paste/plain Enter, independent restored tab
drafts, source-backed question inventory and one explicit acknowledged answer.
Compact 86×31 controls/metadata remain visible and drafts survive 140×38 ↔ 86×31
resize. These are terminal-cell measurements, not a pixel-window acceptance.
TestBackend regressions verify compact/normal control hit targets, copy focus,
modal focus, opt-in/default batching, multiline paste, key release, Tab/BackTab,
click-on-release and bounded queue progress without fresh input.

SLT's default reader-level Ctrl+C exit previously ran before widget input.
The client now disables that default. A focused selected composer consumes
Control/Super A/C; source tests distinguish unselected and unfocused input.
Release PTY Control A/C Press/Release emits OSC52 with the exact selected draft
and keeps the process alive. Unselected Ctrl+C also keeps it alive. This does
not verify OS clipboard receipt, Rex key forwarding or native Cmd+A/C.

The corrected source binds source-sensitive actions to actual SLT focus before
capturing the mutation target. A focused runtime regression clicks the displayed
conversation's textarea after highlighting another row, then verifies Ctrl+T
settles only the displayed source. The opt-in runtime also isolates focus-changing
Control/Super, Escape and function-key activations before their queued input tail.

Search pages no longer own an already-open source's qualified project identity;
the active snapshot and native project inventory retain Mode B graph navigation
when that source is absent from search results. Additive persisted activity records
retain the last actually observed substantive event through lifecycle-only shells.
Reopen and accepted-page regressions verify read G0 → unopened G1 → running/null
remains unread until G1 is opened. Activity eviction atomically expires matching
read markers; a 1,024-source paging/reopen regression verifies eviction cannot
revive G0. Other environments retain their markers. Unknown generations are
never fabricated.

Native acceptance of frozen `529d9ec` exposed flowcharts painting above opaque
modals and reading jumps returning to the bottom after tab switches. Normal SLT
text rows now paint reports and styled graph runs in overlay order; regressions
cover opaque modal opening/dismissal, wide labels, selection colours and retained
prior-frame click identity. No vendor change was needed for either correction.

The active scroll binding now accepts deferred bounds before applying an explicit
jump, returns accepted feedback instead of its previous input tuple, and persists
the qualified anchor before tab actions. The production callback-order regression
covers both loaded-jump and Find/Go to: bottom → first source → immediate tab switch
→ return; it checks the exact saved row/digest/width/inner offset/follow state and
in-memory return tuple. Resize retains pending navigation until geometry is valid;
idle frames keep the anchor, content growth follows the tail, and manual wheel
scrolling leaves it. The frozen `39c09d0` native retest subsequently passed both
modal composition and immediate jump/tab/resize restoration.

The earlier frozen `529d9ec` M1 trial independently passed physical multiline
Unicode Mac selection/copy/paste in explicit Rex editing mode, exact title-result
reopening with its draft, model Apply, compact 86×31 controls, ordinary terminal
shortcuts after exiting the mode, and one exact physical Ctrl+Return dispatch.
That mode is manual and client-wide. The later frozen `39c09d0` trial also passed
physical Command Palette entry, focus return, visibly selected multiline Unicode
copy/paste, Escape exit and ordinary terminal shortcuts. No automatic editor
lifecycle is claimed. These results qualify their frozen artifacts, not
installed M4 adoption.

The `39c09d0` M1 trial additionally passed exact source/draft reopening after
environment/project searches, displayed-source Ctrl+T targeting, plain Enter,
slash completion, one physical Ctrl+Return without a pane, and a fresh native B
answer acknowledged by its original source. It reproduced one unresolved
acceptance finding twice: settling a pinned disposable conversation clears its
native pin, restore leaves it unpinned, and the client still shows Pins membership.
The navigation-tag correction below subsequently passed focused native
confirmation and installed M4 acceptance. No task-owned Failed lifecycle or exhaustive native generation
coverage was completed; source checks remain the evidence for those paths.

Navigation Pins now use the T3-owned `t3oxide:navigation-pin` tag. One explicit
tag command changes navigation intent without changing native shelf pins,
settlement, snooze, read state or run state. Existing shelf pins are not migrated.
Marker-only changes qualify the source revision even when `updatedAt` is stable.
Pin discovery precedes pagination and includes settled sources and children.
Writes are enabled only for the source-verified nightly `4179` tag contract;
unknown releases retain reads. The source reuse record identifies that contract.
The new client sends additive `navigation-pin` / `navigation-unpin` actions;
older `pin` / `unpin` requests retain native shelf behavior. A shared-adapter
regression verifies older clients cannot accidentally change the navigation tag.

Acknowledged actions return a complete, exact-source row from one authoritative
snapshot. The client replaces retained metadata without resetting search, scope,
drafts or reading positions. A failed post-read keeps the authentic acknowledgement
and exposes stale metadata; it cannot retry the mutation. Focused Rust/Node
regressions cover pin/read/run/settle/restore/unpin, marker-only changes, lost ACKs,
post-read failure, unsupported releases, older pages and another environment.

Consequential review of the pin correction found lane changes during loading,
marker refreshes using an older search, and volatile metadata in durable ACKs.
The correction queues the selected lane even while a read is running, invalidates
the latest queued/in-flight query, and requires matching query/search/Pins scope
before merging loaded rows. Durable receipts now contain only stable acceptance
fields; fresh metadata decorates the response afterward. Focused regressions
exercise both read-order races, all three merge-identity dimensions and two
helpers acknowledging one operation with different authoritative metadata.

The focused `ee6098e` M1 trial confirmed real marker persistence through
settle/restore and restart, native shelf separation, explicit Unpin and exact
absent-page targeting. It exposed Ctrl+T choosing Settle after settled Unpin
removed the displayed source from Pins. The shortcut now reads the same retained
active-source summary as mutation dispatch; its focused regression verifies
Unsettle when the source is absent from loaded rows. The frozen `61dc5d0` M1
retest passed: one physical composer Ctrl+T produced exactly one native Unsettle,
with no extra Settle, and retained tags, shelf fields, draft, reading anchor,
query and scope. Its disposable fixture was restored and task client exited0.

The journal also accepts a validated legacy decorated ACK with the same stable
acceptance fields. It checks the original operation/payload binding and any
optional source/action, preserves the existing receipt, and never redispatches a
saved acceptance. Mixed-helper and conflicting sequence/source/action checks
pass; older helpers themselves retain their historical behavior.

Existing passing coverage retains source/revision-qualified acknowledgements,
same-byte newer drafts, cancellation with fresh unsaved answers, graph
keyboard/mouse/Unicode/clipping, TermiFlow drawing and context provenance,
reopen/history/budgets/degradation/recovery inputs. No performance or latency
budget is inferred from these regressions.

Independent consequential Sol review cleared `741d4c2` and the final pin, refresh
and compatible-receipt changes at `61dc5d0`; all three hosted checks passed on
`61dc5d0`. The narrow shutdown-lock fix has its deterministic regression and
passing hosted checks. Later Env routing and notice corrections retain those
unchanged source results and have focused release-PTY coverage. The PTYs are
synthetic endpoint evidence; they never use a provider or certify a native Rex
chord. Internal tabs are supported. A supported draft-safe
native pop-out has not been established; no bridge or global pane binding is
introduced here.

Installed M4 acceptance used the normal launcher and original profiles through
both execution-host routes. Frozen `61dc5d0` passed A/B source navigation,
Markdown/flowcharts, opaque modals, native question-draft/acknowledged-answer,
physical manual-mode Unicode copy/paste, newline, slash-command Enter, one
Ctrl+Return dispatch without a pane, mouse Send, search/source reopening,
independent drafts and a no-flags normal restart. Ordinary inactive terminal
copy and the existing Cmd+Enter pane action also passed. Each send/answer has
its original durable native receipt; the disposable fixture completed with no
pending requests or operations.

That trial exposed the sidebar Env action naming an unsupported command.
`1b63b95` routes it to the existing environment-scope action. The exact old
release failed the new click-to-dialog PTY regression; the correction passes.
Physical normal/compact Env checks then passed on M1, and the normal adopted M4
client correctly filtered both hosts and All while retaining its attached source
and draft. The test noticed a stale footer saying All sources after an individual
host selection. `cb8decd` refreshes that notice after the effective scope changes;
the release PTY now selects a host and checks its actual name. Native filtering
was already correct. This last wording correction has source/PTY evidence,
without a separate physical retest.

M4's normal release pointer was explicitly swapped only after M1 acceptance;
previous releases remain available. The final `cb8decd` wording-only executable
was subsequently published through that pointer with its exact hash verified;
its adapter and native behavior are unchanged from the physically checked build. Eight drafts and 26 reading positions,
including all seven original drafts and 24 original positions, are preserved.
The bounded recall list rotated four old entries during test sends; after all
test clients closed, a guarded selective cleanup restored the exact original
24-entry history and retained the test history, original snapshots and native
ACKs separately. No unrelated fields were restored over newer state. All task
clients exited0, owned tabs closed, and clipboard, focus, bounds and input methods
were restored. Protected sessions and power guards remained untouched. Separate
Rex/configurator deployment owns later terminal/network configuration changes.

Precise limits:

- Native respond has no revision CAS. Adapter preflight checks the full original
  offer before dispatch; it cannot provide server-side atomic revision checking.
- Current native offers expose no dependency-edge/coverage capability. petgraph
  retains source-qualified reasons/cycles when provided; active coverage is
  **Unknown**, with native admission order retained. Lineage/prose/rank never
  fabricates a dependency or a human obligation.
- TermiFlow renders Mermaid flowcharts only, without per-node source colours.
  Unsupported syntax/configuration, ambient behavior/debug overrides, viewport
  overflow and rendering-budget limits retain original source. Explicit Config
  avoids home configuration; observed process inputs qualify cache identity.
- Local context captures completed non-excerpt source items explicitly. It does
  not ingest transcripts automatically or claim a complete conversation.
  File/directory fsync and recovery checks establish the syscall boundary,
  not sudden-power-loss behavior of Apple storage. Damaged-store totals are
  exact for safely parsed evidence and explicitly incomplete.
- Native shell pages and project inventory are bounded with incompleteness
  visible. Compact shells can omit unseen mid-run replies; no fabricated activity
  timestamp or count is substituted for missing native evidence.

The historical 2026-11-02 record below is retained unchanged as evidence for its Ratatui input. Its test totals, binary digest, PTY captures and comparative resource measurements do not describe this SLT revision.

---

# Rust implementation verification

Verified on **2026-11-02**. All recorded source, protocol and synthetic terminal gates passed. These results do not certify an installed user environment.

## Inputs and build identity

- Existing-client baseline: `e73caacd673d1a9bbceea8a7ed240b2a068ba5a7`.
- Reviewed T3 contracts: `ac8dce0cc3abd8a337f2d806b5082a6834b9b81a`; see [contract evidence](rust-contracts.md).
- Execution host: Linux x86_64; Rust/Cargo 1.99.1, Node 24.22.1, Python 3.12.14. The isolated baseline used Go 1.26.10.
- Rust release: `t3oxide 0.11.0 · Rust / Ratatui`, 3,324,744 bytes. SHA-256: `5f2554961bad5b942fae76c07dc4e26fa6e68c79cc9ef6579805d91b684a8721`.

Rust used the checked-in release profile (thin LTO, one code generation unit, stripped). The isolated unchanged baseline used `CGO_ENABLED=0`, `-trimpath`, `-ldflags='-s -w'`. The new application has no Go runtime.

## Completed gates

Commands, counts, binary identity and artifact hashes are in [checks.json](evidence/checks.json).

| Gate | Result |
| --- | --- |
| Rust formatting | `cargo fmt --all --check` passed |
| Clippy | All targets passed with `-D warnings` |
| Rust tests | **81 library + 3 integration** tests passed; [full log](evidence/rust-tests.log) |
| Companion and scripts | **237 Node + 5 Python** tests, syntax checks and compilation checks passed; [full log](evidence/adapter-and-scripts.log) |
| HTTP/WebSocket/stdio recovery | Four SIGKILL cut points for each of Stop, approval and question passed; [log](evidence/loopback.log) |
| Release and package | Linux release and packaged `dist` binary passed with identical SHA-256; [package log](evidence/packaged-build.log) |
| macOS source checks | All targets compile-checked for ARM64 and Intel; these are not Mac runtime, linking or signature checks |
| Real PTY acceptance | **41 recorded outcomes** passed on the release binary; [complete data](evidence/terminal-evidence.json) |

Real PTYs exercise both modes, control bytes, Unicode paste, mouse/resize, durable drafts/forms, external editing, requests, Stop, empty/messaged launches, model/options/overrides, history and host failure/reconnect. They also verify filtering, preview and server search without retargeting, loaded-text find/copy, local project/rank controls and partial task filing resumed through durable receipts.

Lost-acknowledgement recovery uses the original ID/payload with **one native effect**; disconnect/restart never resends automatically. Lifecycle tests cover newer identical drafts and late acknowledgements after source changes. PTYs exposed and corrected legacy Crossterm Ctrl+4/5 decoding for Ctrl+\/Ctrl+].

## Same-host resource comparison

Three fresh processes per client used the same synthetic native environment, active conversation, 140×38 terminal, three scheduled stream updates and 1.5-second idle window. Values below are **median (minimum–maximum)**. Tree RSS includes the Node companion.

| Measurement | Rust release | Pinned Go baseline |
| --- | ---: | ---: |
| Client RSS, KiB | 5,444 (5,412–5,684) | 29,004 (28,840–29,188) |
| Process-tree RSS, KiB | 47,768 (47,556–47,992) | 71,332 (71,176–71,380) |
| First transcript observed, ms | 156.84 (156.61–157.57) | 209.56 (208.94–213.52) |
| All three stream updates visible, ms | 516.71 (515.17–520.19) | 570.13 (569.01–623.12) |
| Idle client/tree CPU, ms | 0 / 0 (all samples) | 20 / 20 (all samples) |
| Idle terminal output, bytes | 0 (all samples) | 0 (all samples) |
| Live processes | 2 (all samples) | 2 (all samples) |
| Executable size, bytes | 3,324,744 | 15,941,794 |

In this workload, median client RSS was **81.2% lower**, and summed process-tree RSS was **33.0% lower**. These are bounded fixture measurements. RSS can count shared pages more than once; it is not macOS physical footprint. CPU resolution was 10 ms, so zero recorded ticks does not mean zero CPU work. Screen observations poll every 50 ms; filesystem caches were warm. Stream-ready time includes three intentional 100 ms fixture updates. These samples establish no physical paint, production provider, SSH, battery or large-history performance result.

## Reproduction and genuine host requirements

Reproduce with the commands in [contract evidence](rust-contracts.md#verification-fixtures); use `--baseline` for the isolated Go comparison. [Developer](evidence/developer.txt) and [AgentBox](evidence/agentbox.txt) captures contain synthetic data. These are terminal-text captures, not physical screenshots or paint measurements.

Installed authentication, actual SSH routes, provider execution and native terminal behavior still require the machines that own those resources. macOS target checks do not replace those checks. Updated companion files enable `inclusiveThreadList`; older protocol-compatible helpers may omit collapsed children from loaded metadata. Native server search remains separately available when advertised. No installed T3 service, productive thread, user configuration or user state was accessed or changed by these fixtures.
