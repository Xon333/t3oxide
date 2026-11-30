# Rex-native workspace

| Source and terms | Reuse |
| --- | --- |
| [Rex Server API](https://www.superlogical.com/rex/docs/automate/server-api), [Lua and actions](https://www.superlogical.com/rex/docs/customize/actions), [OSC 7501](https://www.superlogical.com/rex/docs/build/program-status) | Use native window, split, float, focus and status methods. Test against the advertised API on M1. |
| [Fleet Launcher](https://github.com/Xon333/fleet-terminal/pull/170), [terminal-browser Rex adapter](https://github.com/zenbu-labs/terminal-browser/blob/690f59f2d98cafc5f36f2c1db4c764a1b5f3aa39/pixel/packages/pixel/src/terminal/terminals/rex.ts) (MIT) | Adapt named workspace reuse, exact block targeting and direct process arguments. The Rex CLI is the boundary. |
| [SLT 0.26.0](https://github.com/subinium/SuperLightTUI/tree/d4537d74f4b42188e06cb224fbfe7684397897fb) (MIT), [Ratatui 0.30.2](https://github.com/ratatui/ratatui/tree/v0.30.2) (MIT) | Use the existing loop, named focus, variable-height list, textarea and terminal output. Ratatui styles remain at the Markdown table boundary. |
| [Codex OSS TUI](https://github.com/openai/codex/tree/83086188ae0614bd882818ff1aa23f3194962012/codex-rs/tui/src) (Apache-2.0) | Adapt `bottom_pane/list_selection_view.rs` result window and full-width selection. Use `chat_composer/footer_state.rs`, `wrapping.rs` and `chat_composer_history.rs` for contextual hints and input fixtures. |
| [T3 Code](https://github.com/pingdotgg/t3code/tree/66cc44d75b95b76933443b6864054a5354d52c27) (MIT), [Fleet hub routing](https://github.com/Xon333/t3/blob/76cf2a2945c5cb97e80ea03d6ecd80e31d7032c1/workflows/lib/hub-routing.json) | Port native shelf order from `packages/client-runtime/src/state/threadSort.ts` and its Sidebar tests. Load Fleet's existing manifest at the configured local path. |
| [t1code](https://github.com/maria-rcks/t1code/blob/aeb4ce033e6e66f8c286734f5a5fba85f601c475/apps/tui/src/responsiveLayout.ts) (MIT) | Adapt sidebar visibility based on available conversation columns and size the composer for its pane. |
| [Loupe v1.8.0](https://github.com/0xBreadguy/loupe/tree/d096962b51f859c55189e16b0a5a5da204e3385b) (MIT) | Adapt the formal-question distinction from `checks/fixtures/asks-counts.json` and use the low-noise Activity pattern. Read from the existing authenticated companion. |
| [pulldown-cmark](https://github.com/pulldown-cmark/pulldown-cmark), [tui-markdown](https://github.com/joshka/tui-markdown), [nucleo-matcher](https://github.com/helix-editor/nucleo) | Retain the Markdown parser, table renderer and fuzzy matcher already in the lockfile. Cache parsed report blocks and measured items by source, item revision and geometry. |

The concurrency change reuses the state serializer, original migrations,
atomic file replacement and companion receipts. Rust's standard file-lock API
provides per-source leases. Rex owns layout and status presentation.

# Current SLT contract and reuse — 2026-11-04

The revised owner contract supersedes the historical Ratatui direction below. Source integration reuses maintained Rust commit `58cb5f8b0dc4df27a2b414fa95903112a58783c8` and relevant later uncommitted UX behavior from the preserved recovery checkout. The bound dirty Go checkout and recovery source are not mutated.

| Role | Pin / licence / API | Reuse and boundary |
| --- | --- | --- |
| Main terminal runtime, focus, output | `subinium/SuperLightTUI@d4537d74f4b42188e06cb224fbfe7684397897fb`, v0.26.0, MIT; `src/runtime/async_run.rs`, `src/context/runtime.rs`, `src/context/widgets/text_input/textarea.rs` | Maintained library package in `vendor/superlighttui`, patches `ordered-activation-v2`, `textarea-word-wrap-v1`, `textarea-viewport-v1`, and `textarea-text-limits-v1`; full upstream MIT notice and base/modified-file identification retained. One `run_async_with` handle, wake-aware sender, deadline wakes and join. Opt-in activation boundaries reuse SLT's existing pending-input queue and `request_frame` wake. Word wrapping, row measurement and editor coordinates share one whitespace-preserving grapheme map; the viewport clamps to the last full page after growth or reflow. |
| Stable forms | SLT state plus `inferadb/teapot@a7c4601f5f31dccb0556839c4df4f85e2459e46f`, MIT OR Apache-2.0; `src/components/select.rs` and `multi_select.rs` | Reuse value/label separation as an interaction model, without copying source or importing its Rust 1.92 alpha runtime. Native request IDs/revisions and durable answer drafts own identity. |
| Native data and recovery | Maintained T3oxide Rust transport, projection and Node adapter from `58cb5f8`; current T3 contract evidence in `rust-contracts.md` | Retained exact operation journal, no automatic retry, native request revision preflight, source/revision/operation-qualified acknowledgement. Native respond has no revision CAS; adapter preflight is not server-side atomic CAS. |
| Persistent navigation Pins (A3 / S2) | `pingdotgg/t3code@9e85538535c8553901351112ab02dd1dd62db5ee`, MIT; `packages/contracts/src/orchestrationV2.ts` (`thread.tag.set`), `threadTags.ts`, `environment.ts`; server `Orchestrator.ts`, `ProjectionStore.ts`, orchestration `http.ts` | One existing tag command with original operation ID sets/removes `t3oxide:navigation-pin`. Native tags own membership; `pinnedAt`/`pinOrderKey` remain distinct native shelf fields. No compensating repin, migration, inferred tag write, new backend or dependency. |
| Markdown and flowcharts | SLT same MIT pin; `dnvt/termiflow@cdd62fe1717aad26fe53ca1b0ad07454aa4f0e76`, 0.2.9, MIT; public parse/measure/layout/render APIs | `reports.rs` uses explicit Config, complete label widths, geometry/source/content memoization and warnings. It avoids home config loading. Ambient behavior/debug overrides cause source fallback; terminal dimensions enter cache identity. Flowcharts use ordinary SLT text rows so clipping and modal paint order remain native. Flowcharts only; unsupported Mermaid retains unchanged source. |
| Durable context | `zecalis/fael@b00e312cc2c313e0595bb0a32214e914439105a8`, fael-core 0.0.1, MIT; Row/Log/find/page/render_page | `context_store.rs` reuses the actual journal/open-row/query engine. Owned immutable events and full source blobs use file fsync, atomic publication and directory fsync. Traversal/parse/hash failures and recovery inputs are explicit degradation. Packs expose exact known totals, omissions, source revisions and hashes. `/context-save` is explicit capture; there are no hooks or automatic transcript ingestion. |
| Dependency synthesis | `petgraph/petgraph@162903562ce5b00cdba390a0d9c1bb80f1c75bf5`, 0.8.3, MIT OR Apache-2.0; StableDiGraph/toposort/kosaraju_scc | `attention_rank.rs` preserves explicit source-qualified dependency reasons and cycle groups. Only admitted native human questions can participate. Current native offers expose no dependency-edge/coverage capability, so active coverage is Unknown and admission order is retained. |
| Persistent project graph | `AshutoshMahala/ascii-dag@3e0eb3eb36c3871a2b1259d8eac4fcfd4eef34eb`, 0.11.0, MIT OR Apache-2.0; Graph/ScenePlanner/TerminalRenderer/scene hit_test | `project_graph.rs` adapts actual layout/hit geometry to styled SLT text runs, explicit viewport bounds and Unicode labels. Normal layout painting respects overlays; the graph container bubbles clicks from its painted rows. Host owns same-region levels and source selection. This replaces the uncleared graf integration without copying GPL source or relicensing t3oxide. |

The verified navigation-tag contract is the public source for
`0.1.8-nightly.20261104.4179`; the maintained descriptor has no tag-write
capability bit. The adapter explicitly qualifies that exact release rather than
inferring command support from optional stored tags or shelf pin capability.
Other releases retain reads and report navigation Pin unavailable. This is
source compatibility evidence, not independent installed-build provenance.
The additive adapter actions are `navigation-pin` / `navigation-unpin`. Existing
`pin` / `unpin` requests retain native shelf semantics and their advertised
capability, including older clients and recovery records.
The untrimmed shell request omits both `omitIdleSubagents` and
`omitOlderSettled`; navigation membership is filtered before bounded pagination.
Post-action metadata comes from one fresh authoritative shell and replaces
complete source-qualified rows. Failed post-reads preserve the authentic ACK
and expose stale metadata without retrying a mutation. Native visibility
preflight remains non-atomic; the existing journal and explicit same-ID
reconciliation protocol are unchanged.

The completed input reuse evaluation found no public tail-defer API in this
SLT pin. A private textarea hook cannot order pointer/modal activations; a
caller-owned frame loop would transfer terminal ownership. The narrow library
patch instead renders preceding edits, activation alone, one input-free
layout/focus frame, then queued input. Its default remains upstream batching.
Enter, Escape, function/Control/Super key and pointer activation boundaries share the
existing queue; key releases, paste, Tab/BackTab and click-on-release retain
their semantics. No second input reader, queue or scheduler is introduced.

Prompt state remains controller-owned: one fsynced transaction stores the exact
source-qualified operation, preserves attempted text in Prompt recall and
detaches the submitted draft before dispatch. Subsequent edits own a new cache
generation. ACK preserves them; definite rejection retains attempted text and
the host journal; uncertainty retains the original pending operation. Recovery
never changes its ID or payload. Controller actions and modal/focus changes
request supported SLT frames. Compact navigation uses bounded existing rows;
send metadata gets its own row when the composer is narrow.

Reading anchors use SLT's accepted scroll binding and source/digest-qualified
previous-frame message geometry. Explicit jumps wait for valid bounds after
resize, retain navigation intent, and persist before tab actions. The compatibility
renderer holds only the copied measurement index for loaded-content callers.
Deferred raw buffer copies paint after modal overlays in this pin, so diagrams
and graph rows use ordinary text composition rather than that deferred path.

Full-licence/history evaluation found no established compatible implementation revision for the selected FrankenTUI, Eidetic and beads sources. Their OpenAI/Anthropic rider is not plain MIT; running a CLI/subprocess does not avoid it. No restricted implementation is copied, linked, installed or executed. FrankenTUI's immediate pre-rider parent has no licence, Eidetic's MIT parent has planning documents only, and beads has the rider at its root. A3S's selected manifest/README say MIT but no licence file or additional grant was established, so no A3S source is copied. Owner decision 10a preserves all requested roles; it does not authorize silently dropping them or changing T3 authority.

The lean reuse gate applies before filling a material uncovered implementation gap. Routine glue covered by inspected native/SLT APIs reuses that evidence. The selected equivalent graph/diagram libraries run inside SLT without a second terminal loop. Native Rex input and draft-safe pop-out need actual native integration checks. Historical measurements below apply only to their identified inputs.

---

# Rust source decisions

Source review: 2026-11-02. This records inspected implementations and the decisions
they support. Dependency versions are fixed by `Cargo.lock`; source review SHAs
below identify the upstream material considered, not vendored applications.

## Foundation

Use one renderer, Ratatui, with Crossterm input. Ratatui's cell buffer and terminal
diff already solve clipping, wide graphemes, resize and minimal terminal output.
Do not add a second framework or maintain a private ANSI renderer. Application
events own state changes; render only after relevant changes and coalesce bursts.
Use the maintained Ratatui textarea for Unicode editing, selection, undo/redo,
wrapping and mouse cursor mapping. Use tui-markdown without its optional syntax
highlighter: this retains semantic Markdown while avoiding a regex engine and
syntax database in the client.

| Source | Inspected implementation and license | Decision |
| --- | --- | --- |
| [Ratatui](https://github.com/ratatui/ratatui/tree/3fdb4a0b95111b4c0fb1ee9838dfba05b806b8a5) | `ratatui-core/src/terminal/render.rs`, `ratatui-core/src/buffer/buffer.rs`, `ratatui/Cargo.toml`, `examples/apps/async-github/src/main.rs`; MIT | Direct library reuse for layout, buffered diffs, lists, paragraphs, borders and test backend. Keep the entire frame valid on every draw; let Ratatui emit only changed cells. The example's fixed 60 Hz redraw is unnecessary for an idle client. |
| [Ratatui textarea](https://github.com/ratatui/ratatui-textarea/tree/ratatui-textarea-v0.9.3) | `src/textarea.rs`, `src/input/mod.rs`, `examples/minimal.rs`, `examples/wrap.rs`, manifest and `LICENSE.txt`; MIT | Historical editor dependency. The current terminal uses SLT for caret, selection, wrapping, and undo. The controller keeps only the draft text. |
| [tui-markdown](https://github.com/joshka/tui-markdown/tree/tui-markdown-v0.3.13) | `tui-markdown/src/lib.rs`, `tui-markdown/Cargo.toml`; MIT OR Apache-2.0 | Direct dependency with `default-features = false`. Reuse its pulldown-cmark-based renderer and pane-width table layout; retain exact original message text separately for copying and recovery. Images remain descriptive text; rendering does not fetch resources. |
| [nucleo-matcher](https://github.com/helix-editor/nucleo/tree/355938f0eeeeec040c02b93b8105aa508e6922b5/matcher) | `matcher/Cargo.toml`, `matcher/src/pattern.rs`, `matcher/LICENSE`; MPL-2.0 | Direct, unmodified `nucleo-matcher` 0.3.1 dependency for Unicode-aware fuzzy matching and scored action ranking. Reuse the matcher alone, not the threaded indexing application. The MPL license and an exact source download link accompany distributions; no upstream file is modified. |
| [FrankenTUI](https://github.com/Dicklesworthstone/frankentui/blob/0f5bd2444753d84ab9f5e2ac37033fcc8568d218/LICENSE) | Repository inventory and full license rider | Excluded. The rider withholds rights from specified parties and expressly includes analysis, testing and benchmarking. No code, algorithm translation, assets, dependency or benchmark is incorporated. The license is the decisive boundary; no claim of permitted implementation reuse is made. Ratatui independently supplies the required rendering primitives. |

## Workspace interaction

| Source | Inspected implementation and license | Useful behavior and boundary |
| --- | --- | --- |
| [Herdr](https://github.com/herdrdev/herdr/tree/ee5bfb5041bb3e4a49d591c72308aae3c81ecdde) | `src/render_signal.rs`, `src/client/endpoint/health.rs`, `src/client/shell/workspace_navigation.rs`, `Cargo.toml`; Apache-2.0 | Coalesce render requests; distinguish connection establishment from established transport health; bind navigation to endpoint identity and snapshot generation. Preserve the current selection while a request awaits authoritative state. Do not import Herdr's server, PTY ownership, terminal emulator, agent hooks or session manager: T3 already owns execution. |
| [Herdr T3 Focus](https://github.com/JinJieBeWater/herdr-t3-focus/tree/84c7c7280e7c1ff6c815ee9aa314e32f2bdec32b) | `mods/t3-focus/main.js`, `mods/t3-focus/mod.json`; Apache-2.0 | Attention, Working and Settled are meaningful views of the same conversations. Settling is explicit and bound to the observed turn; merely viewing a conversation is not settling it. New work revives attention. Pinned items and parent/child context remain available. Apply these interaction principles to native T3 identities, not Herdr terminal labels or JavaScript modules. |
| [Herdr T3 layout](https://github.com/JinJieBeWater/herdr-t3/tree/bf05b354f5fc1ed80106a0d3fc7e02f0801d90b6) | `layouts/herdr-t3.json`; Apache-2.0 | Stable sidebar, work surface and focused-agent surface share a layout. Adapt the hierarchy to terminal dimensions with a compact mode and explicit focus. Do not import GPUI, pixel dimensions or the mod system. |
| [TUIOS](https://github.com/Gaurav-Gosain/tuios/tree/13dbd614969eabb6f57f23bf6799f21c96d80830) | `internal/app/command_palette.go`, `command_palette_nav.go`, `inbox_lifecycle.go`, `master_layout.go`, `frame_render.go`; MIT | One discoverable action catalog with visible current shortcuts; keyboard and mouse address the same actions; explicit pane focus and zoom; per-workspace viewing preferences; attention items that lead directly to their conversation. Stale targets cannot mutate; settle/restore is a reversible client view operation. Avoid its daemon, agent inbox authority, PTY session persistence, Go renderer and process management. Ratatui replaces its cell/ANSI implementation. |

Developer and AgentBox should share selection, conversation, draft, request and
recovery models. They change which information has visual priority. They must not
become separate implementations of T3 operations. Tiling and focus are client
presentation, never new execution sessions.

## Transport and Rust engineering

| Source | Inspected implementation and license | Decision |
| --- | --- | --- |
| [Pingora](https://github.com/cloudflare/pingora/tree/1adcb3815b70d6594379db044b5aa67f9bc1af76) | `pingora-core/src/connectors/http/mod.rs`, `pingora-proxy/src/lib.rs`, license; Apache-2.0 | Reject as a dependency. Its HTTP connection pools, proxy sessions and server runtime do not solve a missing requirement in t3oxide's existing T3 adapter transport. Adding a proxy or gateway would add another process and failure boundary. |
| [Google Comprehensive Rust](https://github.com/google/comprehensive-rust/tree/c271ecdcb63c37195fcc9715039a96ed7d758e80) | `src/concurrency/async-pitfalls/cancellation.md`, `src/concurrency/channels/bounded.md`; prose CC-BY-4.0, code Apache-2.0 | Apply bounded message passing, explicit ownership and cancellation-safe transport reads. In particular, do not race a partially consuming `read_line` future against a timer and lose bytes. Persist exact mutation identity before sending; cancellation is not evidence that a mutation failed remotely. Guidance only; no copied course material. |
| [Rust Course](https://github.com/sunface/rust-course/tree/a4a7eead178464dfa2430a9c45e6478523ae549b) | `src/advance/concurrency-with-threads/message-passing.md` and README license section | Apply ownership/message-passing reasoning, with application errors handled explicitly. The project states No License for its original course content, despite separately attributed MIT examples. No code or prose is copied or redistributed. |
| [Awesome Rust](https://github.com/rust-unofficial/awesome-rust/tree/434b62e0e10744034cc3141e3263235e4532ab53) | Command-line, async, serialization and markup sections; CC0 list | Discovery index for Ratatui, Crossterm, Tokio, Serde and pulldown-cmark. Dependencies must be justified by direct upstream API/source review, not by being listed. No additional agents, schedulers or orchestration frameworks. |

Exa was used to discover the maintained Ratatui textarea fork; its manifest,
license and input implementation were then checked directly. Tavily identified
Ratatui-compatible Markdown components; the chosen renderer's upstream manifest
and source were verified. No second search provider was used merely to repeat an
already resolved implementation decision.

## Reuse accounting

Direct dependencies retain their upstream licenses in `LICENSES/rust-third-party.txt`;
`docs/dependencies.json` records the complete locked source inventory and checksums.
The unmodified MPL-2.0 matcher source is available at
https://crates.io/api/v1/crates/nucleo-matcher/0.3.1/download. The release archive
records upstream commit `355938f0eeeeec040c02b93b8105aa508e6922b5`.
Library linking does not transplant its MPL-covered files into application source. The Herdr and TUIOS entries above are interaction references,
not claims that their application code was copied. Source transplantation is not
needed to reuse their strongest compatible ideas. No restricted FrankenTUI or
Rust Course material is present in the application.

The existing t3oxide adapter and current T3 contracts remain the integration
authority. Any retained adapter must be justified by the verified transport and
recovery behavior it preserves, rather than by the previous UI language.
