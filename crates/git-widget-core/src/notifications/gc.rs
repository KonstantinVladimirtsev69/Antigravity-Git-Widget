//! Automated TTL garbage collection and idempotent manual deletion for notification refs.

use super::{
    git_exec::run_git_notif_raw,
    transport::read_local_notifications,
    types::{
        normalize_namespace, validate_ping_id, AckStatus, GcStats, TTL_ANY_SECS, TTL_DONE_SECS,
    },
    util::parse_rfc3339_utc,
};
use crate::{
    error::{CoreError, Result},
    git_cli::{LOCAL_TIMEOUT_SECS, NETWORK_TIMEOUT_SECS},
    validation::validate_ref_name,
};
use std::path::Path;

/// Deletes `<ns>/pings/<ping_id>` and all linked `<ns>/acks/<ping_id>/*` on remote and locally.
/// Idempotent: ignores `remote ref does not exist` errors when another teammate already deleted it.
pub async fn delete_ping_refs(
    repo_path: &Path,
    remote: &str,
    namespace: &str,
    ping_id: &str,
) -> Result<usize> {
    validate_ref_name(remote, "remote")?;
    validate_ping_id(ping_id)?;
    let ns = normalize_namespace(namespace)?;

    let ping_ref = format!("{ns}/pings/{ping_id}");
    let acks_prefix = format!("{ns}/acks/{ping_id}/");
    let ack_refs = list_refs_with_prefix(repo_path, &acks_prefix).await;

    let mut all_refs = ack_refs.clone();
    all_refs.push(ping_ref);

    for refname in &all_refs {
        let out = run_git_notif_raw(
            repo_path,
            &["push", remote, "--delete", refname],
            None,
            NETWORK_TIMEOUT_SECS,
        )
        .await?;
        if !out.success && !is_missing_remote_ref(&out.stderr) {
            return Err(CoreError::GitFailed {
                code: out.code,
                stderr: crate::clone_validation::redact_url_credentials(out.stderr.trim()),
            });
        }
        let _ = run_git_notif_raw(
            repo_path,
            &["update-ref", "-d", refname],
            None,
            LOCAL_TIMEOUT_SECS,
        )
        .await;
    }
    Ok(ack_refs.len())
}

/// Runs TTL GC on locally fetched notifications:
/// - Deletes ping + linked acks if ALL recipients marked `done` strictly more than 14 days ago (`now - max_done_ts > 14d`).
/// - Deletes any ping + linked acks strictly older than 30 days (`now - created_ts > 30d`).
/// - Preserves active (non-done) pings `<= 30d` (AC-11).
pub async fn run_ttl_gc(
    repo_path: &Path,
    remote: &str,
    namespace: &str,
    now_secs: i64,
) -> Result<GcStats> {
    validate_ref_name(remote, "remote")?;
    let ns = normalize_namespace(namespace)?;
    let local = read_local_notifications(repo_path, ns).await?;
    let mut stats = GcStats::default();

    for ping in &local.pings {
        let Some(created_ts) = parse_rfc3339_utc(&ping.created_at) else {
            continue;
        };
        let expired_any = now_secs - created_ts > TTL_ANY_SECS;

        let expired_done = if !ping.to.is_empty() {
            let mut all_done = true;
            let mut latest_done_ts = i64::MIN;
            for recipient in &ping.to {
                let done_ack = local.acks.iter().find(|a| {
                    a.ping_id == ping.id
                        && a.status == AckStatus::Done
                        && a.by.email.trim().eq_ignore_ascii_case(recipient.trim())
                });
                match done_ack.and_then(|a| parse_rfc3339_utc(&a.updated_at)) {
                    Some(ts) => {
                        if ts > latest_done_ts {
                            latest_done_ts = ts;
                        }
                    }
                    None => {
                        all_done = false;
                        break;
                    }
                }
            }
            all_done && latest_done_ts != i64::MIN && (now_secs - latest_done_ts > TTL_DONE_SECS)
        } else {
            false
        };

        if expired_any || expired_done {
            if let Ok(deleted_acks) = delete_ping_refs(repo_path, remote, ns, &ping.id).await {
                stats.deleted_pings += 1;
                stats.deleted_acks += deleted_acks;
            }
        }
    }
    Ok(stats)
}

async fn list_refs_with_prefix(repo_path: &Path, prefix: &str) -> Vec<String> {
    run_git_notif_raw(
        repo_path,
        &["for-each-ref", "--format=%(refname)", prefix],
        None,
        LOCAL_TIMEOUT_SECS,
    )
    .await
    .ok()
    .filter(|o| o.success)
    .map(|o| {
        o.stdout
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(String::from)
            .collect()
    })
    .unwrap_or_default()
}

fn is_missing_remote_ref(stderr: &str) -> bool {
    let lower = stderr.to_ascii_lowercase();
    lower.contains("remote ref does not exist")
        || lower.contains("not a valid ref")
}

#[cfg(test)]
mod tests {
    use super::is_missing_remote_ref;

    #[test]
    fn wr02_is_missing_remote_ref_does_not_mask_permission_errors() {
        assert!(!is_missing_remote_ref(
            "error: unable to delete 'refs/git-widget/pings/1': remote rejected (permission denied)"
        ));
        assert!(is_missing_remote_ref(
            "error: unable to delete 'refs/git-widget/pings/1': remote ref does not exist"
        ));
    }
}
