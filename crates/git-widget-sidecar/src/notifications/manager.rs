//! Global low-overhead background notification poller with Semaphore(4), single-flight, and backoff.

use super::{
    snapshot::{build_snapshot, NotificationsSnapshot, RepoCacheEntry},
    toast::{NotifiedStore, ToastDispatcher, WindowsToastDispatcher},
};
use git_widget_core::{
    notifications::{
        fetch_notification_refs, get_repo_user_email, now_unix_secs, read_local_notifications,
        resolve_notification_remote, run_ttl_gc, DEFAULT_POLL_TIMEOUT_SECS,
    },
    scanner::{scan_repositories, RepoInfo, ScannerConfig},
};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{Arc, Mutex as StdMutex},
    time::Duration,
};
use tokio::sync::{Mutex, RwLock, Semaphore};

const MAX_CONCURRENT_FETCHES: usize = 2;
const STARTUP_POLL_DELAY_SECS: u64 = 5;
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
    desktop_focused: bool,
    desktop_seen: bool,
}

struct InFlightGuard<'a> {
    set: &'a StdMutex<HashSet<String>>,
    key: String,
}

impl Drop for InFlightGuard<'_> {
    fn drop(&mut self) {
        if let Ok(mut g) = self.set.lock() {
            g.remove(&self.key);
        }
    }
}

pub struct NotificationManager {
    semaphore: Arc<Semaphore>,
    in_flight: StdMutex<HashSet<String>>,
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
            in_flight: StdMutex::new(HashSet::new()),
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
        if is_mobile {
            return;
        }
        let mut g = self.focus.write().await;
        g.desktop_focused = focused;
        g.desktop_seen = true;
    }

    pub async fn on_config_changed(&self, cfg: &ScannerConfig, clear_cache: bool) {
        if clear_cache {
            self.repo_cache.write().await.clear();
            *self.backoff.lock().await = BackoffTracker::default();
        }
        self.rebuild_snapshot_and_notify(cfg).await;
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
            let Ok(mut flight) = self.in_flight.lock() else {
                return;
            };
            if !flight.insert(key.clone()) {
                return;
            }
        }
        let _guard = InFlightGuard {
            set: &self.in_flight,
            key: key.clone(),
        };
        let result = self.poll_repo_inner(repo, cfg, run_gc).await;
        drop(_guard);
        if result {
            self.backoff.lock().await.record_success(&key);
        } else {
            self.backoff.lock().await.record_failure(&key, now);
        }
    }

    async fn poll_repo_inner(&self, repo: &RepoInfo, cfg: &ScannerConfig, run_gc: bool) -> bool {
        let path = Path::new(&repo.path);
        if !has_config_remote_fast(path) {
            return true;
        }
        let _permit = match self.semaphore.acquire().await {
            Ok(p) => p,
            Err(_) => return false,
        };
        let Some(remote) = resolve_notification_remote(path, None).await else {
            return true;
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

    /// Polls a batch of repos with bounded concurrency (`MAX_CONCURRENT_FETCHES = 2`),
    /// deduplicating linked worktrees first, and rebuilds aggregated snapshot + toasts.
    pub async fn poll_repos_now(
        self: &Arc<Self>,
        repos: &[RepoInfo],
        cfg: &ScannerConfig,
        run_gc: bool,
    ) {
        let deduped = dedupe_poll_repos(repos);
        let mut join_set = tokio::task::JoinSet::new();
        for repo in deduped {
            while join_set.len() >= MAX_CONCURRENT_FETCHES {
                let _ = join_set.join_next().await;
            }
            let mgr = Arc::clone(self);
            let cfg_clone = cfg.clone();
            join_set.spawn(async move {
                mgr.poll_single_repo(&repo, &cfg_clone, true, run_gc).await;
            });
        }
        while join_set.join_next().await.is_some() {}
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
        let can_toast = focus.desktop_seen && !focus.desktop_focused;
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

    /// Spawns background Tokio loops: grace delay + 45s active repo + 240s background repos with TTL GC.
    pub fn spawn_background_poller(self: Arc<Self>, config: Arc<RwLock<ScannerConfig>>) {
        let mgr_bg = Arc::clone(&self);
        let cfg_bg = Arc::clone(&config);
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(STARTUP_POLL_DELAY_SECS)).await;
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
                        main_repo_path: None,
                    };
                    mgr_act.poll_single_repo(&repo, &cfg, true, false).await;
                    mgr_act.rebuild_snapshot_and_notify(&cfg).await;
                }
            }
        });
    }
}

fn normalize_repo_key(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches(['\\', '/']);
    #[cfg(windows)]
    {
        trimmed.replace('/', "\\").to_ascii_lowercase()
    }
    #[cfg(not(windows))]
    {
        trimmed.to_string()
    }
}

/// Deduplicates linked worktrees sharing the same main repository so each repository
/// is fetched at most once per poll cycle. Prefers the non-worktree main repo entry.
pub fn dedupe_poll_repos(repos: &[RepoInfo]) -> Vec<RepoInfo> {
    let mut index_by_key: HashMap<String, usize> = HashMap::new();
    let mut out: Vec<RepoInfo> = Vec::new();
    for repo in repos {
        let raw_key = if repo.is_worktree {
            repo.main_repo_path.as_deref().unwrap_or(&repo.path)
        } else {
            &repo.path
        };
        let key = normalize_repo_key(raw_key);
        if let Some(&idx) = index_by_key.get(&key) {
            // Prefer the non-worktree main repository entry over a linked worktree.
            if out[idx].is_worktree && !repo.is_worktree {
                out[idx] = repo.clone();
            }
        } else {
            index_by_key.insert(key, out.len());
            out.push(repo.clone());
        }
    }
    out
}

/// Fast local check (0ms, no git.exe spawn) for whether `.git/config` declares any remote
/// or `[include]` section. Returns `true` when uncertain (e.g. worktree `.git` file).
pub fn has_config_remote_fast(repo_path: &Path) -> bool {
    let dot_git = repo_path.join(".git");
    if !dot_git.is_dir() {
        return true;
    }
    let Ok(cfg_text) = std::fs::read_to_string(dot_git.join("config")) else {
        return true;
    };
    cfg_text.lines().any(|line| {
        let t = line.trim_start().to_ascii_lowercase();
        t.starts_with("[remote \"") || t.starts_with("[include")
    })
}

#[cfg(test)]
mod tests {
    use super::{dedupe_poll_repos, has_config_remote_fast};
    use git_widget_core::scanner::RepoInfo;
    use std::process::Command;

    #[test]
    fn dedupes_worktrees_preferring_main_repo() {
        let repos = vec![
            RepoInfo {
                name: "app-wt-a".into(),
                path: r"C:\Projects\app-wt-a".into(),
                is_worktree: true,
                main_repo_path: Some(r"C:\Projects\app".into()),
            },
            RepoInfo {
                name: "app".into(),
                path: r"C:\Projects\app".into(),
                is_worktree: false,
                main_repo_path: None,
            },
            RepoInfo {
                name: "app-wt-b".into(),
                path: r"c:\projects\app-wt-b".into(),
                is_worktree: true,
                main_repo_path: Some(r"c:\projects\app".into()),
            },
            RepoInfo {
                name: "solo-wt".into(),
                path: r"C:\Projects\solo-wt".into(),
                is_worktree: true,
                main_repo_path: Some(r"C:\Other\solo".into()),
            },
        ];

        let deduped = dedupe_poll_repos(&repos);
        assert_eq!(deduped.len(), 2);
        assert_eq!(deduped[0].path, r"C:\Projects\app");
        assert!(!deduped[0].is_worktree);
        assert_eq!(deduped[1].path, r"C:\Projects\solo-wt");
    }

    #[test]
    fn fast_remote_check_skips_repos_without_remotes() {
        let tmp = tempfile::tempdir().unwrap();
        let status = Command::new("git")
            .args(["-C", tmp.path().to_str().unwrap(), "init", "-b", "main"])
            .output()
            .unwrap();
        assert!(status.status.success());
        assert!(!has_config_remote_fast(tmp.path()));

        let status = Command::new("git")
            .args([
                "-C",
                tmp.path().to_str().unwrap(),
                "remote",
                "add",
                "origin",
                "https://example.com/repo.git",
            ])
            .output()
            .unwrap();
        assert!(status.status.success());
        assert!(has_config_remote_fast(tmp.path()));
    }
}
