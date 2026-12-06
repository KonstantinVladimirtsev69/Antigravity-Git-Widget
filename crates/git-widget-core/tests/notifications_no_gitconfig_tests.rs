use git_widget_core::notifications::{
    fetch_notification_refs, publish_ack, read_local_notifications, recipient_hash, send_ping,
    AckRequest, AckStatus, SendPingRequest, DEFAULT_REF_NAMESPACE,
};
use std::{path::Path, process::Command};
use tempfile::{NamedTempFile, TempDir};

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

#[tokio::test]
async fn send_ping_and_publish_ack_succeed_without_global_or_local_git_identity() {
    let empty_global = NamedTempFile::new().unwrap();
    std::env::set_var("GIT_CONFIG_NOSYSTEM", "1");
    std::env::set_var("GIT_CONFIG_GLOBAL", empty_global.path());
    for var in [
        "GIT_AUTHOR_NAME",
        "GIT_AUTHOR_EMAIL",
        "GIT_COMMITTER_NAME",
        "GIT_COMMITTER_EMAIL",
        "EMAIL",
    ] {
        std::env::remove_var(var);
    }

    let tmp = TempDir::new().unwrap();
    let bare = tmp.path().join("remote.git");
    let alice = tmp.path().join("alice");
    let bob = tmp.path().join("bob");
    std::fs::create_dir_all(&bare).unwrap();
    git(&bare, &["init", "--bare", "-b", "main"]);

    git(tmp.path(), &["clone", bare.to_str().unwrap(), "alice"]);
    std::fs::write(alice.join("README.md"), "hello\n").unwrap();
    git(&alice, &["add", "README.md"]);
    git(
        &alice,
        &[
            "-c",
            "user.name=Seed",
            "-c",
            "user.email=seed@example.com",
            "commit",
            "-m",
            "init",
        ],
    );
    git(&alice, &["push", "-u", "origin", "main"]);

    git(tmp.path(), &["clone", bare.to_str().unwrap(), "bob"]);

    // 1) send_ping with completely absent user.name / user.email (falling back to aliases)
    let ping = send_ping(
        &alice,
        "origin",
        DEFAULT_REF_NAMESPACE,
        SendPingRequest {
            to: vec!["work-alias@corp.io".to_string()],
            branch: "main".to_string(),
            message: "no gitconfig ping".to_string(),
        },
        &["alice-alias@corp.io".to_string()],
    )
    .await
    .expect("send_ping must succeed with alias when git identity is absent");
    assert_eq!(ping.from.email, "alice-alias@corp.io");
    assert_eq!(ping.from.name, "Unknown");

    // 2) publish_ack with completely absent user.name / user.email (using matched_recipient_email)
    fetch_notification_refs(&bob, "origin", DEFAULT_REF_NAMESPACE, 8)
        .await
        .unwrap();
    let ack_matched = publish_ack(
        &bob,
        "origin",
        DEFAULT_REF_NAMESPACE,
        AckRequest {
            ping_id: ping.id.clone(),
            status: AckStatus::Done,
            reply: Some("Done without gitconfig".to_string()),
        },
        &["work-alias@corp.io".to_string()],
        Some("work-alias@corp.io"),
    )
    .await
    .expect("publish_ack must succeed with matched_recipient_email when git identity is absent");
    assert_eq!(ack_matched.by.email, "work-alias@corp.io");
    assert_eq!(ack_matched.by.name, "Unknown");

    // 3) publish_ack falling back to aliases when matched_recipient_email is None
    let ack_alias = publish_ack(
        &bob,
        "origin",
        DEFAULT_REF_NAMESPACE,
        AckRequest {
            ping_id: ping.id.clone(),
            status: AckStatus::Seen,
            reply: None,
        },
        &["bob-fallback@corp.io".to_string()],
        None,
    )
    .await
    .expect("publish_ack must succeed with aliases when matched_recipient_email is None");
    assert_eq!(ack_alias.by.email, "bob-fallback@corp.io");

    // 4) Explicitly empty local user.email / user.name must also be handled cleanly
    git(&alice, &["config", "user.email", ""]);
    git(&alice, &["config", "user.name", ""]);
    let ping2 = send_ping(
        &alice,
        "origin",
        DEFAULT_REF_NAMESPACE,
        SendPingRequest {
            to: vec!["work-alias@corp.io".to_string()],
            branch: "main".to_string(),
            message: "empty local email ping".to_string(),
        },
        &["alice-empty@corp.io".to_string()],
    )
    .await
    .expect("send_ping must succeed when local user.email is empty string");
    assert_eq!(ping2.from.email, "alice-empty@corp.io");
    assert_eq!(ping2.from.name, "Unknown");

    // Verify commit objects and refs are readable
    fetch_notification_refs(&alice, "origin", DEFAULT_REF_NAMESPACE, 8)
        .await
        .unwrap();
    let local = read_local_notifications(&alice, DEFAULT_REF_NAMESPACE)
        .await
        .unwrap();
    assert_eq!(local.pings.len(), 2);
    assert_eq!(local.acks.len(), 2);
    let expected_ref = format!(
        "{}/acks/{}/{}",
        DEFAULT_REF_NAMESPACE,
        ping.id,
        recipient_hash("work-alias@corp.io")
    );
    assert!(!git(&bob, &["rev-parse", "--verify", &expected_ref]).is_empty());
}
