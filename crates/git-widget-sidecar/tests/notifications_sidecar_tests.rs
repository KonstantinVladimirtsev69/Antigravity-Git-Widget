use axum::{
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    Json,
};
use git_widget_core::{
    notifications::{
        publish_ack, send_ping, AckRequest, AckStatus, SendPingRequest, DEFAULT_REF_NAMESPACE,
    },
    scanner::{RepoInfo, ScannerConfig},
};
use git_widget_sidecar::{
    clone_routes::CloneManager,
    notifications::{
        routes::{
            authors_handler, delete_notification_handler, send_notification_handler,
            DeleteNotificationBody, SendNotificationBody,
        },
        escape_xml, BackoffTracker, NotificationManager, NotifiedStore, ToastDispatcher, ToastEvent,
    },
    routes::{AppState, RepoQuery},
    update_routes::UpdateManager,
};
use std::{
    path::Path,
    process::Command,
    sync::{Arc, Mutex},
};
use tempfile::TempDir;
use tokio::sync::RwLock;

#[derive(Default)]
struct RecordingToast {
    events: Mutex<Vec<ToastEvent>>,
}

impl ToastDispatcher for RecordingToast {
    fn send(&self, event: ToastEvent) {
        self.events.lock().unwrap().push(event);
    }
}

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git").arg("-C").arg(dir).args(args).output().unwrap();
    assert!(out.status.success(), "git {:?} failed", args);
}

#[test]
fn ac4_backoff_progression_and_reset() {
    let mut tracker = BackoffTracker::default();
    let repo = "C:\\Projects\\broken";
    assert!(tracker.is_due(repo, 1000));

    // 1st failure -> 5m (300s)
    tracker.record_failure(repo, 1000);
    assert!(!tracker.is_due(repo, 1299));
    assert!(tracker.is_due(repo, 1300));

    // 2nd failure -> 15m (900s)
    tracker.record_failure(repo, 1300);
    assert!(!tracker.is_due(repo, 2199));
    assert!(tracker.is_due(repo, 2200));

    // 3rd failure -> 60m (3600s), capped at 60m
    tracker.record_failure(repo, 2200);
    assert!(!tracker.is_due(repo, 5799));
    assert!(tracker.is_due(repo, 5800));

    tracker.record_failure(repo, 5800);
    assert!(!tracker.is_due(repo, 9399));
    assert!(tracker.is_due(repo, 9400));

    // Reset on success
    tracker.record_success(repo);
    assert!(tracker.is_due(repo, 9400));
}

#[test]
fn ac10_notified_store_persists_across_restarts_and_xml_escapes() {
    let tmp = TempDir::new().unwrap();
    let store_path = tmp.path().join("notified_ids.json");

    {
        let mut store = NotifiedStore::load_from(store_path.clone());
        assert!(store.mark_if_new("ping:01TEST"));
        assert!(!store.mark_if_new("ping:01TEST"));
        store.save();
    }

    // Reload simulates sidecar restart (AC-10)
    let mut reloaded = NotifiedStore::load_from(store_path);
    assert!(!reloaded.mark_if_new("ping:01TEST"));
    assert!(reloaded.mark_if_new("ack-done:01TEST:abcd1234"));

    // XML escaping check
    assert_eq!(
        escape_xml("Fix <tag> & \"quotes\" 'ok'"),
        "Fix &lt;tag&gt; &amp; &quot;quotes&quot; &apos;ok&apos;"
    );
}

#[tokio::test]
async fn ac7_and_ac10_toast_fires_only_when_unfocused_and_never_repeats_after_restart() {
    let tmp = TempDir::new().unwrap();
    let bare = tmp.path().join("remote.git");
    let alice = tmp.path().join("alice");
    let bob = tmp.path().join("bob");
    std::fs::create_dir_all(&bare).unwrap();
    git(&bare, &["init", "--bare", "-b", "main"]);
    git(tmp.path(), &["clone", bare.to_str().unwrap(), "alice"]);
    git(&alice, &["config", "user.name", "Alice"]);
    git(&alice, &["config", "user.email", "alice@example.com"]);
    std::fs::write(alice.join("a.txt"), "1").unwrap();
    git(&alice, &["add", "."]);
    git(&alice, &["commit", "-m", "init"]);
    git(&alice, &["push", "-u", "origin", "main"]);

    git(tmp.path(), &["clone", bare.to_str().unwrap(), "bob"]);
    git(&bob, &["config", "user.name", "Bob"]);
    git(&bob, &["config", "user.email", "bob@example.com"]);

    send_ping(
        &alice,
        "origin",
        DEFAULT_REF_NAMESPACE,
        SendPingRequest {
            to: vec!["bob@example.com".into()],
            branch: "main".into(),
            message: "Review please".into(),
        },
        &[],
    )
    .await
    .unwrap();

    let store_path = tmp.path().join("notified.json");
    let toast = Arc::new(RecordingToast::default());
    let mgr = Arc::new(NotificationManager::with_deps(store_path.clone(), toast.clone()));
    let cfg = ScannerConfig::default();
    let repos = vec![RepoInfo {
        name: "bob".into(),
        path: bob.to_string_lossy().to_string(),
        is_worktree: false,
        main_repo_path: None,
    }];

    // Focused window suppresses toast
    mgr.set_focus(true, false).await;
    mgr.poll_repos_now(&repos, &cfg, false).await;
    assert_eq!(toast.events.lock().unwrap().len(), 0);

    // Mobile Web suppresses toast even when unfocused
    mgr.set_focus(false, true).await;
    mgr.poll_repos_now(&repos, &cfg, false).await;
    assert_eq!(toast.events.lock().unwrap().len(), 0);

    // Unfocused desktop fires toast once
    mgr.set_focus(false, false).await;
    mgr.poll_repos_now(&repos, &cfg, false).await;
    assert_eq!(toast.events.lock().unwrap().len(), 1);

    // Simulated sidecar restart with same persisted store_path MUST NOT re-fire toast (AC-10)
    let toast2 = Arc::new(RecordingToast::default());
    let mgr2 = Arc::new(NotificationManager::with_deps(store_path, toast2.clone()));
    mgr2.set_focus(false, false).await;
    mgr2.poll_repos_now(&repos, &cfg, false).await;
    assert_eq!(toast2.events.lock().unwrap().len(), 0);

    // Snapshot contains 1 unread inbox item
    let snap = mgr2.snapshot().await;
    assert_eq!(snap.unread_count, 1);
    assert_eq!(snap.inbox.len(), 1);
    assert_eq!(snap.inbox[0].branch, "main");
}

fn make_test_app_state(root: &Path, store_path: std::path::PathBuf, toast: Arc<dyn ToastDispatcher>) -> Arc<AppState> {
    let mut cfg = ScannerConfig::default();
    cfg.roots = vec![root.to_string_lossy().to_string()];
    Arc::new(AppState {
        ui_token: None,
        agentapi_exe: None,
        project_id: None,
        conversation_id: None,
        config: Arc::new(RwLock::new(cfg)),
        serve_port: None,
        port_file: None,
        watch_parent_pid: None,
        update: Arc::new(UpdateManager::new()),
        clone: Arc::new(CloneManager::new()),
        notifications: Arc::new(NotificationManager::with_deps(store_path, toast)),
    })
}

#[test]
fn wr05_t13_07_escape_xml_strips_control_chars() {
    assert_eq!(
        escape_xml("hi\x01\x07\x08\x0B\x0C\x1F\t\n\rok"),
        "hi\t\n\rok"
    );
}

#[tokio::test]
async fn cr02_t13_04_delete_handler_fails_closed_when_ping_missing_locally() {
    let tmp = TempDir::new().unwrap();
    let bare = tmp.path().join("remote.git");
    let alice = tmp.path().join("alice");
    std::fs::create_dir_all(&bare).unwrap();
    git(&bare, &["init", "--bare", "-b", "main"]);
    git(tmp.path(), &["clone", bare.to_str().unwrap(), "alice"]);
    git(&alice, &["config", "user.name", "Alice"]);
    git(&alice, &["config", "user.email", "alice@example.com"]);
    std::fs::write(alice.join("a.txt"), "1").unwrap();
    git(&alice, &["add", "."]);
    git(&alice, &["commit", "-m", "init"]);
    git(&alice, &["push", "-u", "origin", "main"]);

    let st = make_test_app_state(
        tmp.path(),
        tmp.path().join("notified.json"),
        Arc::new(RecordingToast::default()),
    );

    let resp = delete_notification_handler(
        State(st),
        HeaderMap::new(),
        Json(DeleteNotificationBody {
            repo: alice.to_string_lossy().to_string(),
            remote: None,
            ping_id: "01NONEXISTENT0000000000000".to_string(),
        }),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn t13_08_routes_reject_repo_outside_configured_roots() {
    let tmp = TempDir::new().unwrap();
    let outside = TempDir::new().unwrap();
    let st = make_test_app_state(
        tmp.path(),
        tmp.path().join("notified.json"),
        Arc::new(RecordingToast::default()),
    );

    let resp_authors = authors_handler(
        State(Arc::clone(&st)),
        HeaderMap::new(),
        Query(RepoQuery {
            repo: outside.path().to_string_lossy().to_string(),
            remote: None,
        }),
    )
    .await;
    assert_eq!(resp_authors.status(), StatusCode::FORBIDDEN);

    let resp_unc = send_notification_handler(
        State(st),
        HeaderMap::new(),
        Json(SendNotificationBody {
            repo: r"\\evil-server\share\repo".to_string(),
            remote: None,
            branch: "main".to_string(),
            to: vec!["bob@example.com".to_string()],
            message: "hi".to_string(),
        }),
    )
    .await;
    assert_eq!(resp_unc.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn cr04_in_flight_guard_releases_on_dropped_future() {
    let tmp = TempDir::new().unwrap();
    let bare = tmp.path().join("remote.git");
    let alice = tmp.path().join("alice");
    std::fs::create_dir_all(&bare).unwrap();
    git(&bare, &["init", "--bare", "-b", "main"]);
    git(tmp.path(), &["clone", bare.to_str().unwrap(), "alice"]);
    git(&alice, &["config", "user.name", "Alice"]);
    git(&alice, &["config", "user.email", "alice@example.com"]);
    std::fs::write(alice.join("a.txt"), "1").unwrap();
    git(&alice, &["add", "."]);
    git(&alice, &["commit", "-m", "init"]);
    git(&alice, &["push", "-u", "origin", "main"]);

    let mgr = Arc::new(NotificationManager::with_deps(
        tmp.path().join("notified.json"),
        Arc::new(RecordingToast::default()),
    ));
    let cfg = ScannerConfig::default();
    let repo = RepoInfo {
        name: "alice".into(),
        path: alice.to_string_lossy().to_string(),
        is_worktree: false,
        main_repo_path: None,
    };

    // Abort/drop poll_single_repo mid-flight
    {
        let mgr_clone = Arc::clone(&mgr);
        let r = repo.clone();
        let c = cfg.clone();
        let handle = tokio::spawn(async move {
            mgr_clone.poll_single_repo(&r, &c, false, false).await;
        });
        tokio::task::yield_now().await;
        handle.abort();
        let _ = handle.await;
    }

    // Subsequent poll MUST NOT be permanently wedged in `in_flight`
    send_ping(
        &alice,
        "origin",
        DEFAULT_REF_NAMESPACE,
        SendPingRequest {
            to: vec!["alice@example.com".into()],
            branch: "main".into(),
            message: "after abort".into(),
        },
        &[],
    )
    .await
    .unwrap();

    mgr.poll_repos_now(&[repo], &cfg, false).await;
    let snap = mgr.snapshot().await;
    assert_eq!(snap.inbox.len(), 1, "repo polling must not remain wedged");
}

#[tokio::test]
async fn in03_self_ping_done_suppresses_toast() {
    let tmp = TempDir::new().unwrap();
    let bare = tmp.path().join("remote.git");
    let alice = tmp.path().join("alice");
    std::fs::create_dir_all(&bare).unwrap();
    git(&bare, &["init", "--bare", "-b", "main"]);
    git(tmp.path(), &["clone", bare.to_str().unwrap(), "alice"]);
    git(&alice, &["config", "user.name", "Alice"]);
    git(&alice, &["config", "user.email", "alice@example.com"]);
    std::fs::write(alice.join("a.txt"), "1").unwrap();
    git(&alice, &["add", "."]);
    git(&alice, &["commit", "-m", "init"]);
    git(&alice, &["push", "-u", "origin", "main"]);

    let ping = send_ping(
        &alice,
        "origin",
        DEFAULT_REF_NAMESPACE,
        SendPingRequest {
            to: vec!["alice@example.com".into()],
            branch: "main".into(),
            message: "self ping".into(),
        },
        &[],
    )
    .await
    .unwrap();

    publish_ack(
        &alice,
        "origin",
        DEFAULT_REF_NAMESPACE,
        AckRequest {
            ping_id: ping.id.clone(),
            status: AckStatus::Done,
            reply: Some("self done".into()),
        },
        &[],
        None,
    )
    .await
    .unwrap();

    let toast = Arc::new(RecordingToast::default());
    let mgr = Arc::new(NotificationManager::with_deps(
        tmp.path().join("notified.json"),
        toast.clone(),
    ));
    mgr.set_focus(false, false).await;
    let cfg = ScannerConfig::default();
    let repo = RepoInfo {
        name: "alice".into(),
        path: alice.to_string_lossy().to_string(),
        is_worktree: false,
        main_repo_path: None,
    };
    mgr.poll_repos_now(&[repo], &cfg, false).await;
    let events = toast.events.lock().unwrap();
    assert!(
        !events.iter().any(|e| e.title.starts_with("Done ·")),
        "self-ping Done must not emit toast to self: {events:?}"
    );
}
