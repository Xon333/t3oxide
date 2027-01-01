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
| End to end | `scripts/verify-e2e.sh` | Release startup, native identity checks, loopback HTTP/WebSocket, idle waits, SLT input, updates and recovery. |
| Performance | `scripts/bench-baseline.sh` | Release and adapter bytes, cold and warm startup, and native update latency. See [benchmarks](BENCHMARKS.md). |

Run the end-to-end gate and benchmark on Linux or macOS with Rust, Node and
`uv`. Both scripts build the locked release and use temporary fixture state.
Pass `--binary dist/t3oxide` to reuse a release built from the same revision.
T3 exposes both scripts as manual actions in [t3.json](../t3.json).

Use `scripts/verify-e2e.sh --idle --binary FILE` to sample a release in a
settled conversation. The fixture runs the real Node companion over loopback.
It takes a five-second sample after startup and reports Linux context switches
for all client threads and each companion process combined. The full gate
requires fewer than 25 client switches per second on Linux and zero idle
terminal bytes. It also checks that a native update, keyboard input and a
draft save still wake the terminal after it parks.

[GitHub Actions](../.github/workflows/rust.yml) runs the Rust, release and SLT
gates on Linux and macOS. Run [doctor and the installed-host checks](../NATIVE.md#updates-and-verification-on-your-hosts)
to verify actual credentials, SSH routes and native writes. Verify physical
Rex shortcuts in the installed terminal. The fixtures use temporary profiles
and synthetic input. [Contract fixtures](rust-contracts.md#verification-fixtures)
