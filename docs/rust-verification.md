# Rust verification

## Current baseline

t3oxide uses Rust 1.99.1 from [rust-toolchain.toml](../rust-toolchain.toml) and
SLT 0.26.0 from [the vendored package](../vendor/superlighttui/UPSTREAM.md).
The Node companion requires Node 22.4 or newer. [Architecture](architecture.md)
and [state and recovery](state-recovery.md) describe the behavior these checks
cover.

| Gate | Command | Coverage |
| --- | --- | --- |
| Rust | `scripts/check-rust.sh` | Formatting, strict Clippy, Rust tests and rustdoc. |
| Adapter and docs | `scripts/check.sh` | Script syntax, Markdown links and publication checks, Node adapter tests and Python measurement tests. |
| Release | `scripts/build-rust.sh` | Builds the locked release in `dist/`. |
| SLT terminal | `uv run --no-project --with-requirements tests/requirements-pty.txt python tests/slt_terminal.py --binary dist/t3oxide` | Real PTY with the Node companion and synthetic T3 endpoints. Covers input routing, exact drafts, requests, Stop and recovery. |
| End to end | `scripts/verify-e2e.sh` | Release startup, read-only CLI, native identity checks, loopback HTTP/WebSocket, SLT snapshots and updates, and existing recovery suites. |
| Performance | `scripts/bench-baseline.sh` | Release and adapter bytes, cold and warm startup, and native update latency. See [benchmarks](BENCHMARKS.md). |

Run the end-to-end gate and benchmark on Linux or macOS with Rust, Node and
`uv`. Both scripts build the locked release and use temporary fixture state.
Pass `--binary dist/t3oxide` to reuse a release built from the same revision.
T3 exposes both scripts as manual actions in [t3.json](../t3.json).

[GitHub Actions](../.github/workflows/rust.yml) runs the Rust, release and SLT
gates on Linux and macOS. Run [doctor and the installed-host checks](../NATIVE.md#updates-and-verification-on-your-hosts)
to verify actual credentials, SSH routes and native writes. Verify physical
Rex shortcuts in the installed terminal. The fixtures use temporary profiles
and synthetic input. [Contract fixtures](rust-contracts.md#verification-fixtures)

## Verification log

- The heavy thread experiment passed `scripts/check-rust.sh`, `scripts/check.sh`
  and `scripts/verify-e2e.sh` on macOS arm64. The gates passed 267 Rust tests,
  299 Node tests, five Python tests and 36 SLT PTY scenarios.
- The heavy loopback check paged through all 385 rows in both wire formats.
  It compared activity generations and pending offers, then returned to Latest.
  The PTY showed both offers. See [measurements](BENCHMARKS.md#heavy-thread-experiment).
- The release PTY gate covers navigation, conversation and composer flows
  (A1–A5, S1–S4). The request and lost-acknowledgement checks cover B1–B3 and
  S5–S6, including exact recovery for Stop, approval and question responses.
- Linux x86_64 passed the Rust and adapter checks under `t3-check`. Both Linux
  and macOS arm64 passed loopback verification, all 36 SLT PTY scenarios, and
  the release benchmark. See [the recorded measurements](BENCHMARKS.md).
- The public Markdown check verified 82 relative destinations across 28
  tracked Markdown files. `AGENTS.md` used 1,215 of its 1,536 bytes. The
  adapter check passed 299 Node tests and five Python tests.
- [Local macOS clipboard support](https://github.com/Xon333/t3oxide/pull/44)
  passed formatting, strict Clippy, 262 Rust tests, rustdoc, 299 Node tests,
  five Python tests and 36 SLT PTY checks. Two named AppKit pasteboard tests
  passed separately. The PTY suite exercised the remote Attach image fallback
  and image recovery.
- [File-backed image attachments](https://github.com/Xon333/t3oxide/pull/41)
  passed SLT and Slice 2 PTY suites against synthetic native endpoints on
  Linux. The recovery fixtures verified one native dispatch after a lost
  acknowledgement and preserved the next draft.
