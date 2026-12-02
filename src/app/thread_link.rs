//! Resolve native conversation links against configured environment identities.
use crate::{config::Environment, domain::Thread, ui::Source};
use anyhow::{Context, Result, bail, ensure};

pub(super) fn resolve(
    link: &str,
    current: Option<&Source>,
    environments: &[Environment],
    threads: &[Thread],
) -> Result<Source> {
    let (environment, thread) = if let Some(target) = link.strip_prefix("t3-thread://v2/") {
        target
            .split_once('/')
            .context("Thread link needs an environment and thread ID")?
    } else if let Some(thread) = link.strip_prefix("t3-thread://v1/") {
        (
            current
                .context("This legacy thread link needs a source environment")?
                .environment
                .as_str(),
            thread,
        )
    } else {
        bail!("Unsupported thread link version");
    };
    ensure!(
        crate::domain::valid_id(thread)
            && !link.chars().any(|ch| ch.is_control() || ch.is_whitespace()),
        "Invalid thread link"
    );
    let profile = environments
        .iter()
        .position(|env| env.environment_id == environment)
        .context("Thread link environment is unavailable")?;
    // T3 custom links carry literal IDs, including slashes. Older emitters also
    // escaped IDs. Prefer an exact match before considering a decoded alias.
    let known = |id: &str| {
        threads
            .iter()
            .any(|row| row.profile == profile && row.id == id)
    };
    let decoded = percent_encoding::percent_decode_str(thread)
        .decode_utf8()
        .ok();
    let thread = decoded
        .as_deref()
        .filter(|id| *id != thread && !known(thread) && known(id))
        .unwrap_or(thread);
    Ok(Source {
        profile,
        environment: environment.to_owned(),
        thread: thread.to_owned(),
        ..Source::default()
    })
}
