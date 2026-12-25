# Changelog

All notable changes to **Antigravity Git Widget** will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.6.1] - 2026-12-25

### Fixed
- **Orphan Sidecar Prevention (`parent_watch`, `cli`, `main`, `self_update`, `t3-loader.cjs`)**:
  - Added a 0%-CPU Win32 parent-PID watchdog (`WaitForSingleObject(INFINITE)` with PID-reuse creation-time validation) so `git-widget-sidecar.exe` exits automatically when Antigravity (`language_server.exe`) or T3 Code restarts or terminates unexpectedly.
  - Propagated `--watch-parent <pid>` across `t3-loader.cjs`, `AppState`, and `--self-update` relaunches, with fallback to `t3-sidecar-<pid>.port` and immediate parent PID under `ANTIGRAVITY_SIDECAR_WEB_PORT` while preserving standalone `--serve` usage.
  - Replaced `eprintln!` with non-panicking raw `stderr` writes in the watchdog exit path so a closed host `stderr` pipe (`BrokenPipe`) never unwinds the watchdog thread before `process::exit(0)`.
- **Git Subprocess Tree Cleanup (`git-widget-core::win_job`, `git_cli`, `notifications::git_exec`)**:
  - Attached every spawned `git` process on Windows to a `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` Win32 Job Object (`ChildJobGuard`) so timeouts and cancellations terminate the entire descendant tree (`mingw64\bin\git.exe`, `ssh.exe`, `conhost.exe`) instead of only the outer `cmd\git.exe` wrapper.
- **Notification Polling Concurrency & Worktree Deduplication (`NotificationManager`)**:
  - Lowered `MAX_CONCURRENT_FETCHES` from `4` to `2`, added a `5s` startup grace delay, moved `resolve_notification_remote` inside the semaphore permit, and bounded `JoinSet` task fan-out to `MAX_CONCURRENT_FETCHES`.
  - Deduplicated linked worktrees per main repository (`dedupe_poll_repos`, preferring the main repository entry) and added a 0ms `.git/config` remote pre-check (`has_config_remote_fast`) to skip local-only repositories without spawning `git remote`.

## [0.6.0] - 2026-12-17

### Added
- **Full Git Worktree Support (`git-widget-core::worktrees`, `worktree_routes`, `WorktreeRow`, `useWorktrees`, `BranchPanel`)**:
  - Added `/api/worktrees` endpoints (`GET /api/worktrees`, `POST /api/worktrees/add`, `POST /api/worktrees/remove`, `POST /api/worktrees/prune`) and `git worktree list --porcelain` parsing with per-worktree dirty counts, merge status (`git merge-base --is-ancestor`), lock/prunable metadata, and AI worker directory detection (`../_worktrees/<repo>-<branch>`).
  - Added `WorktreeRow` selector & inline management bar in `BranchPanel` to switch between `root` and linked worktrees, create new worktrees (`+`, with base branch selection and path preview), remove linked worktrees (with `Force` and `Delete branch` options), prune stale entries, and open worktree folders.
  - Filtered standalone worktree folders out of the top repository picker (`repoOptions`) while keeping `main_repo_path` binding so switching worktrees stays inside the parent repository context.
- **Branch & Worktree Last-Commit Dates (`status`, `Picker`, `BranchPanel`, `WorktreeRow`)**:
  - Added right-aligned `dd.mm` last-commit date metadata (`%(committerdate:format:%d.%m)`) across local branches, remote branches (`remote_branch_dates`), merge targets, and worktree picker options.
- **One-Click Widget Reload (`HeaderBar`, `App`)**:
  - Converted the `HeaderBar` refresh button (`↻`) into a full widget reload that re-initializes app state while preserving the active repository/worktree focus (`sessionStorage`).

### Fixed
- **Post-Merge UI Busy Hang & Slow PR Timeouts (`github_prs`, `useRepoData`, `useIntegrationFlow`, `utils/http`)**:
  - Added `Aborted`/`AbortController` request timeouts in `request()` (`45s` default) and strict timeouts in `github_prs` (`5s` curl connect, `8s` curl max-time, `10s` `curl`/`gh` process timeout with kill-on-timeout) so slow network calls never stall the UI.
  - Decoupled `loadSecondaryData` (graph, commits, PRs, diffs) into non-blocking background updates with `.catch(() => null)` fallbacks so primary `busy` state unlocks immediately after `getStatus`.
- **Cross-Worktree Merge Routing & Auto-Switch (`integrate`, `useIntegrationFlow`)**:
  - Routed cross-worktree merges targeting `developer`/`main` (whether already checked out in `root`/another worktree or unopened) cleanly to `main_repo_path` (`root`) when invoked from a linked worktree, preserving the linked worktree branch while keeping reverse merges local.
  - Automatically switched active UI worktree focus (`selectRepoKeepingMessages`) to `target_repo_path` on both conflict and clean cross-worktree integrations while keeping the operation notice visible.

## [0.5.2] - 2026-12-09

### Fixed
- **Local Repo Init, Unborn `HEAD` Branches & Live Discovery (`status`, `ops`, `useRepoData`, `BranchPanel`, `App`)**:
  - Added automatic repository list rescanning (`refreshRepos` on window focus and 15s background polling even when no repository is selected, plus a `HeaderBar` Refresh action) and immediate `addAdHocRepo` registration on `onInitRepo` so newly initialized repositories appear without restarting the widget.
  - Included named `unborn HEAD` branches (e.g. freshly initialized repositories with no commits yet) in `list_branches` and `BranchPanel` instead of returning an empty branch list.
- **GitHub Repository Creation & Initial Publish (`github`, `ops`)**:
  - Added an `unborn HEAD` guard in `publish_branch` and extracted `bind_remote_and_publish` in `create_github_repo` so that when a GitHub repository is created and `origin` is bound, an `unborn HEAD` or failed initial `push` returns an actionable status message instead of failing the entire creation flow.
- **Merge Conflict Inline Errors, Batch Staging & Stale `index.lock` (`conflict`, `git_cli`, `ConflictBanner`, `useIntegrationFlow`)**:
  - Surfaced conflict resolution and merge-completion errors inline inside `ConflictBanner`, batched merge conflict staging, and added stale `index.lock` handling in `git_cli` to prevent spurious index write failures during merge completion.

## [0.5.1] - 2026-12-07

### Added
- **In-Widget Conflict Resolution & Merge Completion (`git-widget-core::conflict`, `ConflictBanner`)**:
  - Added per-file conflict-marker inspection (`conflict_states` in `/api/status`), `Mark Resolved` (`POST /api/git/resolve-conflict`, verifying `<<<<<<<` / `=======` / `>>>>>>>` markers are removed before `git add`), and `Complete Merge` (`POST /api/git/continue-merge`, auto-staging marker-free conflicted files and finalizing `MERGE_HEAD`, `CHERRY_PICK_HEAD`, or `SQUASH_MSG` via `git commit --no-edit`).
  - Added `conflicts` and `conflict_states` to `useRepoData` status signatures, with faster 2.5s polling and window-focus refreshes while conflicts are active so AI or manual edits reflect immediately in the widget.

### Fixed
- **Active-Conflict Guards & Git Index Integrity (`safety`, `integrate`, `ops`, `BranchPanel`)**:
  - Blocked `StashAndPop`, `stash_save`, `checkout_branch`, `merge_branch`, and re-integration whenever `MERGING`, `REBASING`, `CHERRY_PICK_HEAD`, `SQUASH_MSG`, or unmerged index entries are present — preventing destructive `git stash push -u` flows that fail with `error: could not write index` or silently wipe `MERGE_HEAD`.
  - Fixed `finalize_auto_stash` to propagate `stash pop` conflicts instead of masking them as `success: true`, cleaned up `CHERRY_PICK_HEAD` and `SQUASH_MSG` in `abort_merge`, and locked branch switching/integration controls in `BranchPanel` during active conflicts.
- **Stale Error Banner Cleanup (`NoticeFooter`, `useIntegrationFlow`)**:
  - Added an explicit dismiss (`✕`) button to error banners in `NoticeFooter` and automatically cleared stale conflict notices/errors in `useIntegrationFlow` once conflict or merge state clears.

## [0.5.0] - 2026-12-06

### Added
- **Team Branch Notifications & Handoff (Phase 13)**:
  - **Hosting-Independent Git Notification Protocol (`git-widget-core::notifications`)**: Stores pings (`refs/git-widget/pings/<ulid>`) and recipient acknowledgements (`refs/git-widget/acks/<ulid>/<user_hash>`) as orphan commit-tree refs without polluting `git branch` or the commit graph, with automatic fallback from `refs/git-widget` to `refs/notes/git-widget`, ULID + RFC3339 timestamps, and 14d/30d TTL garbage collection.
  - **Background Multi-Repo Poller & Windows Toasts (`git-widget-sidecar::notifications`)**: Polls discovered repositories in parallel (`Semaphore(4)` + `JoinSet`) via Protocol v2 `git ls-remote`, fetches refs only when SHA changes, applies exponential backoff (`5m → 15m → 60m`) per failing repository, persists seen notification IDs (`notified_ids.json`), and sends native Windows Toast notifications (with focus/Mobile Web suppression and strict XML escaping).
  - **Push Split-Button & Notify Modal (`PushSplitButton`, `NotifyModal`)**: Compacted Push actions into a single split button (`Push` / `Publish Branch` + chevron menu with `Push & Notify...` and `Notify team...`), contributor email suggestions from `git log`, multi-recipient chips, optional note, and opt-in `Publish & push before notifying` toggle.
  - **Notifications Popover (`NotificationsModal`)**: Floating header bell popover (`Inbox` / `Sent`) with unread count badge, OS-locale timestamps, 1-click `Fetch & Checkout` (preferring `origin`, switching back to `Git Flow`, and chaining into `DirtyModal` when working tree has uncommitted changes), `Mark Seen`, `Send Done` with optional comment, and 2-step `Delete` confirmation for sent pings.
  - **Header Cleanup & Notification Settings (`HeaderBar`, `SettingsModal`)**: Removed redundant status summary line from `HeaderBar` and added configurable notification ref namespace, polling interval, and alias emails in Settings.

### Security & Fixed
- **Audit Hardening & Input Validation**: Redacted embedded HTTPS credentials from git failure errors (`T-13-05`), blocked UNC/empty/out-of-roots repository paths (`T-13-08`), enforced strict ref-count/blob limits and ULID/email-hash integrity checks (`T-13-07`, `T-13-09`), fail-closed `404` on missing notification delete (`T-13-04`), sanitized Windows Toast XML control characters and lengths (`WR-05`), and preserved alias-matched recipient identity during acknowledgements (`CR-03`).
- **Lifecycle & Polling Fixes**: Added atomic RAII `InFlightGuard` (`CR-04`), instant config reload propagation (`WR-03`), separate desktop focus vs mobile heartbeats (`WR-06`), self-ping `Done` toast suppression (`IN-03`), opaque accessible popovers with Escape/backdrop dismissal, and explicit error surfacing across notifications hooks.

## [0.4.0] - 2026-11-27

### Added
- **Multi-Remote Focus & Upstream Switching (Phase 13)**:
  - **Atomic Remote Switching (`POST /api/git/switch-remote`)**: Switching remotes in `HeaderBar` fetches the selected remote and updates `.git/config` tracking via `git branch --set-upstream-to=<remote>/<branch>` when `<remote>/<branch>` exists and `HEAD` is not detached, while preserving existing `.git/config` upstreams when the branch is not yet published on the target remote.
  - **Per-Repo Persistence & Stale-Response Guards (`remoteFocus`, `useRepoData`)**: Persists the active remote per normalized repository path in `localStorage` (`savedRemote -> upstream prefix -> origin -> remotes[0]`), safely handles `/` in remote names (e.g. `team/fork` vs `team`), and protects all status, graph, PR, and sync updates with `activeRepoRef`, `activeRemoteRef`, and monotonic request sequence checks.
  - **Remote-Scoped Status, Graph, PRs, Push Preview & Sync**: Scopes `/api/status`, `/api/graph`, `/api/prs`, `/api/git/preview-push`, `scan_integration_sync`, `pull_both_branches`, and `checkout` strictly to the selected remote without silent fallback to `origin`; hides `PrPanel` and the `HeaderBar` GitHub `↗` link on non-GitHub remotes, shows `Publish Branch` when unpublished on the focused remote, and hides `Create on GitHub` in `RemoteModal` when remotes already exist.
  - **Divergence & Offline Resilience**: Displays a compact amber `Diverged ↑A ↓B` badge in `BranchPanel` when `ahead > 0 && behind > 0`, and surfaces non-blocking `fetch_warning` notices with a `Retry` button and 10s auto-dismiss in `NoticeFooter` without reverting remote focus.

### Fixed
- **T3 Code Update Auto-Repatch (`t3-loader.cjs`, `t3_watch`)**: Intercepts T3 Code's `before-quit-for-update` and pending-update exit events to spawn a detached `--ensure-t3-patched --watch-update` watcher that automatically repatches `resources/app.asar` when replaced by `t3code-updater` (never killing T3 Code; sends one Windows restart toast and waits for unlock if T3 Code re-locks `app.asar` first).
- **Windows Task Scheduler (`t3_scheduler`)**: Scoped `New-ScheduledTaskTrigger -AtLogOn` to `-User $env:USERNAME` so non-admin registration succeeds without falling back to `schtasks`, preserving the logon trigger, battery-execution flags (`AllowStartIfOnBatteries`, `DontStopIfGoingOnBatteries`), and hidden execution limit.
- **ASAR Backup & Startup Checks (`t3_asar`, `main`, `self_update`)**: Always refreshes `app.asar.bak` when patching an unpatched `app.asar` after a T3 Code update, runs a non-blocking `ensure_t3_patched` check on sidecar startup, and refreshes the scheduled task during `--self-update`.

## [0.3.1] - 2026-11-25

### Fixed
- **Commit Graph (`get_commit_graph`)**: Replaced `git log --all` with `--branches --remotes --tags HEAD` when `All` mode is active so tool-internal ref namespaces such as T3 Code's `refs/t3/orchestration-v2/checkpoints/*` no longer appear as commits or `T3` author chips in the graph.
- **Update Modal & Release Notes**: Added structured Markdown formatting (`ReleaseNotesView`) for release notes in `UpdateModal`, and updated `.github/workflows/release.yml` to publish the matching version section from `CHANGELOG.md` as GitHub Release notes.

## [0.3.0] - 2026-11-25

### Added
- **Repository Cloning (Phase 12)**:
  - **Clone button & Modal (`CloneModal`)**: Clone any HTTPS or SSH repository directly from the widget header with URL validation, automatic folder name extraction, optional shallow clone (`--depth 1`), and persistent default parent directory (`last_clone_dir`).
  - **Native Windows Folder Picker**: Non-flickering Win32 `IFileOpenDialog` picker with layered invisible owner window and smooth host focus restoration.
  - **Real-time Clone Progress (`CloneProgress`)**: Live NDJSON streaming of `git clone --progress` percentage, phase status, collapsible git log, single-flight conflict guard (`409`), strict inactivity/total timeouts, and idempotent cancellation with `taskkill` process-tree cleanup.
  - **Host-Aware Post-Clone Actions**:
    - **All hosts**: `Open in Explorer`, `Copy Path`, and persistent `adHocRepos` tracking in the repository selector (without overriding host-driven repository switching).
    - **T3 Code (Desktop & Mobile Web)**: `Add to T3 Code` button using `/api/projects/mutate` (`project.create`) with Desktop `desktopBridge` bearer/CORS support and clipboard fallback on conflict/error.

### Fixed
- Eliminated Windows folder picker focus flicker and Antigravity host window flash on folder confirmation.
- Standardized all Clone UI strings, tooltips, and T3 Code toast notifications to English.
- Fixed T3 Code Desktop `t3code://app` CORS handling (`credentials: 'omit'` with `Authorization: Bearer`) when creating projects.
- Prevented unintended automatic repository switching in `App.tsx` / `t3-project-bridge.js` on clone completion so the host shell remains the single source of truth.

## [0.2.0] - 2026-11-20

### Added
- **T3 Code Integration**: Non-invasive `boot.cjs` ASAR hook, `/git-widget/*` HTTP proxy for Desktop and Tailscale Mobile Web, resizable docked drawer (`t3-ui-bridge.js`), and Task Scheduler auto-repatcher (`--ensure-t3-patched`).
- **In-App Self-Updater**: Automatic GitHub `releases/latest` check (6h TTL + manual refresh), `Update vX.Y.Z` header badge with release notes, `SHA256SUMS.txt` verification, and 1-click multi-host binary update without closing T3 Code or modifying `app.asar`.
- **GitHub OAuth Device Flow**: Sign in to GitHub directly from the widget to list/create Pull Requests and push private/public repositories.

## [0.1.0] - 2026-11-10

### Added
- Initial release for Antigravity 2.0 (`AUX_PANE`): VS Code-style `Staged Changes` / `Changes`, interactive SVG commit graph, per-hunk diff review, `💬 AI` chat integration, 1-click directional merge with dirty-tree stash protection, and `Create on GitHub`.
