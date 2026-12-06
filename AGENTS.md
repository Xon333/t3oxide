# t3oxide

Follow [PROJECT-STANDARD](https://github.com/Xon333/fleet-foundation/blob/main/docs/policy/PROJECT-STANDARD.md). Isolate work; merge, install, or deploy only with authorization.

Read `README.md`, `docs/architecture.md`, and `docs/state-recovery.md`. T3 owns execution/state; the Node adapter owns the versioned boundary and host journal. Add no runtime, server, scheduler, or state authority. Preserve existing client state, unknown fields, original migrations, and recovery records.

Verify source/revision before mutations. Persist exact identities, drafts, and uncertain writes before dispatch; never auto-retry mutations or erase recovery records. Stop is independent. Keep credentials, internal host names/paths, and transcripts outside Git.

Use SLT v0.26.0 for terminal/focus/widgets/output; workers never read stdin or own output. Bound rendering and wake on demand. Trace A1–A5, B1–B3, S1–S6. Evaluate permissive Rust reuse before writing glue (Decision 10a; no uncleared sources).

Checks: `scripts/check-rust.sh`, `scripts/check.sh`, `tests/slt_terminal.py`; build: `scripts/build-rust.sh` (`tests/rust_terminal.py` cannot certify SLT). Log verification in `docs/rust-verification.md`.
