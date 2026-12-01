# Architecture refactor progress

Base: `32f7f5be1285f89bc284b99c422f822c64d1d8c5` on verified `origin/main`.

The product provides direct access to T3 conversations and human questions.
The terminal needs an exact source, bounded reads, durable human text, and
explicit native writes. Native T3 owns execution and native dispositions. The
Node adapter owns companion-v1 translation and its host receipt journal.

The compatibility review covers the CLI, terminal controls, companion-v1
messages, state formats, and historical recovery. The Cargo package is an
unpublished application crate. Its internal types move with their callers.
The Node adapter uses JavaScript modules. Its checks combine Node syntax
validation and runtime contract fixtures.

## Ownership audit

| Surface | Essential complexity | Accidental complexity found |
| --- | --- | --- |
| SLT interaction | Ordered input, focus, Unicode edits, and current geometry | Second renderer, test input loop, and editor bridge |
| Native navigation | Source identity, server paging, meaningful activity, lineage | Repeated activity calculation and status lists |
| Mutation and recovery | Exact preflight, durable admission, independent Stop, and uncertain outcomes | String classification, boolean lanes, and repeated receipt identity construction |
| Saved client data | Atomic writes, unknown fields, historical input, and migration | Retired creators and an editor that dropped unknown form fields |
| Verification | Source checks plus live SLT fixture behavior | CI missed the PTY suite and lacked a staged source hook |

## Batches

| Commit | Verified change |
| --- | --- |
| `c9c47f6` | Deleted retired planning, ranking, favorites, and batch creation. Saved inputs and recovery stayed reachable. |
| `dcf99c2` | Removed the parallel renderer and test input loop. SLT supplies the transcript geometry. |
| `8dd83a7` | Removed the second editor type and regenerated dependency notices. |
| `e133884` | Bound persisted diff scroll to the live SLT viewport and native hashes. |
| `3679cf2` | Centralized mutation identity, journal lanes, and the exact admission and receipt path. |
| `2361ac1` | Reused each native activity result for its page order and displayed marker. |
| `c758775` | Preserved unknown launch form fields when advancing the saved revision. |
| `7689be7` | Enforced byte and line limits before a paste could replace selected text. |
| `2f562a0` | Moved the source into each displayed navigator row and deleted the extra lookup table. |
| `6434128` | Added staged checks, PR CI, and release PTY checks using shared source scripts. |
| `d5f8a6f` | The PTY driver waits for the restored composer caret before the Ctrl+Enter check. |
| `1eb1e10` | Preserved live diff offsets on command shortcuts and exact saved launch messages at the legacy line limit. |

The first review candidate removed a net 2,947 app and adapter source lines.
Its pinned release passed Rust and PTY checks on M1 Pro and OMV.

## Issue #18 follow-ups

| Decision | Result |
| --- | --- |
| Durable keys | Store versioned environment and thread pairs. Keep ambiguous input in Recovery with its original key. [PR #19](https://github.com/Xon333/t3oxide/pull/19) |
| Companion support | Require the live features verified on the oldest supported build. Preserve local recovery independently. [PR #20](https://github.com/Xon333/t3oxide/pull/20) · [Compatibility](../NATIVE.md#reuse-existing-environment-profiles) |
| Layout | SLT adjusts panes to terminal size. Rex owns placement. The terminal suite checks that `/layout` is retired. [PR #19](https://github.com/Xon333/t3oxide/pull/19) |
| Historical source | Keep retired Rust, Go and Swift code in Git history. Keep recovery fixtures and attribution in the current tree. [PR #19](https://github.com/Xon333/t3oxide/pull/19) · [PR #26](https://github.com/Xon333/t3oxide/pull/26) · [Legacy source](../NATIVE-GO.md) |
| Required checks | Select Linux Rust, macOS Rust and adapter checks from GitHub Actions. Activation is a repository settings change. [Ruleset](../.github/rulesets/default-branch.json) |

## Engineering properties

| Property | Where the audit changed the design | Regression floor |
| --- | --- | --- |
| Single source of truth | T3 supplies native facts. SLT owns terminal behavior. The store owns durable client data. | Companion, SLT, and state fixtures exercise their normal boundaries. |
| Canonical implementation | One editor loop, one Rust mutation vocabulary, and one activity calculation per eligible thread. | Active SLT tests and typed routing cover both sides of the old paths. |
| Deep modules | Mutation admission and receipts, SLT drawing, and state transactions each hide their policy. | Only the controller can dispatch. The renderer returns intents. |
| High cohesion, low coupling | Navigator rows carry sources. State and the wire share a small operation type. | Reordered rows, equal native IDs, and legacy Stop records remain source-bound. |
| Locality of change | Editing limits, scroll feedback, and launch form merge rules live with their owners. | Each reported defect has a targeted regression. |
| Deletion over accumulation | Replaced test drivers and retired feature creation paths were removed after caller migration. | Live SLT coverage replaces old toolkit fixtures. Historical recovery fixtures still pass. |
| Enforceable architecture | Format, lint, docs, fixtures, staged checks, and release PTY checks share the maintained commands. | Hook rejection was tested with bad staged bytes and clean unstaged copies. |


[Terminal ownership](adr/0001-slt-owns-terminal-state.md) ·
[Mutation identity](adr/0002-type-mutation-identity.md) ·
[Navigation sources](adr/0003-carry-native-source-in-navigation.md) ·
[Optimization pool](refactor-backlog.md) · [Verification](rust-verification.md)
