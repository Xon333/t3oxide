//! Numeric timings for the isolated release PTY benchmark.
use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::sync::OnceLock;

pub(crate) fn enabled() -> bool {
    path().is_some()
}

fn path() -> &'static Option<PathBuf> {
    static PATH: OnceLock<Option<PathBuf>> = OnceLock::new();
    PATH.get_or_init(|| std::env::var_os("T3OXIDE_BENCH_TRACE").map(PathBuf::from))
}

pub(crate) fn record(record: &[u8]) {
    if let Some(path) = path()
        && let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path)
    {
        let _ = file.write_all(record);
    }
}
