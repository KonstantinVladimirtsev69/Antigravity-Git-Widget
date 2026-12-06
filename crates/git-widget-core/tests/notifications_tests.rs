use git_widget_core::{
    graph::get_commit_graph,
    notifications::{
        delete_ping_refs, fetch_notification_refs, generate_ulid, get_repo_user_email,
        list_repo_authors, matches_identity, parse_rfc3339_utc, publish_ack,
        read_local_notifications, recipient_hash, run_ttl_gc, send_ping, AckRequest, AckStatus,
        SendPingRequest, DEFAULT_REF_NAMESPACE, FALLBACK_REF_NAMESPACE,
    },
    scanner::ScannerConfig,
    CoreError,
};
use std::{path::Path, process::Command};
use tempfile::TempDir;

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .expect("git failed to spawn");
    assert!(
        out.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn init_bare_and_clones() -> (TempDir, std::path::PathBuf, std::path::PathBuf, std::path::PathBuf) {
    let tmp = TempDir::new().unwrap();
    let bare = tmp.path().join("remote.git");
    let alice = tmp.path().join("alice");
    let bob = tmp.path().join("bob");
    std::fs::create_dir_all(&bare).unwrap();
    git(&bare, &["init", "--bare", "-b", "main"]);

    git(tmp.path(), &["clone", bare.to_str().unwrap(), "alice"]);
    git(&alice, &["config", "user.name", "Alice Dev"]);
    git(&alice, &["config", "user.email", "Alice@Example.com"]);
    std::fs::write(alice.join("README.md"), "hello\n").unwrap();
    git(&alice, &["add", "README.md"]);
    git(&alice, &["commit", "-m", "init"]);
    git(&alice, &["push", "-u", "origin", "main"]);

    git(tmp.path(), &["clone", bare.to_str().unwrap(), "bob"]);
    git(&bob, &["config", "user.name", "Bob Dev"]);
    git(&bob, &["config", "user.email", "bob@example.com"]);

    (tmp, bare, alice, bob)
}

#[tokio::test]
async fn ac1_and_ac9_ping_ack_lifecycle_with_utf8_and_zero_git_pollution() {
    let (_tmp, _bare, alice, bob) = init_bare_and_clones();
    let head_before = git(&alice, &["rev-parse", "HEAD"]);
    let branches_before = git(&alice, &["branch", "-a"]);

    let ping = send_ping(
        &alice,
        "origin",
        DEFAULT_REF_NAMESPACE,
        SendPingRequest {
            to: vec!["bob@example.com".to_string()],
            branch: "main".to_string(),
            message: "Привет 🚀 посмотри спеку!".to_string(),
        },
        &["alias@corp.io".to_string()],
    )
    .await
    .expect("send_ping must succeed");

    assert_eq!(ping.from.email, "Alice@Example.com");
    assert_eq!(ping.message, "Привет 🚀 посмотри спеку!");

    // AC-12: serialized ping.json on ref must NEVER contain email_aliases
    let raw_ping_json = git(
        &alice,
        &["show", &format!("{}/pings/{}:ping.json", DEFAULT_REF_NAMESPACE, ping.id)],
    );
    assert!(!raw_ping_json.contains("alias@corp.io"));

    // Bob fetches via Protocol v2 single-RTT fetch
    fetch_notification_refs(&bob, "origin", DEFAULT_REF_NAMESPACE, 8)
        .await
        .expect("bob fetch must succeed");
    let local = read_local_notifications(&bob, DEFAULT_REF_NAMESPACE)
        .await
        .expect("read_local_notifications must succeed");
    assert_eq!(local.pings.len(), 1);
    assert_eq!(local.pings[0].id, ping.id);
    assert_eq!(local.pings[0].message, "Привет 🚀 посмотри спеку!");

    // Bob publishes Seen, then Done (fast-forward without --force)
    let seen = publish_ack(
        &bob,
        "origin",
        DEFAULT_REF_NAMESPACE,
        AckRequest {
            ping_id: ping.id.clone(),
            status: AckStatus::Seen,
            reply: None,
        },
        &[],
        None,
    )
    .await
    .expect("seen ack must succeed");
    assert_eq!(seen.status, AckStatus::Seen);

    let done = publish_ack(
        &bob,
        "origin",
        DEFAULT_REF_NAMESPACE,
        AckRequest {
            ping_id: ping.id.clone(),
            status: AckStatus::Done,
            reply: Some("Готово ✅ всё ок!".to_string()),
        },
        &[],
        None,
    )
    .await
    .expect("done fast-forward ack must succeed");
    assert_eq!(done.status, AckStatus::Done);
    assert_eq!(done.reply.as_deref(), Some("Готово ✅ всё ок!"));

    // Alice fetches back and sees Done + reply
    fetch_notification_refs(&alice, "origin", DEFAULT_REF_NAMESPACE, 8)
        .await
        .unwrap();
    let alice_local = read_local_notifications(&alice, DEFAULT_REF_NAMESPACE)
        .await
        .unwrap();
    assert_eq!(alice_local.acks.len(), 1);
    assert_eq!(alice_local.acks[0].status, AckStatus::Done);
    assert_eq!(alice_local.acks[0].reply.as_deref(), Some("Готово ✅ всё ок!"));

    // AC-9: No git pollution in status, HEAD, branches, or commit graph
    assert_eq!(git(&alice, &["status", "--porcelain"]), "");
    assert_eq!(git(&alice, &["rev-parse", "HEAD"]), head_before);
    assert_eq!(git(&alice, &["branch", "-a"]), branches_before);
    let graph = get_commit_graph(&alice, true, None, 50).await.unwrap();
    assert!(
        !graph.commits.iter().any(|c| c.subject.contains("git-widget")),
        "commit graph must not include notification commits"
    );
}

#[tokio::test]
async fn ac2_fallback_namespace_refs_notes_git_widget() {
    let (_tmp, _bare, alice, bob) = init_bare_and_clones();
    let ping = send_ping(
        &alice,
        "origin",
        FALLBACK_REF_NAMESPACE,
        SendPingRequest {
            to: vec!["bob@example.com".to_string()],
            branch: "main".to_string(),
            message: String::new(),
        },
        &[],
    )
    .await
    .unwrap();

    fetch_notification_refs(&bob, "origin", FALLBACK_REF_NAMESPACE, 8)
        .await
        .unwrap();
    let local = read_local_notifications(&bob, FALLBACK_REF_NAMESPACE)
        .await
        .unwrap();
    assert_eq!(local.pings.len(), 1);
    assert_eq!(local.pings[0].id, ping.id);
    assert_eq!(local.pings[0].message, "");
}

#[test]
fn ac5_identity_matching_and_scanner_config_defaults() {
    let aliases = vec![" Work@Corp.IO ".to_string(), "work@corp.io".to_string()];
    assert!(matches_identity("alice@example.com", Some("ALICE@EXAMPLE.COM"), &aliases));
    assert!(matches_identity("work@corp.io", Some("alice@example.com"), &aliases));
    assert!(matches_identity("WORK@corp.io", None, &aliases));
    assert!(!matches_identity("other@corp.io", None, &aliases));

    let cfg = ScannerConfig::default();
    assert_eq!(cfg.notification_ref_namespace, DEFAULT_REF_NAMESPACE);
    assert!(cfg.notifications_enabled);
    assert!(cfg.email_aliases.is_empty());
}

#[tokio::test]
async fn ac8_and_ac11_ttl_gc_boundaries_and_idempotent_delete() {
    let (_tmp, _bare, alice, bob) = init_bare_and_clones();
    let ping = send_ping(
        &alice,
        "origin",
        DEFAULT_REF_NAMESPACE,
        SendPingRequest {
            to: vec!["bob@example.com".to_string()],
            branch: "main".to_string(),
            message: "check".to_string(),
        },
        &[],
    )
    .await
    .unwrap();

    let created_ts = parse_rfc3339_utc(&ping.created_at).unwrap();

    // AC-11: Active (not done) ping at exactly 30 days MUST NOT be deleted
    let stats_30d = run_ttl_gc(
        &alice,
        "origin",
        DEFAULT_REF_NAMESPACE,
        created_ts + 30 * 86400,
    )
    .await
    .unwrap();
    assert_eq!(stats_30d.deleted_pings, 0);

    // Bob marks done -> at exactly 14 days MUST NOT be deleted; at 14d + 1s MUST be deleted
    fetch_notification_refs(&bob, "origin", DEFAULT_REF_NAMESPACE, 8)
        .await
        .unwrap();
    let done = publish_ack(
        &bob,
        "origin",
        DEFAULT_REF_NAMESPACE,
        AckRequest {
            ping_id: ping.id.clone(),
            status: AckStatus::Done,
            reply: None,
        },
        &[],
        None,
    )
    .await
    .unwrap();
    let done_ts = parse_rfc3339_utc(&done.updated_at).unwrap();

    fetch_notification_refs(&alice, "origin", DEFAULT_REF_NAMESPACE, 8)
        .await
        .unwrap();
    let stats_14d_exact = run_ttl_gc(
        &alice,
        "origin",
        DEFAULT_REF_NAMESPACE,
        done_ts + 14 * 86400,
    )
    .await
    .unwrap();
    assert_eq!(stats_14d_exact.deleted_pings, 0);

    let stats_14d_plus = run_ttl_gc(
        &alice,
        "origin",
        DEFAULT_REF_NAMESPACE,
        done_ts + 14 * 86400 + 1,
    )
    .await
    .unwrap();
    assert_eq!(stats_14d_plus.deleted_pings, 1);

    // Idempotent second delete on already-deleted remote ref must succeed
    delete_ping_refs(&alice, "origin", DEFAULT_REF_NAMESPACE, &ping.id)
        .await
        .expect("second delete must be idempotent");
}

#[tokio::test]
async fn edge_validation_and_authors_and_concurrency() {
    let (_tmp, _bare, alice, bob) = init_bare_and_clones();

    // Empty recipients rejected
    let err_empty = send_ping(
        &alice,
        "origin",
        DEFAULT_REF_NAMESPACE,
        SendPingRequest {
            to: vec![],
            branch: "main".to_string(),
            message: "hi".to_string(),
        },
        &[],
    )
    .await;
    assert!(err_empty.is_err());

    // > 500 Unicode chars rejected
    let long_msg = "🚀".repeat(501);
    let err_long = send_ping(
        &alice,
        "origin",
        DEFAULT_REF_NAMESPACE,
        SendPingRequest {
            to: vec!["bob@example.com".to_string()],
            branch: "main".to_string(),
            message: long_msg,
        },
        &[],
    )
    .await;
    assert!(err_long.is_err());

    // Exactly 500 Unicode chars accepted
    let ok_msg = "я".repeat(500);
    let p1 = send_ping(
        &alice,
        "origin",
        DEFAULT_REF_NAMESPACE,
        SendPingRequest {
            to: vec!["bob@example.com".to_string()],
            branch: "main".to_string(),
            message: ok_msg,
        },
        &[],
    )
    .await
    .unwrap();

    // Concurrent ping from Bob succeeds without collision
    let p2 = send_ping(
        &bob,
        "origin",
        DEFAULT_REF_NAMESPACE,
        SendPingRequest {
            to: vec!["alice@example.com".to_string()],
            branch: "main".to_string(),
            message: "second".to_string(),
        },
        &[],
    )
    .await
    .unwrap();
    assert_ne!(p1.id, p2.id);

    // Authors and user.email discovery
    let authors = list_repo_authors(&alice, 100).await.unwrap();
    assert!(authors.iter().any(|a| a.email.eq_ignore_ascii_case("alice@example.com")));
    assert_eq!(get_repo_user_email(&alice).await.as_deref(), Some("Alice@Example.com"));

    // Delete ping with 0 acks succeeds
    delete_ping_refs(&alice, "origin", DEFAULT_REF_NAMESPACE, &p1.id)
        .await
        .unwrap();

    // ULID monotonicity and deterministic recipient_hash
    let u1 = generate_ulid();
    let u2 = generate_ulid();
    assert_eq!(u1.len(), 26);
    assert!(u2 > u1);
    assert_eq!(recipient_hash(" Bob@Example.COM "), recipient_hash("bob@example.com"));
    assert_eq!(recipient_hash("bob@example.com").len(), 16);
}

#[tokio::test]
async fn t13_05_redacts_https_credentials_in_git_errors() {
    let (_tmp, _bare, alice, _bob) = init_bare_and_clones();
    git(
        &alice,
        &[
            "remote",
            "add",
            "secret",
            "https://alice:ghp_SuperSecretToken123@127.0.0.1:1/org/repo.git",
        ],
    );
    let err = fetch_notification_refs(&alice, "secret", DEFAULT_REF_NAMESPACE, 15)
        .await
        .expect_err("fetch against closed port must fail");
    match err {
        CoreError::GitFailed { stderr, .. } => {
            assert!(
                !stderr.contains("ghp_SuperSecretToken123"),
                "token leaked in stderr: {stderr}"
            );
        }
        CoreError::Timeout(..) => {}
        other => panic!("expected GitFailed or Timeout, got {other:?}"),
    }
    let redacted = git_widget_core::clone_validation::redact_url_credentials(
        "fatal: repository 'https://alice:ghp_SuperSecretToken123@github.com/org/repo.git/' not found",
    );
    assert!(!redacted.contains("ghp_SuperSecretToken123"));
    assert!(redacted.contains("***@github.com"));
}

#[tokio::test]
async fn cr03_publish_ack_uses_matched_alias_and_works_with_empty_user_email() {
    let (_tmp, _bare, alice, bob) = init_bare_and_clones();
    let ping = send_ping(
        &alice,
        "origin",
        DEFAULT_REF_NAMESPACE,
        SendPingRequest {
            to: vec!["work-alias@corp.io".to_string()],
            branch: "main".to_string(),
            message: "alias check".to_string(),
        },
        &[],
    )
    .await
    .unwrap();

    // Unset user.email in Bob's repo
    git(&bob, &["config", "--unset", "user.email"]);
    fetch_notification_refs(&bob, "origin", DEFAULT_REF_NAMESPACE, 8)
        .await
        .unwrap();

    let aliases = vec!["work-alias@corp.io".to_string()];
    let ack = publish_ack(
        &bob,
        "origin",
        DEFAULT_REF_NAMESPACE,
        AckRequest {
            ping_id: ping.id.clone(),
            status: AckStatus::Done,
            reply: Some("Done via alias".to_string()),
        },
        &aliases,
        Some("work-alias@corp.io"),
    )
    .await
    .expect("publish_ack must succeed with alias when user.email is empty");

    assert_eq!(ack.by.email, "work-alias@corp.io");
    let expected_ref = format!(
        "{}/acks/{}/{}",
        DEFAULT_REF_NAMESPACE,
        ping.id,
        recipient_hash("work-alias@corp.io")
    );
    let rev = git(&bob, &["rev-parse", "--verify", &expected_ref]);
    assert!(!rev.is_empty());

    // GC must match alias ack and clean up after > 14 days
    fetch_notification_refs(&alice, "origin", DEFAULT_REF_NAMESPACE, 8)
        .await
        .unwrap();
    let done_ts = parse_rfc3339_utc(&ack.updated_at).unwrap();
    let stats = run_ttl_gc(&alice, "origin", DEFAULT_REF_NAMESPACE, done_ts + 14 * 86400 + 1)
        .await
        .unwrap();
    assert_eq!(stats.deleted_pings, 1);
    assert_eq!(stats.deleted_acks, 1);
}

fn write_raw_ref_json(repo: &Path, refname: &str, filename: &str, json: &str) {
    let mut child = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["hash-object", "-w", "--stdin"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    use std::io::Write;
    child.stdin.as_mut().unwrap().write_all(json.as_bytes()).unwrap();
    let blob = String::from_utf8(child.wait_with_output().unwrap().stdout)
        .unwrap()
        .trim()
        .to_string();

    let tree_entry = format!("100644 blob {blob}\t{filename}\n");
    let mut mktree = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["mktree"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    mktree.stdin.as_mut().unwrap().write_all(tree_entry.as_bytes()).unwrap();
    let tree = String::from_utf8(mktree.wait_with_output().unwrap().stdout)
        .unwrap()
        .trim()
        .to_string();

    let commit = git(repo, &["commit-tree", &tree, "-m", "test"]);
    git(repo, &["update-ref", refname, &commit]);
}

#[tokio::test]
async fn t13_09_read_local_notifications_skips_mismatched_ref_ids_and_oversized_blobs() {
    let (_tmp, _bare, alice, _bob) = init_bare_and_clones();

    // 1) Spoofed ping.id != ref ULID
    let spoof_ping = serde_json::json!({
        "version": 1,
        "id": "REAL_PING_ID",
        "from": { "name": "Mallory", "email": "mallory@evil.test" },
        "to": ["bob@example.com"],
        "branch": "main",
        "message": "spoof",
        "created_at": "2020-01-01T00:00:00Z"
    })
    .to_string();
    write_raw_ref_json(
        &alice,
        &format!("{DEFAULT_REF_NAMESPACE}/pings/SPOOF_PING_ID"),
        "ping.json",
        &spoof_ping,
    );

    // 2) Spoofed ack recipient hash != ref hash
    let spoof_ack = serde_json::json!({
        "version": 1,
        "ping_id": "REAL_PING_ID",
        "by": { "name": "Bob", "email": "bob@example.com" },
        "status": "done",
        "reply": null,
        "updated_at": "2026-01-01T00:00:00Z"
    })
    .to_string();
    write_raw_ref_json(
        &alice,
        &format!("{DEFAULT_REF_NAMESPACE}/acks/REAL_PING_ID/0000000000000000"),
        "ack.json",
        &spoof_ack,
    );

    // 3) Oversized blob (> 16 KiB)
    let big_msg = "x".repeat(20_000);
    let big_ping = serde_json::json!({
        "version": 1,
        "id": "BIG_PING_ID",
        "from": { "name": "Alice", "email": "alice@example.com" },
        "to": ["bob@example.com"],
        "branch": "main",
        "message": big_msg,
        "created_at": "2026-01-01T00:00:00Z"
    })
    .to_string();
    write_raw_ref_json(
        &alice,
        &format!("{DEFAULT_REF_NAMESPACE}/pings/BIG_PING_ID"),
        "ping.json",
        &big_ping,
    );

    let local = read_local_notifications(&alice, DEFAULT_REF_NAMESPACE)
        .await
        .unwrap();
    assert!(local.pings.is_empty(), "spoofed/oversized pings must be skipped");
    assert!(local.acks.is_empty(), "mismatched ack hash must be skipped");
}
