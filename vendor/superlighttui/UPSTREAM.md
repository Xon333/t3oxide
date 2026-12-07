# SuperLightTUI 0.26.0

MIT; full upstream notices are in LICENSE and LICENSE.crossterm.
Base: https://github.com/subinium/SuperLightTUI/tree/d4537d74f4b42188e06cb224fbfe7684397897fb

Patch `ordered-activation-v2` adds the opt-in RunConfig activation_boundaries
policy in src/runtime/config.rs, src/runtime/kernel.rs and src/runtime/frame_state.rs. It renders preceding
edits before Enter, Escape, function/Control/Super key presses or pointer activations,
then renders the activation alone. One input-free frame settles modal/focus
changes before the queued tail. The existing pending_input queue and request_frame
idle wake carry remaining input; no reader, queue or scheduler is added. Default batching, releases, paste, Tab/BackTab and
click_on_release behavior remain upstream behavior.

Patch `textarea-word-wrap-v1` changes src/context/helpers.rs to prefer fitting
whitespace boundaries while preserving all original graphemes and whitespace.
Long tokens still split at whole graphemes. Cursor, mouse, selection and visual
arrow navigation share the existing contiguous segment map. In
src/widgets/text_input.rs, TextareaState::visual_line_count exposes that cached
layout for pane-local editor sizing. Application tests/slt_textarea.rs covers
word breaks, Unicode, source coordinates, selection and resize.

Patch `textarea-viewport-v1` changes src/context/widgets/text_input/textarea.rs
to clamp the existing scroll offset to the last full page after caret-follow.
It reuses the existing code editor's total-row/visible-row bound when a paste
grows the editor or a resize reflows it; caret, selection and source bytes stay
unchanged. Application tests/slt_textarea.rs exercises growth and resize
reflow against the last-full-page bound. At the unchanged upstream commit above,
this file's SHA-256 is
`851e45d042eebb9624606e0d44fc7e8f694c7bcc3fe4d17012d3a5296ed12a70`.

Patch `textarea-text-limits-v1` adds opt-in UTF-8 byte and logical line
limits in `src/widgets/text_input.rs` and
`src/context/widgets/text_input/textarea.rs`. It checks replacements before
editing the selection or undo history. The same guard covers accessible text
replacement. The application tests oversized Unicode paste through SLT.

Patch `program-status-kind-v1` extends the existing SLT program status
metadata and OSC 7501 writer with validated `app` and a typed blocked `kind`.
SLT retains sequence emission, deduplication and terminal teardown. The app's
SLT PTY tests check the fields from the terminal output.

Patch `markdown-list-indent-v1` gives list markers a fixed gutter and uses
SLT's existing inline wrapping and hyperlinks for the item body.
The application report tests check marker and continuation positions.

Patch `content-background-v1` adds a container background that follows the
widest laid-out child line with optional right paint padding. The renderer
uses the existing wrapped text layout, including lines above or below the
viewport. An inset border style supplies the You card rail.

Patch `app-links-v1` lets a client capture activations for its own URI scheme.
A link can emit a separate OSC 8 URL while its widget opens the native target.
Markdown links accept angle-bracket destinations. The system opener keeps its
scheme checks.

Patch `textarea-repeat-v1` accepts printable key repeats in a focused textarea. Command keys still require a press.

The Unix async loop parks in SLT's existing Mio input poll. Tokio channel
readiness, task completion, cancellation and terminal resume wake that poll.
The frame scheduler supplies an optional timeout. Terminal startup queries
use Rustix readiness with their existing deadline. The patches are in the
runtime, event and terminal query modules and the async task registry.

The transcript reuses SLT’s grapheme-aware word wrapping with per-run link
metadata. The terminal writes OSC 8 links with ST terminators and uses standard
SGR 4 for a straight underline. Inline action buttons share one keyboard,
pointer and accessibility target across the muted shortcut and action label.

This standalone package retains upstream src/, README and both licence files. Cargo.toml
retains the upstream library dependencies/features and lints, removes the wasm
workspace, examples/bench targets and dev-only dependencies, and records the
base and patch above. No upstream examples, workspace crates or dependency
sources are bundled. Application regressions exercise the shared frame kernel
through TestBackend and the real run_async_with terminal entry point.

TextareaState::replace_selection exposes the existing bounded, undoable edit
for inserting a file completion over its grapheme range.
