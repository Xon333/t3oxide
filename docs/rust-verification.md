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

- Negotiated zlib passed workspace formatting, strict Clippy and locked tests
  on macOS arm64. The Rust suite passed 264 tests with two AppKit tests ignored.
  The adapter passed 300 Node tests and five Python tests.
- Three release runs with the heavy fixture from `a58d945` measured 47,438
  → 7,444 bytes for the first snapshot and 58,640 → 11,338 bytes through live
  sync. Counts include NDJSON newlines on the companion-to-client pipe.
  Plain and compressed runs rendered both pending offers. The loopback check
  matched all 385 history rows in both modes.
- The release passed 36 SLT PTY scenarios covering navigation, composer
  input, native requests, Stop and recovery (A1–A5, B1–B3, S1–S6).
- After rebasing onto the test audit, `NO_COLOR=1 scripts/verify-e2e.sh` passed
  on macOS arm64. The run covered release startup, headless reads, identity
  rejection, loopback recovery, and all 36 SLT PTY checks. Both check scripts
  also passed.
- Linux x86_64 passed the Rust and adapter checks under `t3-check`. Both Linux
  and macOS arm64 passed loopback verification, all 36 SLT PTY scenarios, and
  the release benchmark. See [the recorded measurements](BENCHMARKS.md).
- After rebasing onto the negotiated zlib change, `scripts/verify-e2e.sh`
  passed under `t3-check` on Linux x86_64, including all 36 SLT PTY checks.
- The history audit removed or consolidated seven Rust tests and added three.
  On Apple silicon, `cargo test --workspace --locked` went from 268 to 264
  registered tests. Median time across three warm runs went from 6.30 s to
  5.66 s. Both ignored AppKit tests passed when run separately.
- The audit exercised sidebar grouping and exact pin sources (A1–A3, S1–S3),
  native question and composer input (A4–A5, B1–B3, S4–S6), Activity and thread
  links, image recovery, and WEEK and Snoozed navigation. The release passed
  36 SLT PTY checks and the Slice 2 PTY suite with `NO_COLOR=1` in the parent
  environment. Formatting, strict Clippy, rustdoc, 299 Node tests and five
  Python tests also passed.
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
