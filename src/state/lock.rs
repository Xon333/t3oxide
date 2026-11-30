//! OS-backed ownership shared by independent client processes.
use super::{atomic_write, read_json_record};
use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::ErrorKind;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

const MAX_OWNER_BYTES: usize = 4 * 1024;

#[derive(Debug)]
pub(crate) struct StateLease {
    file: File,
    owner: Option<PathBuf>,
}

impl StateLease {
    pub(super) fn exclusive(path: &Path, busy: &str) -> Result<Self> {
        let file = open_lock(path)?;
        match file.try_lock() {
            Ok(()) => Ok(Self { file, owner: None }),
            Err(TryLockError::WouldBlock) => bail!("{busy}"),
            Err(TryLockError::Error(err)) => Err(err).context("Locking client state"),
        }
    }

    pub(super) fn shared(path: &Path, busy: &str) -> Result<Self> {
        let file = open_lock(path)?;
        match file.try_lock_shared() {
            Ok(()) => Ok(Self { file, owner: None }),
            Err(TryLockError::WouldBlock) => bail!("{busy}"),
            Err(TryLockError::Error(err)) => Err(err).context("Locking client state"),
        }
    }

    pub(super) fn transaction(path: &Path) -> Result<Self> {
        let file = open_lock(path)?;
        file.lock().context("Locking state transaction")?;
        Ok(Self { file, owner: None })
    }

    pub(super) fn source(path: &Path, kind: &str, identity: &str, busy: &str) -> Result<Self> {
        prepare_lease_directory(path)?;
        Self::exclusive(&source_path(path, kind, identity), busy)
    }

    pub(super) fn draft(path: &Path, identity: &str) -> Result<Self> {
        let _admission = Self::draft_admission(path, identity)?;
        Self::exclusive(
            &source_path(path, "draft", identity),
            "This conversation already has a writable pane",
        )?
        .advertise(path, identity)
    }

    fn draft_admission(path: &Path, identity: &str) -> Result<Self> {
        prepare_lease_directory(path)?;
        // A lookup can briefly lock a vacant draft. Serialize that probe
        // with editor admission so it cannot look like another writer.
        Self::transaction(&source_path(path, "draft-admission", identity))
    }

    fn advertise(mut self, path: &Path, identity: &str) -> Result<Self> {
        let owner = source_path(path, "draft", identity).with_extension("owner");
        match fs::remove_file(&owner) {
            Ok(()) => {}
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(e).context("Clearing the previous pane address"),
        }
        self.owner = Some(owner);
        Ok(self)
    }

    /// Publish launcher metadata under the exact held draft lease.
    pub(crate) fn publish_owner(&self, owner: &Value) -> Result<()> {
        let path = self.owner.as_ref().context("A draft lease is required")?;
        let data = serde_json::to_vec(owner)?;
        ensure!(
            data.len() <= MAX_OWNER_BYTES,
            "Pane address exceeds its limit"
        );
        atomic_write(path, &data).context("Publishing the active pane address")
    }

    pub(super) fn lookup_draft_owner(path: &Path, identity: &str) -> Result<Option<Value>> {
        let _admission = Self::draft_admission(path, identity)?;
        let path = source_path(path, "draft", identity);
        if !path.try_exists()? {
            return Ok(None);
        }
        let file = open_lock(&path)?;
        match file.try_lock() {
            Ok(()) => {
                file.unlock()
                    .context("Releasing the pane ownership probe")?;
                Ok(None)
            }
            Err(TryLockError::WouldBlock) => Ok(Some(read_owner(&path).unwrap_or(Value::Null))),
            Err(TryLockError::Error(err)) => Err(err).context("Checking the active pane lease"),
        }
    }

    pub(super) fn published_draft_owner(path: &Path, identity: &str) -> Option<Value> {
        read_owner(&source_path(path, "draft", identity))
    }
}

impl Drop for StateLease {
    fn drop(&mut self) {
        // A fork can retain this open-file description until exec.
        if let Some(path) = &self.owner {
            let _ = fs::remove_file(path);
        }
        let _ = self.file.unlock();
    }
}

fn prepare_lease_directory(path: &Path) -> Result<()> {
    let directory = sibling(path, ".leases");
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&directory)?;
    ensure!(
        fs::symlink_metadata(&directory)?.is_dir(),
        "state lease directory must be a real directory"
    );
    Ok(())
}

fn source_path(path: &Path, kind: &str, identity: &str) -> PathBuf {
    let digest = Sha256::digest(identity.as_bytes());
    sibling(path, ".leases").join(format!("{kind}-{digest:x}.lock"))
}

fn read_owner(lock_path: &Path) -> Option<Value> {
    let (owner, _) = read_json_record(&lock_path.with_extension("owner"), MAX_OWNER_BYTES).ok()?;
    Some(owner)
}

fn open_lock(path: &Path) -> Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .context("Opening client state lock")?;
    ensure!(
        file.metadata()?.is_file(),
        "state lock must be a regular file"
    );
    Ok(file)
}

pub(super) fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut name = OsString::from(path.as_os_str());
    name.push(suffix);
    name.into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::thread;
    use std::time::Duration;

    #[test]
    fn starting_editor_waits_for_an_owner_probe() {
        let directory = tempfile::TempDir::new().unwrap();
        let path = directory.path().join("state.json");
        let identity = "same source";
        let admission = StateLease::draft_admission(&path, identity).unwrap();
        let probe = StateLease::exclusive(&source_path(&path, "draft", identity), "busy").unwrap();

        thread::scope(|scope| {
            let (ready, started) = mpsc::channel();
            let (result, claimed) = mpsc::channel();
            scope.spawn(move || {
                ready.send(()).unwrap();
                result.send(StateLease::draft(&path, identity)).unwrap();
            });
            started.recv().unwrap();
            let attempt = claimed.recv_timeout(Duration::from_millis(50));
            drop(probe);
            drop(admission);
            assert!(matches!(attempt, Err(mpsc::RecvTimeoutError::Timeout)));
            assert!(
                claimed
                    .recv_timeout(Duration::from_secs(1))
                    .unwrap()
                    .is_ok()
            );
        });
    }

    #[test]
    fn an_inherited_descriptor_cannot_extend_a_finished_lease_or_unlock_the_next_owner() {
        let directory = tempfile::TempDir::new().unwrap();
        let path = directory.path().join("lease.lock");
        let first = StateLease::exclusive(&path, "busy").unwrap();
        // Duplicate the open-file description a fork temporarily retains.
        let inherited = first.file.try_clone().unwrap();
        assert!(StateLease::exclusive(&path, "busy").is_err());
        drop(first);
        let next = StateLease::exclusive(&path, "busy").unwrap();
        drop(inherited);
        assert!(StateLease::exclusive(&path, "busy").is_err());
        drop(next);
        assert!(StateLease::exclusive(&path, "busy").is_ok());
    }
}
