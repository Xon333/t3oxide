use super::{object, object_mut};
use crate::config::valid_id;
use anyhow::{Result, ensure};
use serde_json::{Value, json};

const VERSION_FIELD: &str = "threadIdentityVersion";
const VERSION: u64 = 1;
pub(super) const UNBOUND: &str = "unboundLegacyThreadState";
pub(super) const COLLECTIONS: [&str; 3] = ["drafts", "modelOverrides", "launchDrafts"];

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(crate) struct ThreadIdentity {
    pub environment: String,
    pub thread: String,
}

impl ThreadIdentity {
    pub fn new(environment: impl Into<String>, thread: impl Into<String>) -> Self {
        Self {
            environment: environment.into(),
            thread: thread.into(),
        }
    }

    pub fn key(&self) -> String {
        serde_json::to_string(&[&self.environment, &self.thread])
            .expect("string pairs always serialize")
    }

    pub fn from_key(key: &str) -> Option<Self> {
        let [environment, thread]: [String; 2] = serde_json::from_str(key).ok()?;
        let identity = Self::new(environment, thread);
        (identity.is_valid() && identity.key() == key).then_some(identity)
    }

    pub fn is_valid(&self) -> bool {
        valid_id(&self.environment, 4096)
            && (valid_id(&self.thread, 8192)
                || ["\0new/", "\0file-many/"].into_iter().any(|prefix| {
                    self.thread
                        .strip_prefix(prefix)
                        .is_some_and(|source| valid_id(source, 8192 - prefix.len()))
                }))
    }

    /// Only for existing fields in saved launch payloads and form bindings.
    pub fn legacy_key(&self) -> String {
        format!("{}/{}", self.environment, self.thread)
    }

    pub fn compact_launch() -> Self {
        Self::new("t3oxide-client", "new-message")
    }

    /// This translates an old reference whose environment is already exact.
    /// Callers look it up only in the canonical map, never in unbound records.
    pub fn imported_launch(environment: &str, legacy_key: &str) -> Option<Self> {
        if legacy_key == "t3oxide-client/new-message" {
            return Some(Self::compact_launch());
        }
        let thread = legacy_key.strip_prefix(environment)?.strip_prefix('/')?;
        let identity = Self::new(environment, thread);
        identity.is_valid().then_some(identity)
    }
}

fn unique_legacy_identity(key: &str) -> Option<ThreadIdentity> {
    if let Some((index, _)) = key.char_indices().find(|&(_, ch)| ch < ' ') {
        let environment = key[..index].strip_suffix('/')?;
        let identity = ThreadIdentity::new(environment, &key[index..]);
        return identity.is_valid().then_some(identity);
    }
    let mut candidates = key
        .match_indices('/')
        .map(|(index, _)| index)
        .filter(|&index| {
            (1..=4096).contains(&index) && (1..=8192).contains(&(key.len() - index - 1))
        });
    let index = candidates.next()?;
    candidates
        .next()
        .is_none()
        .then(|| ThreadIdentity::new(&key[..index], &key[index + 1..]))
}

fn legacy_launch_identity(key: &str, form: &Value) -> Option<ThreadIdentity> {
    // The Go project-launch writer saves the exact project and defaults revision.
    // An ordinary thread-bound form can have a project but has no such revision.
    let revision = form["nativeDefaultsRevision"].as_str()?;
    let project = form["projectId"].as_str()?;
    if revision.is_empty() || !valid_id(project, 4096) {
        return None;
    }
    let project_source = format!("project-launch/{project}");
    let suffix = format!("/{project_source}");
    let identity = if let Some(environment) = key.strip_suffix(&suffix) {
        ThreadIdentity::new(environment, project_source)
    } else {
        let (base, digest) = key.rsplit_once("/batch/")?;
        if !is_batch_digest(digest) {
            return None;
        }
        ThreadIdentity::new(
            base.strip_suffix(&suffix)?,
            format!("{project_source}/batch/{digest}"),
        )
    };
    identity.is_valid().then_some(identity)
}

pub(crate) fn is_batch_digest(digest: &str) -> bool {
    digest.len() == 64
        && digest
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

pub(super) fn migrate(value: &mut Value) -> Result<bool> {
    if let Some(version) = value.get(VERSION_FIELD) {
        ensure!(
            version.as_u64() == Some(VERSION),
            "unsupported durable thread identity version; saved state preserved"
        );
        return Ok(false);
    }
    ensure!(
        value.get(UNBOUND).is_none(),
        "unversioned state already has reserved legacy recovery data; saved state preserved"
    );

    let mut unbound = json!({});
    for collection in COLLECTIONS {
        for (key, original) in std::mem::take(object_mut(value, collection)?) {
            let identity = unique_legacy_identity(&key).or_else(|| {
                (collection == "launchDrafts")
                    .then(|| legacy_launch_identity(&key, &original))
                    .flatten()
            });
            if let Some(identity) = identity {
                object_mut(value, collection)?.insert(identity.key(), original);
            } else {
                unbound[collection][key] = original;
            }
        }
    }
    value[VERSION_FIELD] = json!(VERSION);
    value[UNBOUND] = unbound;
    Ok(true)
}

pub(super) fn validate_collections(value: &Value) -> Result<()> {
    ensure!(
        value[VERSION_FIELD].as_u64() == Some(VERSION),
        "unsupported durable thread identity version"
    );
    let unbound = object(value, UNBOUND)?;
    for collection in COLLECTIONS {
        ensure!(
            object(value, collection)?
                .keys()
                .all(|key| ThreadIdentity::from_key(key).is_some()),
            "saved {collection} requires canonical thread identities"
        );
        if let Some(originals) = unbound.get(collection) {
            ensure!(
                originals.as_object().is_some_and(|map| map.len() <= 40),
                "invalid legacy {collection} recovery data"
            );
        }
    }
    Ok(())
}
