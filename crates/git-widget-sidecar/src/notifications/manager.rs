//! Global low-overhead background notification poller with Semaphore(4), single-flight, and backoff.

use super::{
    snapshot::{build_snapshot, NotificationsSnapshot, RepoCacheEntry},
    toast::{NotifiedStore, ToastDispatcher, WindowsToastDispatcher},
};
use git_widget_core::{
    notifications::{
        fetch_notification_refs, get_repo_user_email, has_any_remote, now_unix_secs,
        read_local_notifications, resolve_notification_remote, run_ttl_gc,
        DEFAULT_POLL_TIMEOUT_SECS,
    },
    scanner::{scan_repositories, RepoInfo, ScannerConfig},
};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::sync::{Mutex, RwLock, Semaphore};

const MAX_CONCURRENT_FETCHES: usize = 4;
const ACTIVE_POLL_INTERVAL_SECS: u64 = 45;
const BACKGROUND_POLL_INTERVAL_SECS: u64 = 240;
const BACKOFF_STEPS_SECS: [i64; 3] = [300, 900, 3600]; // 5m -> 15m -> 60m

#[derive(Debug, Default)]
pub struct BackoffTracker {
    entries: HashMap<String, (usize, i64)>,
}

impl BackoffTracker {
    pub fn is_due(&self, repo_path: &str, now: i64) -> bool {
        self.entries
            .get(repo_path)
            .map(|(_, next_due)| now >= *next_due)
            .unwrap_or(true)
    }

    pub fn record_failure(&mut self, repo_path: &str, now: i64) {
        let count = self.entries.get(repo_path).map(|(c, _)| *c).unwrap_or(0);
        let delay = BACKOFF_STEPS_SECS[count.min(BACKOFF_STEPS_SECS.len() - 1)];
        self.entries.insert(repo_path.to_string(), (count + 1, now + delay));
    }

    pub fn record_success(&mut self, repo_path: &str) {
        self.entries.remove(repo_path);
    }
}

#[derive(Debug, Default)]
struct FocusState {
    focused: bool,
    is_mobile: bool,
}

pub struct NotificationManager {
    semaphore: Arc<Semaphore>,
    in_flight: Mutex<HashSet<String>>,
    backoff: Mutex<BackoffTracker>,
    focus: RwLock<FocusState>,
    active_repo: RwLock<Option<String>>,
    repo_cache: RwLock<HashMap<String, RepoCacheEntry>>,
    snapshot: RwLock<NotificationsSnapshot>,
    notified: Mutex<NotifiedStore>,
    toast: Arc<dyn ToastDispatcher>,
}

impl NotificationManager {
    pub fn new() -> Self {
        Self::with_deps(NotifiedStore::default_path(), Arc::new(WindowsToastDispatcher))
    }

    pub fn with_deps(store_path: PathBuf, toast: Arc<dyn ToastDispatcher>) -> Self {
        Self {
            semaphore: Arc::new(Semaphore::new(MAX_CONCURRENT_FETCHES)),
            in_flight: Mutex::new(HashSet::new()),
            backoff: Mutex::new(BackoffTracker::default()),
            focus: RwLock::new(FocusState::default()),
            active_repo: RwLock::new(None),
            repo_cache: RwLock::new(HashMap::new()),
            snapshot: RwLock::new(NotificationsSnapshot::default()),
            notified: Mutex::new(NotifiedStore::load_from(store_path)),
            toast,
        }
    }

    pub async fn set_focus(&self, focused: bool, is_mobile: bool) {
        let mut g = self.focus.write().await;
        g.focused = focused;
        g.is_mobile = is_mobile;
    }

    pub async fn set_active_repo(&self, repo_path: Option<String>) {
        *self.active_repo.write().await = repo_path;
    }

    pub async fn snapshot(&self) -> NotificationsSnapshot {
        self.snapshot.read().await.clone()
    }

    /// Polls a single repository respecting single-flight and optional backoff.
    pub async fn poll_single_repo(
        &self,
        repo: &RepoInfo,
        cfg: &ScannerConfig,
        respect_backoff: bool,
        run_gc: bool,
    ) {
        let key = repo.path.clone();
        let now = now_unix_secs();
        if respect_backoff && !self.backoff.lock().await.is_due(&key, now) {
            return;
        }
        {
            let mut flight = self.in_flight.lock().await;
            if !flight.insert(key.clone()) {
                return;
            }
        }
        let result = self.poll_repo_inner(repo, cfg, run_gc).await;
        self.in_flight.lock().await.remove(&key);
        if result {
            self.backoff.lock().await.record_success(&key);
        } else {
            self.backoff.lock().await.record_failure(&key, now);
        }
    }

    async fn poll_repo_inner(&self, repo: &RepoInfo, cfg: &ScannerConfig, run_gc: bool) -> bool {
        let path = Path::new(&repo.path);
        if !has_any_remote(path).await {
            return true;
        }
        let Some(remote) = resolve_notification_remote(path, None).await else {
            return true;
        };
        let _permit = match self.semaphore.acquire().await {
            Ok(p) => p,
            Err(_) => return false,
        };
        if fetch_notification_refs(path, &remote, &cfg.notification_ref_namespace, DEFAULT_POLL_TIMEOUT_SECS)
            .await
            .is_err()
        {
            return false;
        }
        if run_gc {
            let _ = run_ttl_gc(path, &remote, &cfg.notification_ref_namespace, now_unix_secs()).await;
        }
        let local = read_local_notifications(path, &cfg.notification_ref_namespace)
            .await
            .unwrap_or_default();
        let user_email = get_repo_user_email(path).await;
        self.repo_cache.write().await.insert(
            repo.path.clone(),
            RepoCacheEntry {
                repo_name: repo.name.clone(),
                user_email,
                pings: local.pings,
                acks: local.acks,
            },
        );
        true
    }

    /// Polls a batch of repos with `Semaphore(4)` concurrency and rebuilds aggregated snapshot + toasts.
    pub async fn poll_repos_now(&self, repos: &[RepoInfo], cfg: &ScannerConfig, run_gc: bool) {
        let mut handles = Vec::new();
        for repo in repos {
            let r = repo.clone();
            handles.push(async move {
                self.poll_single_repo(&r, cfg, true, run_gc).await;
            });
        }
        for fut in handles {
            fut.await;
        }
        self.rebuild_snapshot_and_notify(cfg).await;
    }

    /// Refreshes local cache for one repo after send/ack/delete without network fetch.
    pub async fn refresh_repo_local(&self, repo_path: &str, repo_name: &str, cfg: &ScannerConfig) {
        let path = Path::new(repo_path);
        let local = read_local_notifications(path, &cfg.notification_ref_namespace)
            .await
            .unwrap_or_default();
        let user_email = get_repo_user_email(path).await;
        self.repo_cache.write().await.insert(
            repo_path.to_string(),
            RepoCacheEntry {
                repo_name: repo_name.to_string(),
                user_email,
                pings: local.pings,
                acks: local.acks,
            },
        );
        self.rebuild_snapshot_and_notify(cfg).await;
    }

    async fn rebuild_snapshot_and_notify(&self, cfg: &ScannerConfig) {
        let cache = self.repo_cache.read().await.clone();
        let focus = self.focus.read().await;
        let can_toast = !focus.focused && !focus.is_mobile;
        drop(focus);

        let (snap, toasts) = {
            let mut store = self.notified.lock().await;
            build_snapshot(&cache, cfg, can_toast, &mut store)
        };
        for ev in toasts {
            self.toast.send(ev);
        }
        *self.snapshot.write().await = snap;
    }

    /// Spawns background Tokio loops: initial startup scan + 45s active repo + 240s background repos with TTL GC.
    pub fn spawn_background_poller(self: Arc<Self>, config: Arc<RwLock<ScannerConfig>>) {
        let mgr_bg = Arc::clone(&self);
        let cfg_bg = Arc::clone(&config);
        tokio::spawn(async move {
            let mut first = true;
            loop {
                let cfg = cfg_bg.read().await.clone();
                if cfg.notifications_enabled {
                    let roots: Vec<PathBuf> = cfg.roots.iter().map(PathBuf::from).collect();
                    let max_depth = cfg.max_depth;
                    if let Ok(Ok(repos)) =
                        tokio::task::spawn_blocking(move || scan_repositories(&roots, max_depth)).await
                    {
                        mgr_bg.poll_repos_now(&repos, &cfg, !first).await;
                    }
                }
                first = false;
                tokio::time::sleep(Duration::from_secs(BACKGROUND_POLL_INTERVAL_SECS)).await;
            }
        });

        let mgr_act = self;
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(ACTIVE_POLL_INTERVAL_SECS)).await;
                let cfg = config.read().await.clone();
                if !cfg.notifications_enabled {
                    continue;
                }
                if let Some(active_path) = mgr_act.active_repo.read().await.clone() {
                    let name = Path::new(&active_path)
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| active_path.clone());
                    let repo = RepoInfo {
                        name,
                        path: active_path,
                        is_worktree: false,
                    };
                    mgr_act.poll_single_repo(&repo, &cfg, true, false).await;
                    mgr_act.rebuild_snapshot_and_notify(&cfg).await;
                }
            }
        });
    }
}
