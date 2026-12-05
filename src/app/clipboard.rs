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

#[cfg(target_os = "macos")]
pub(super) fn read() -> Result<Option<Vec<u8>>> {
    read_pasteboard(None)
}

#[cfg(not(target_os = "macos"))]
pub(super) fn read() -> Result<Option<Vec<u8>>> {
    anyhow::bail!("Clipboard image paste needs local macOS")
}

#[cfg(target_os = "macos")]
fn read_pasteboard(name: Option<&str>) -> Result<Option<Vec<u8>>> {
    use anyhow::{Context, ensure};

    let output = std::process::Command::new("/usr/bin/osascript")
        .args(["-l", "JavaScript", "-e", include_str!("clipboard.js"), "--"])
        .arg(crate::state::MAX_IMAGE.to_string())
        .args(name)
        .output()
        .context("Read the macOS pasteboard")?;
    ensure!(
        output.status.success(),
        "Could not read a clipboard image · {}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok((!output.stdout.is_empty()).then_some(output.stdout))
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

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "requires a macOS pasteboard service"]
    fn macos_named_pasteboard_qualification() {
        const FIXTURE: &str = r#"
ObjC.import('AppKit');
function run(argv) {
    const board = $.NSPasteboard.pasteboardWithName(argv[0]);
    if (argv[1] === 'release') {
        board.releaseGlobally;
        return;
    }
    board.clearContents;
    const pixel = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR42mNgYGAAAAAEAAHI6uv5AAAAAElFTkSuQmCC';
    const png = $.NSData.alloc.initWithBase64EncodedStringOptions(pixel, 0);
    if (argv[1] === 'tiff') {
        const tiff = $.NSBitmapImageRep.imageRepWithData(png).TIFFRepresentation;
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
}
"#;
        struct Pasteboard(String);
        impl Pasteboard {
            fn fixture(&self, mode: &str) -> std::process::Output {
                std::process::Command::new("/usr/bin/osascript")
                    .args(["-l", "JavaScript", "-e", FIXTURE, "--", &self.0, mode])
                    .arg(MAX_IMAGE.to_string())
                    .output()
                    .unwrap()
            }
        }
        impl Drop for Pasteboard {
            fn drop(&mut self) {
                let _ = self.fixture("release");
            }
        }

        let board = Pasteboard(format!("t3oxide-qualification-{}", uuid::Uuid::new_v4()));
        let directory = tempfile::tempdir().unwrap();
        let state = State::open(&directory.path().join("client.json")).unwrap();
        let source = ThreadIdentity::new("environment", "thread");
        assert!(read_pasteboard(Some(&board.0)).unwrap().is_none());
        for mode in ["png", "tiff", "text", "oversized"] {
            let output = board.fixture(mode);
            assert!(
                output.status.success(),
                "{mode}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            let result = stage(&state, &source, 1, || read_pasteboard(Some(&board.0)));
            match mode {
                "text" => assert!(result.unwrap().is_none()),
                "oversized" => assert!(result.unwrap_err().to_string().contains("exceeds 10 MiB")),
                _ => assert_eq!(result.unwrap().unwrap().mime_type, "image/png"),
            }
        }
        assert_eq!(state.images(&source).len(), 2);
    }
}
