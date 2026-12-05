use std::ffi::OsStr;

use anyhow::Result;

use crate::state::{DraftImage, State, ThreadIdentity};

pub(super) const REMOTE_NOTICE: &str =
    "Remote clipboard paste unavailable. Use Attach image (Ctrl+G).";

pub(super) enum Access {
    Local,
    Remote,
    Unsupported,
}

impl Access {
    pub(super) fn current() -> Self {
        Self::for_session(
            cfg!(target_os = "macos"),
            std::env::var_os("SSH_CONNECTION").is_some(),
            std::env::var_os("SSH_TTY").is_some(),
            std::env::var_os("REX_SERVER").as_deref(),
        )
    }

    fn for_session(
        macos: bool,
        ssh_connection: bool,
        ssh_tty: bool,
        rex_server: Option<&OsStr>,
    ) -> Self {
        if ssh_connection
            || ssh_tty
            || rex_server
                .is_some_and(|endpoint| !endpoint.as_encoded_bytes().starts_with(b"unix://"))
        {
            Self::Remote
        } else if macos {
            Self::Local
        } else {
            Self::Unsupported
        }
    }

    pub(super) fn notice(&self) -> Option<&'static str> {
        match self {
            Self::Local => None,
            Self::Remote => Some(REMOTE_NOTICE),
            Self::Unsupported => {
                Some("Clipboard image paste needs local macOS. Use Attach image (Ctrl+G).")
            }
        }
    }
}

pub(super) fn stage(
    state: &State,
    source: &ThreadIdentity,
    version: u64,
    read: impl FnOnce() -> Result<Option<Vec<u8>>>,
) -> Result<Option<DraftImage>> {
    read()?
        .map(|bytes| state.stage_clipboard_image(source, version, &bytes))
        .transpose()
}

pub(crate) fn pasteboard_change_count() -> Option<isize> {
    #[cfg(target_os = "macos")]
    if matches!(Access::current(), Access::Local) {
        return Some(objc2::rc::autoreleasepool(|_| {
            objc2_app_kit::NSPasteboard::generalPasteboard().changeCount()
        }));
    }
    None
}

pub(super) fn read(change_count: isize) -> Result<Option<Vec<u8>>> {
    #[cfg(target_os = "macos")]
    return read_pasteboard(change_count, None);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = change_count;
        anyhow::bail!("Clipboard image paste needs local macOS")
    }
}

#[cfg(target_os = "macos")]
fn read_pasteboard(change_count: isize, name: Option<&str>) -> Result<Option<Vec<u8>>> {
    let output = bounded_output(
        std::process::Command::new("/usr/bin/osascript")
            .args(["-l", "JavaScript", "-e", include_str!("clipboard.js"), "--"])
            .arg(crate::state::MAX_IMAGE.to_string())
            .arg(change_count.to_string())
            .args(name),
    )?;
    anyhow::ensure!(
        output.status.success(),
        "Could not read a clipboard image · {}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok((!output.stdout.is_empty()).then_some(output.stdout))
}

#[cfg(any(target_os = "macos", test))]
fn bounded_output(command: &mut std::process::Command) -> Result<std::process::Output> {
    use anyhow::Context;
    use std::{process::Stdio, thread};

    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("Start the macOS pasteboard reader")?;
    let stdout = child.stdout.take().expect("piped pasteboard stdout");
    let stderr = child.stderr.take().expect("piped pasteboard stderr");
    let streams = thread::scope(|scope| {
        let (tx, rx) = crossbeam_channel::bounded(2);
        let stdout_tx = tx.clone();
        scope.spawn(move || {
            let _ = stdout_tx.send((0, read_limited(stdout, crate::state::MAX_IMAGE)));
        });
        scope.spawn(move || {
            let _ = tx.send((1, read_limited(stderr, 8 * 1024)));
        });
        let mut streams = [Vec::new(), Vec::new()];
        for _ in 0..streams.len() {
            let (index, result) = rx.recv().expect("pasteboard pipe reader exited");
            match result {
                Ok(bytes) => streams[index] = bytes,
                Err(error) => {
                    let _ = child.kill();
                    return Err(error);
                }
            }
        }
        Ok(streams)
    });
    let status = child.wait();
    let [stdout, stderr] = streams?;
    Ok(std::process::Output {
        status: status.context("Wait for the macOS pasteboard reader")?,
        stdout,
        stderr,
    })
}

#[cfg(any(target_os = "macos", test))]
fn read_limited(pipe: impl std::io::Read, limit: usize) -> Result<Vec<u8>> {
    use anyhow::Context;
    use std::io::Read;

    let mut bytes = Vec::new();
    pipe.take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .context("Read pasteboard reader output")?;
    anyhow::ensure!(
        bytes.len() <= limit,
        "Clipboard reader output exceeded its limit. Use Attach image (Ctrl+G)."
    );
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::MAX_IMAGE;

    #[test]
    fn only_a_local_macos_session_can_read_the_clipboard() {
        assert!(
            Access::for_session(true, false, false, None)
                .notice()
                .is_none()
        );
        assert!(
            Access::for_session(true, false, false, Some(OsStr::new("unix:///rex.sock")))
                .notice()
                .is_none()
        );
        for (connection, tty, server) in [
            (true, false, None),
            (false, true, None),
            (false, false, Some(OsStr::new("tcp://rex-host:1618"))),
        ] {
            assert_eq!(
                Access::for_session(true, connection, tty, server).notice(),
                Some(REMOTE_NOTICE)
            );
        }
        assert!(matches!(
            Access::for_session(false, false, false, None),
            Access::Unsupported
        ));
    }

    #[test]
    fn mocked_clipboard_uses_private_validated_staging() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("client.json");
        let state = State::open(&path).unwrap();
        let source = ThreadIdentity::new("environment", "thread");
        assert!(stage(&state, &source, 7, || Ok(None)).unwrap().is_none());
        let gif = b"GIF89a\x01\0\x01\0\x80\0\0\0\0\0\xff\xff\xff,\0\0\0\0\x01\0\x01\0\0\x02\x02\x44\x01\0;";
        for (bytes, expected) in [
            (b"plain text".to_vec(), "Choose a PNG"),
            (gif[..gif.len() - 1].to_vec(), "truncated or malformed"),
            (vec![0; MAX_IMAGE + 1], "exceeds 10 MiB"),
        ] {
            let error = stage(&state, &source, 7, || Ok(Some(bytes))).unwrap_err();
            assert!(error.to_string().contains(expected), "{error:#}");
        }
        assert!(state.images(&source).is_empty());

        let staged = stage(&state, &source, 7, || Ok(Some(gif.to_vec())))
            .unwrap()
            .unwrap();
        drop(state);
        let reopened = State::open(&path).unwrap();
        let mut images = reopened.images(&source);
        assert_eq!(images.len(), 1);
        let restored = images.pop().unwrap();
        assert_eq!(restored.generation, staged.generation);
        assert_eq!(restored.draft_generation, 7);
        assert_eq!(restored.name, "clipboard.gif");
        assert_eq!(
            reopened.staged_bytes(&restored.fields("thread")).unwrap(),
            gif
        );
    }

    #[test]
    fn oversized_reader_output_terminates_the_child_on_either_pipe() {
        for script in ["exec /usr/bin/yes", "exec /usr/bin/yes >&2"] {
            let error = bounded_output(std::process::Command::new("/bin/sh").args(["-c", script]))
                .unwrap_err();
            assert!(error.to_string().contains("Use Attach image"), "{error:#}");
        }
    }

    #[cfg(target_os = "macos")]
    const FIXTURE: &str = r#"
ObjC.import('AppKit');
function run(argv) {
    const board = $.NSPasteboard.pasteboardWithName(argv[0]);
    if (argv[1] === 'release') {
        board.releaseGlobally;
        return;
    }
    board.clearContents;
    if (argv[1] === 'empty') return String(board.changeCount);
    const pixel = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR42mNgYGAAAAAEAAHI6uv5AAAAAElFTkSuQmCC';
    const png = $.NSData.alloc.initWithBase64EncodedStringOptions(pixel, 0);
    if (['tiff', 'limit-tiff', 'oversized-tiff'].includes(argv[1])) {
        const tiff = $.NSBitmapImageRep.imageRepWithData(png).TIFFRepresentation.mutableCopy;
        if (argv[1] !== 'tiff') tiff.setLength(Number(argv[2]) + Number(argv[1] === 'oversized-tiff'));
        if (!board.setDataForType(tiff, 'public.tiff')) throw new Error('seed TIFF');
    } else if (argv[1] === 'oversized') {
        const oversized = $.NSMutableData.dataWithLength(Number(argv[2]) + 1);
        if (!board.setDataForType(oversized, 'public.png')) throw new Error('seed oversized PNG');
    } else {
        if (!board.setDataForType(png, 'public.png')) throw new Error('seed PNG');
        if (argv[1] === 'text' && !board.setStringForType('caption', $.NSPasteboardTypeString)) {
            throw new Error('seed text');
        }
    }
    return String(board.changeCount);
}
"#;
    #[cfg(target_os = "macos")]
    struct Pasteboard(String);

    #[cfg(target_os = "macos")]
    impl Pasteboard {
        fn new() -> Self {
            Self(format!("t3oxide-qualification-{}", uuid::Uuid::new_v4()))
        }
        fn fixture(&self, mode: &str) -> std::io::Result<std::process::Output> {
            std::process::Command::new("/usr/bin/osascript")
                .args(["-l", "JavaScript", "-e", FIXTURE, "--", &self.0, mode])
                .arg(MAX_IMAGE.to_string())
                .output()
        }
        fn seed(&self, mode: &str) -> isize {
            let output = self.fixture(mode).unwrap();
            assert!(
                output.status.success(),
                "{mode}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            std::str::from_utf8(&output.stdout)
                .unwrap()
                .trim()
                .parse()
                .unwrap()
        }
        fn read(&self, change_count: isize) -> Result<Option<Vec<u8>>> {
            read_pasteboard(change_count, Some(&self.0))
        }
    }

    #[cfg(target_os = "macos")]
    impl Drop for Pasteboard {
        fn drop(&mut self) {
            let _ = self.fixture("release");
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "requires a macOS pasteboard service"]
    fn macos_named_pasteboard_qualification() {
        let board = Pasteboard::new();
        let directory = tempfile::tempdir().unwrap();
        let state = State::open(&directory.path().join("client.json")).unwrap();
        let source = ThreadIdentity::new("environment", "thread");
        assert!(board.read(board.seed("empty")).unwrap().is_none());
        for mode in [
            "png",
            "tiff",
            "text",
            "limit-tiff",
            "oversized",
            "oversized-tiff",
        ] {
            let change_count = board.seed(mode);
            let result = stage(&state, &source, 1, || board.read(change_count));
            match mode {
                "text" => assert!(result.unwrap().is_none()),
                "oversized" | "oversized-tiff" => {
                    let error = result.unwrap_err().to_string();
                    assert!(
                        error.contains("exceeds 10 MiB") && error.contains("Use Attach image"),
                        "{mode}: {error}"
                    );
                }
                _ => assert_eq!(result.unwrap().unwrap().mime_type, "image/png"),
            }
        }
        assert_eq!(state.images(&source).len(), 3);
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "requires a macOS pasteboard service"]
    fn macos_named_pasteboard_rejects_stale_change_count() {
        let board = Pasteboard::new();
        let original = board.seed("tiff");
        let replacement = board.seed("png");
        assert_ne!(original, replacement);
        let directory = tempfile::tempdir().unwrap();
        let state = State::open(&directory.path().join("client.json")).unwrap();
        let source = ThreadIdentity::new("environment", "thread");
        let error = stage(&state, &source, 1, || board.read(original)).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("Clipboard changed. Paste the image again."),
            "{error:#}"
        );
        assert!(state.images(&source).is_empty());
        assert!(board.read(replacement).unwrap().is_some());
    }
}
