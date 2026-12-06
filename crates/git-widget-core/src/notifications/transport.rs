//! Pure-Git commit-backed ref transport for team notifications.

use super::{
    git_exec::{
        get_repo_user_email, get_repo_user_name, run_git_notif, run_git_notif_raw,
        run_git_notif_with_env,
    },
    types::{
        normalize_namespace, normalize_recipients, recipient_hash, validate_ping_id,
        validate_text_limit, AckPayload, AckRequest, LocalNotifications, Participant, PingPayload,
        SendPingRequest, MAX_NOTIFICATION_BLOB_BYTES, MAX_NOTIFICATION_REFS,
    },
    util::{format_rfc3339_utc, generate_ulid, now_unix_secs},
};
use crate::{
    error::{CoreError, Result},
    git_cli::{LOCAL_TIMEOUT_SECS, NETWORK_TIMEOUT_SECS},
    validation::validate_ref_name,
};
use std::path::Path;

async fn build_single_file_commit(
    repo_path: &Path,
    filename: &str,
    json_bytes: &[u8],
    parent_sha: Option<&str>,
    commit_msg: &str,
    author: &Participant,
) -> Result<String> {
    let blob_out = run_git_notif(
        repo_path,
        &["hash-object", "-w", "--stdin"],
        Some(json_bytes),
        LOCAL_TIMEOUT_SECS,
    )
    .await?;
    let blob_sha = blob_out.stdout.trim().to_string();

    let tree_entry = format!("100644 blob {blob_sha}\t{filename}\n");
    let tree_out = run_git_notif(
        repo_path,
        &["mktree"],
        Some(tree_entry.as_bytes()),
        LOCAL_TIMEOUT_SECS,
    )
    .await?;
    let tree_sha = tree_out.stdout.trim().to_string();

    let mut args = vec!["commit-tree", &tree_sha];
    if let Some(parent) = parent_sha {
        args.push("-p");
        args.push(parent);
    }
    let author_name = {
        let trimmed = author.name.trim();
        if trimmed.is_empty() { "Unknown" } else { trimmed }
    };
    let author_email = author.email.trim();
    // Pass explicit author/committer identity so `git commit-tree` works on clean CI runners
    // or repos without `user.email`/`user.name` when identity came from aliases or matched recipient.
    let envs = [
        ("GIT_AUTHOR_NAME", author_name),
        ("GIT_AUTHOR_EMAIL", author_email),
        ("GIT_COMMITTER_NAME", author_name),
        ("GIT_COMMITTER_EMAIL", author_email),
    ];
    let commit_out = run_git_notif_with_env(
        repo_path,
        &args,
        &envs,
        Some(commit_msg.as_bytes()),
        LOCAL_TIMEOUT_SECS,
    )
    .await?;
    Ok(commit_out.stdout.trim().to_string())
}

/// Creates a commit-backed `ping.json` ref and pushes it to `<ns>/pings/<ulid>` without touching HEAD/index/working tree.
/// Note: `aliases` is only used as a fallback when `git config user.email` is empty, and NEVER serialized (AC-12).
pub async fn send_ping(
    repo_path: &Path,
    remote: &str,
    namespace: &str,
    req: SendPingRequest,
    aliases: &[String],
) -> Result<PingPayload> {
    validate_ref_name(remote, "remote")?;
    validate_ref_name(&req.branch, "branch")?;
    let ns = normalize_namespace(namespace)?;
    let to = normalize_recipients(&req.to)?;
    validate_text_limit(&req.message, "message")?;

    let email = get_repo_user_email(repo_path)
        .await
        .or_else(|| aliases.iter().map(|s| s.trim()).find(|s| !s.is_empty()).map(String::from))
        .ok_or_else(|| {
            CoreError::InvalidInput(
                "git config user.email is empty and no email_aliases configured in Settings".to_string(),
            )
        })?;
    let name = get_repo_user_name(repo_path).await;

    let payload = PingPayload {
        version: 1,
        id: generate_ulid(),
        from: Participant { name, email },
        to,
        branch: req.branch,
        message: req.message,
        created_at: format_rfc3339_utc(now_unix_secs()),
    };
    let json_bytes = serde_json::to_vec(&payload)?;
    let commit_sha = build_single_file_commit(
        repo_path,
        "ping.json",
        &json_bytes,
        None,
        &format!("git-widget ping {}", payload.id),
        &payload.from,
    )
    .await?;

    let ref_name = format!("{ns}/pings/{}", payload.id);
    let refspec = format!("{commit_sha}:{ref_name}");
    run_git_notif(repo_path, &["push", remote, &refspec], None, NETWORK_TIMEOUT_SECS).await?;
    let _ = run_git_notif_raw(
        repo_path,
        &["update-ref", &ref_name, &commit_sha],
        None,
        LOCAL_TIMEOUT_SECS,
    )
    .await;
    Ok(payload)
}

/// Publishes or fast-forward updates `ack.json` on `<ns>/acks/<ping_id>/<recipient_hash>` without `--force`.
/// Note: `aliases` is only used as a fallback/match and is NEVER serialized (AC-12).
pub async fn publish_ack(
    repo_path: &Path,
    remote: &str,
    namespace: &str,
    req: AckRequest,
    aliases: &[String],
    matched_recipient_email: Option<&str>,
) -> Result<AckPayload> {
    validate_ref_name(remote, "remote")?;
    validate_ping_id(&req.ping_id)?;
    let ns = normalize_namespace(namespace)?;
    if let Some(ref reply) = req.reply {
        validate_text_limit(reply, "reply")?;
    }

    let email = matched_recipient_email
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .or(get_repo_user_email(repo_path).await)
        .or_else(|| aliases.iter().map(|s| s.trim()).find(|s| !s.is_empty()).map(String::from))
        .ok_or_else(|| {
            CoreError::InvalidInput(
                "git config user.email is empty and no email_aliases configured in Settings".to_string(),
            )
        })?;
    let name = get_repo_user_name(repo_path).await;
    let hash = recipient_hash(&email);
    let ref_name = format!("{ns}/acks/{}/{hash}", req.ping_id);

    let prev_sha = run_git_notif_raw(repo_path, &["rev-parse", "--verify", &ref_name], None, LOCAL_TIMEOUT_SECS)
        .await
        .ok()
        .filter(|o| o.success && !o.stdout.trim().is_empty())
        .map(|o| o.stdout.trim().to_string());

    let reply = req.reply.and_then(|r| {
        let t = r.trim().to_string();
        if t.is_empty() { None } else { Some(t) }
    });
    let payload = AckPayload {
        version: 1,
        ping_id: req.ping_id.clone(),
        by: Participant { name, email },
        status: req.status,
        reply,
        updated_at: format_rfc3339_utc(now_unix_secs()),
    };
    let json_bytes = serde_json::to_vec(&payload)?;
    let commit_sha = build_single_file_commit(
        repo_path,
        "ack.json",
        &json_bytes,
        prev_sha.as_deref(),
        &format!("git-widget ack {}", payload.ping_id),
        &payload.by,
    )
    .await?;

    let refspec = format!("{commit_sha}:{ref_name}");
    run_git_notif(repo_path, &["push", remote, &refspec], None, NETWORK_TIMEOUT_SECS).await?;
    let _ = run_git_notif_raw(
        repo_path,
        &["update-ref", &ref_name, &commit_sha],
        None,
        LOCAL_TIMEOUT_SECS,
    )
    .await;
    Ok(payload)
}

/// Single-RTT Protocol v2 fetch for all notification refs under `<ns>/*`.
pub async fn fetch_notification_refs(
    repo_path: &Path,
    remote: &str,
    namespace: &str,
    timeout_secs: u64,
) -> Result<()> {
    validate_ref_name(remote, "remote")?;
    let ns = normalize_namespace(namespace)?;
    let refspec = format!("+{ns}/*:{ns}/*");
    run_git_notif(
        repo_path,
        &["-c", "protocol.version=2", "fetch", "--no-tags", "--prune", remote, &refspec],
        None,
        timeout_secs,
    )
    .await?;
    Ok(())
}

/// Reads and parses all locally fetched `ping.json` and `ack.json` refs under `<ns>/*`.
pub async fn read_local_notifications(repo_path: &Path, namespace: &str) -> Result<LocalNotifications> {
    let ns = normalize_namespace(namespace)?;
    let pings_prefix = format!("{ns}/pings/");
    let acks_prefix = format!("{ns}/acks/");
    let out = run_git_notif_raw(
        repo_path,
        &["for-each-ref", "--format=%(refname)", &pings_prefix, &acks_prefix],
        None,
        LOCAL_TIMEOUT_SECS,
    )
    .await?;
    if !out.success || out.stdout.trim().is_empty() {
        return Ok(LocalNotifications::default());
    }

    let mut result = LocalNotifications::default();
    for refname in out
        .stdout
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .take(MAX_NOTIFICATION_REFS)
    {
        if let Some(ref_ulid) = refname.strip_prefix(&pings_prefix) {
            if validate_ping_id(ref_ulid).is_err() {
                continue;
            }
            let spec = format!("{refname}:ping.json");
            if let Ok(show) = run_git_notif_raw(repo_path, &["show", &spec], None, LOCAL_TIMEOUT_SECS).await {
                if show.success && show.stdout.len() <= MAX_NOTIFICATION_BLOB_BYTES {
                    if let Ok(ping) = serde_json::from_str::<PingPayload>(&show.stdout) {
                        if ping.id == ref_ulid {
                            result.pings.push(ping);
                        }
                    }
                }
            }
        } else if let Some(rest) = refname.strip_prefix(&acks_prefix) {
            let Some((ref_ulid, ref_hash)) = rest.split_once('/') else {
                continue;
            };
            if ref_hash.contains('/') || validate_ping_id(ref_ulid).is_err() {
                continue;
            }
            let spec = format!("{refname}:ack.json");
            if let Ok(show) = run_git_notif_raw(repo_path, &["show", &spec], None, LOCAL_TIMEOUT_SECS).await {
                if show.success && show.stdout.len() <= MAX_NOTIFICATION_BLOB_BYTES {
                    if let Ok(ack) = serde_json::from_str::<AckPayload>(&show.stdout) {
                        if ack.ping_id == ref_ulid && recipient_hash(&ack.by.email) == ref_hash {
                            result.acks.push(ack);
                        }
                    }
                }
            }
        }
    }
    Ok(result)
}
