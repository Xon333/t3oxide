use super::*;

use std::{fs, os::unix::fs::PermissionsExt};

const MOCK_GH: &str = r#"#!/bin/sh
set -eu
[ "$#" -ge 6 ]
[ "$1 $2 $3 $4" = "api --hostname github.com --method" ]
if [ "$6" = "graphql" ]; then
    [ "$5" = "POST" ]
else
    [ "$5" = "GET" ]
fi
[ "$GH_PROMPT_DISABLED" = "1" ]
cd -- "${0%/*}"
mode=$(cat mode)
case "$6" in
    user)
        case "$mode" in
            offline) echo "error connecting to api.github.com" >&2; exit 1 ;;
            no-auth) echo "run gh auth login" >&2; exit 1 ;;
            timeout) exec sleep 60 ;;
            oversized) exec head -c 262145 /dev/zero ;;
            changed) echo '{"login":"next-user"}' ;;
            *) echo '{"login":"fixture-user"}' ;;
        esac
        ;;
    search/issues)
        [ "$7" = "-f" ]
        [ "$9" = "-f" ]
        [ "${10}" = "per_page=25" ]
        query=$8
        case "$mode" in
            unscoped) case "$query" in *' repo:'*) exit 7 ;; esac ;;
            *) case "$query" in *' repo:example/repo') ;; *) exit 7 ;; esac ;;
        esac
        case "$query" in
            'q=is:pr is:open review-requested:fixture-user'*)
                if [ "$mode" = "partial" ]; then
                    echo '{"total_count":8,"incomplete_results":true,"items":[]}'
                elif [ "$mode" = "empty" ] || [ "$mode" = "ci-error" ]; then
                    echo '{"total_count":0,"incomplete_results":false,"items":[]}'
                else
                    printf '{"total_count":42,"incomplete_results":false,"items":['
                    sep=
                    for number in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 22 23 24 25; do
                        printf '%s{"repository_url":"https://api.github.com/repos/example/repo","number":%s,"title":"Review request"}' "$sep" "$number"
                        sep=,
                    done
                    printf ']}'
                fi
                ;;
            'q=is:pr is:open author:fixture-user'|'q=is:pr is:open author:fixture-user repo:example/repo')
                printf '{"total_count":26,"incomplete_results":false,"items":['
                sep=
                number=8
                while [ "$number" -le 32 ]; do
                    printf '%s{"repository_url":"https://api.github.com/repos/example/repo","number":%s,"title":"Fix\\u001b CI"}' "$sep" "$number"
                    sep=,
                    number=$((number + 1))
                done
                printf ']}'
                ;;
            'q=is:pr is:open author:fixture-user status:failure'*)
                echo '{"total_count":1,"incomplete_results":false,"items":[{"repository_url":"https://api.github.com/repos/example/repo","number":90,"title":"Fix failed workflow"}]}'
                ;;
            'q=is:pr author:fixture-user merged:>='????-??-??T??:??:??Z*)
                echo '{"total_count":0,"incomplete_results":false,"items":[]}'
                ;;
            *) exit 8 ;;
        esac
        ;;
    graphql)
        [ "$7" = "-f" ]
        case "$8" in
            *'p0: repository(owner:"example", name:"repo")'*'pullRequest(number:8)'*'statusCheckRollup { state }'*'p24: repository(owner:"example", name:"repo")'*'pullRequest(number:32)'*) ;;
            *) exit 10 ;;
        esac
        [ "$mode" != "ci-error" ] || exit 1
        printf '{"data":{'
        sep=
        index=0
        for state in FAILURE SUCCESS PENDING null EXPECTED ERROR; do
            oid=head
            if [ "$index" = 5 ]; then oid=old; fi
            rollup=null
            if [ "$state" != "null" ]; then rollup=$(printf '{"state":"%s"}' "$state"); fi
            printf '%s"p%s":{"pullRequest":{"headRefOid":"head","commits":{"nodes":[{"commit":{"oid":"%s","statusCheckRollup":%s}}]}}}' "$sep" "$index" "$oid" "$rollup"
            sep=,
            index=$((index + 1))
        done
        while [ "$index" -lt 25 ]; do
            printf ',"p%s":{"pullRequest":{"headRefOid":"head","commits":{"nodes":[{"commit":{"oid":"head","statusCheckRollup":null}}]}}}' "$index"
            index=$((index + 1))
        done
        printf '}}'
        ;;
    *) exit 9 ;;
esac
"#;

struct MockGh {
    dir: tempfile::TempDir,
}

impl MockGh {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("mock gh directory");
        let binary = dir.path().join("gh");
        fs::write(&binary, MOCK_GH).expect("mock gh script");
        fs::set_permissions(binary, fs::Permissions::from_mode(0o700)).expect("executable mock gh");
        Self { dir }
    }

    fn mode(&self, mode: &str) {
        fs::write(self.dir.path().join("mode"), mode).expect("mock gh mode");
    }

    fn queue(&self, repo: Option<&str>) -> GithubQueue {
        let mut queue = GithubQueue::new(repo).expect("valid mock repo");
        queue.gh = self.dir.path().join("gh");
        queue.timeout = Duration::from_secs(2);
        queue
    }
}

fn refresh(queue: &mut GithubQueue) {
    let (wake, completion) = mpsc::sync_channel(1);
    assert!(queue.refresh(move || wake.send(()).expect("wake caller")));
    assert!(queue.is_refreshing());
    assert!(!queue.refresh(|| panic!("duplicate refresh started")));
    completion
        .recv_timeout(Duration::from_secs(10))
        .expect("worker wakes the caller");
    assert!(queue.poll());
    assert!(!queue.is_refreshing());
    assert!(!queue.poll());
}

#[test]
fn scoped_success_has_distinct_counts_and_bounded_rows() {
    let mock = MockGh::new();
    mock.mode("success");
    let mut queue = mock.queue(Some("example/repo"));
    refresh(&mut queue);

    let reviews = queue.state(QueueKind::ReviewRequested);
    assert_eq!(reviews.live_count(), Some(42));
    assert_eq!(
        reviews.last_success().expect("review snapshot").rows.len(),
        25
    );
    let authored = queue.state(QueueKind::AuthoredOpen);
    assert_eq!(authored.live_count(), Some(26));
    let rows = &authored.last_success().expect("authored PR snapshot").rows;
    assert_eq!(rows.len(), 25);
    assert_eq!(
        rows[..6].iter().map(|row| row.ci).collect::<Vec<_>>(),
        [
            CiStatus::Failed,
            CiStatus::Passed,
            CiStatus::Pending,
            CiStatus::NoChecks,
            CiStatus::Pending,
            CiStatus::Unknown,
        ]
    );
    let row = &rows[0];
    assert_eq!(row.repository, "example/repo");
    assert_eq!(row.title, "Fix CI");
    assert_eq!(row.url, "https://github.com/example/repo/pull/8");
    let failures = queue.state(QueueKind::FailingCi);
    assert_eq!(failures.live_count(), Some(1));
    let failure = &failures.last_success().expect("failing CI search").rows[0];
    assert_eq!(failure.url, "https://github.com/example/repo/pull/90");
    assert!(
        rows.iter().all(|row| row.url != failure.url),
        "the separate search finds failures outside the authored page"
    );
    assert_eq!(queue.state(QueueKind::RecentlyMerged).live_count(), Some(0));
}

#[test]
fn authored_rows_remain_live_when_no_reviews_or_ci_lookup_fails() {
    let mock = MockGh::new();
    mock.mode("ci-error");
    let mut queue = mock.queue(Some("example/repo"));
    refresh(&mut queue);

    assert_eq!(
        queue.state(QueueKind::ReviewRequested).live_count(),
        Some(0)
    );
    let authored = queue.state(QueueKind::AuthoredOpen);
    assert_eq!(authored.live_count(), Some(26));
    assert!(
        authored
            .last_success()
            .expect("authored PR snapshot")
            .rows
            .iter()
            .all(|row| row.ci == CiStatus::Unknown)
    );
}

#[test]
fn supports_unscoped_search_and_rejects_invalid_scope() {
    let mock = MockGh::new();
    mock.mode("unscoped");
    let mut queue = mock.queue(None);
    refresh(&mut queue);
    assert_eq!(
        queue.state(QueueKind::ReviewRequested).live_count(),
        Some(42)
    );
    assert!(matches!(
        GithubQueue::new(Some("example/repo is:public")),
        Err(QueueError::InvalidRepo)
    ));
}

#[test]
fn failed_refreshes_retain_cache_until_success_or_account_change() {
    let mock = MockGh::new();
    let mut queue = mock.queue(Some("example/repo"));
    let kind = QueueKind::ReviewRequested;
    mock.mode("success");
    refresh(&mut queue);
    let cached = queue
        .state(kind)
        .last_success()
        .expect("initial success")
        .clone();

    for (mode, error) in [
        ("offline", QueueError::Offline),
        ("no-auth", QueueError::Authentication),
        ("partial", QueueError::InvalidResponse),
    ] {
        mock.mode(mode);
        refresh(&mut queue);
        assert_eq!(queue.state(kind).live_count(), None);
        assert_eq!(
            queue.state(kind),
            &QueueState::Unavailable {
                error,
                cached: Some(cached.clone()),
            }
        );
    }
    assert_eq!(queue.state(QueueKind::AuthoredOpen).live_count(), Some(26));

    mock.mode("empty");
    refresh(&mut queue);
    assert_eq!(queue.state(kind).live_count(), Some(0));
    assert!(
        queue
            .state(kind)
            .last_success()
            .expect("empty success")
            .rows
            .is_empty()
    );

    mock.mode("changed");
    refresh(&mut queue);
    assert_eq!(
        queue.state(kind),
        &QueueState::Unavailable {
            error: QueueError::QueryFailed,
            cached: None
        }
    );
}

#[test]
fn timeout_finishes_in_background_and_preserves_cache() {
    let mock = MockGh::new();
    let mut queue = mock.queue(Some("example/repo"));
    mock.mode("success");
    refresh(&mut queue);
    let kind = QueueKind::ReviewRequested;
    let cached = queue
        .state(kind)
        .last_success()
        .expect("initial success")
        .clone();

    mock.mode("timeout");
    queue.timeout = Duration::from_millis(100);
    refresh(&mut queue);
    assert_eq!(
        queue.state(kind),
        &QueueState::Unavailable {
            error: QueueError::TimedOut,
            cached: Some(cached),
        }
    );
}

#[test]
fn handles_missing_gh_and_caps_subprocess_output() {
    let mock = MockGh::new();
    let mut queue = mock.queue(None);
    mock.mode("oversized");
    refresh(&mut queue);
    let kind = QueueKind::ReviewRequested;
    assert_eq!(
        queue.state(kind),
        &QueueState::Unavailable {
            error: QueueError::OutputLimit,
            cached: None
        }
    );

    queue.gh = mock.dir.path().join("missing-gh");
    refresh(&mut queue);
    assert_eq!(
        queue.state(kind),
        &QueueState::Unavailable {
            error: QueueError::MissingGh,
            cached: None
        }
    );
}
