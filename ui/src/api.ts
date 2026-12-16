import type {
  ActionPreview,
  CloneStatusResponse,
  CommitDetails,
  CommitInfo,
  ConflictChatResponse,
  DiffFile,
  DirtyStrategy,
  DualBranchSync,
  GithubDeviceFlowStart,
  GithubDevicePollRes,
  GraphResponse,
  GuardedOpKind,
  GuardedOpOutcome,
  IntegrationMode,
  OpResult,
  PickFolderResponse,
  PrListResponse,
  RepoStatus,
  ReposResponse,
  ScannerConfig,
  StartCloneRequest,
  StashEntry,
  SwitchRemoteResponse,
  UpdateCheckResponse,
  UpdateStatusResponse,
  WorktreeListResponse,
  WorktreeOpResult,
} from './types';
import { ApiError, CONVERSATION_ID, request } from './utils/http';

export { ApiError, CONVERSATION_ID };

const remoteParam = (remote?: string) => (remote ? `&remote=${encodeURIComponent(remote)}` : '');

export const api = {
  checkUpdate: (force = false) =>
    request<UpdateCheckResponse>(`./api/update/check${force ? '?force=true' : ''}`),
  getUpdateStatus: () => request<UpdateStatusResponse>('./api/update/status'),
  installUpdate: () =>
    request<UpdateStatusResponse>('./api/update/install', {
      method: 'POST',
      body: '{}',
      timeoutMs: 180_000,
    }),
  getRepos: () => request<ReposResponse>('./api/repos'),
  saveConfig: (config: ScannerConfig) =>
    request<ReposResponse>('./api/config', { method: 'POST', body: JSON.stringify(config) }),
  saveIntegrationMode: (mode: IntegrationMode) =>
    request<{ mode: IntegrationMode }>('./api/config/integration-mode', {
      method: 'POST',
      body: JSON.stringify({ mode }),
    }),
  resolveWorkspace: (workspaceUris: string[]) =>
    request<{ matched_path: string | null }>('./api/resolve-workspace', {
      method: 'POST',
      body: JSON.stringify({ workspace_uris: workspaceUris }),
    }),
  getStatus: (repo: string, remote?: string) =>
    request<RepoStatus>(`./api/status?repo=${encodeURIComponent(repo)}${remoteParam(remote)}`),
  switchRemote: (repo: string, remote: string) =>
    request<SwitchRemoteResponse>('./api/git/switch-remote', {
      method: 'POST',
      body: JSON.stringify({ repo, remote }),
    }),
  runGuarded: (
    repo: string,
    kind: GuardedOpKind,
    target: string | null,
    strategy: DirtyStrategy,
    remote?: string,
  ) =>
    request<GuardedOpOutcome>('./api/git/guarded', {
      method: 'POST',
      body: JSON.stringify({ repo, kind, target, strategy, remote }),
    }),
  fetchAll: (repo: string, remote?: string) =>
    request<OpResult>('./api/git/fetch', { method: 'POST', body: JSON.stringify({ repo, remote }) }),
  pull: (repo: string, remote?: string) =>
    request<OpResult>('./api/git/pull', { method: 'POST', body: JSON.stringify({ repo, remote }) }),
  push: (repo: string, remote?: string) =>
    request<OpResult>('./api/git/push', { method: 'POST', body: JSON.stringify({ repo, remote }) }),
  publish: (repo: string, remote?: string) =>
    request<OpResult>('./api/git/publish', { method: 'POST', body: JSON.stringify({ repo, remote }) }),
  addRemote: (repo: string, name: string, url: string) =>
    request<OpResult>('./api/git/add-remote', { method: 'POST', body: JSON.stringify({ repo, name, url }) }),
  createGithubRepo: (
    repo: string,
    payload: {
      name: string;
      description: string;
      private: boolean;
      use_ssh: boolean;
      token?: string;
    },
  ) =>
    request<OpResult>('./api/github/create-repo', {
      method: 'POST',
      body: JSON.stringify({ repo, ...payload }),
    }),
  startGithubOAuth: () =>
    request<GithubDeviceFlowStart>('./api/github/oauth/start', { method: 'POST', body: '{}' }),
  pollGithubOAuth: (deviceCode: string) =>
    request<GithubDevicePollRes>('./api/github/oauth/poll', {
      method: 'POST',
      body: JSON.stringify({ device_code: deviceCode }),
    }),
  logoutGithubOAuth: () =>
    request<{ ok: boolean }>('./api/github/oauth/logout', { method: 'POST', body: '{}' }),
  initRepo: (repo: string) =>
    request<OpResult>('./api/git/init-repo', { method: 'POST', body: JSON.stringify({ repo }) }),
  commitAll: (repo: string, message: string, amend = false) =>
    request<OpResult>('./api/git/commit', {
      method: 'POST',
      body: JSON.stringify({ repo, message, amend }),
    }),
  stashSave: (repo: string, message?: string) =>
    request<OpResult>('./api/git/stash-save', { method: 'POST', body: JSON.stringify({ repo, message }) }),
  stashPop: (repo: string) =>
    request<OpResult>('./api/git/stash-pop', { method: 'POST', body: JSON.stringify({ repo }) }),
  listStashes: (repo: string) =>
    request<StashEntry[]>(`./api/git/stashes?repo=${encodeURIComponent(repo)}`),
  stashApply: (repo: string, index: number) =>
    request<OpResult>('./api/git/stash-apply', { method: 'POST', body: JSON.stringify({ repo, index }) }),
  stashPopAt: (repo: string, index: number) =>
    request<OpResult>('./api/git/stash-pop-at', { method: 'POST', body: JSON.stringify({ repo, index }) }),
  stashDrop: (repo: string, index: number) =>
    request<OpResult>('./api/git/stash-drop', { method: 'POST', body: JSON.stringify({ repo, index }) }),
  createBranch: (repo: string, name: string) =>
    request<OpResult>('./api/git/branch-create', { method: 'POST', body: JSON.stringify({ repo, name }) }),
  deleteBranch: (repo: string, name: string, force = false) =>
    request<OpResult>('./api/git/branch-delete', {
      method: 'POST',
      body: JSON.stringify({ repo, name, force }),
    }),
  checkoutRemote: (repo: string, remoteBranch: string, remote?: string) =>
    request<OpResult>('./api/git/branch-checkout-remote', {
      method: 'POST',
      body: JSON.stringify({ repo, remote_branch: remoteBranch, remote }),
    }),
  undoCommit: (repo: string) =>
    request<OpResult>('./api/git/undo-commit', { method: 'POST', body: JSON.stringify({ repo }) }),
  cherryPick: (repo: string, hash: string) =>
    request<OpResult>('./api/git/cherry-pick', { method: 'POST', body: JSON.stringify({ repo, hash }) }),
  stageAll: (repo: string) =>
    request<OpResult>('./api/git/stage-all', { method: 'POST', body: JSON.stringify({ repo }) }),
  unstageAll: (repo: string) =>
    request<OpResult>('./api/git/unstage-all', { method: 'POST', body: JSON.stringify({ repo }) }),
  discardAll: (repo: string) =>
    request<OpResult>('./api/git/discard-all', { method: 'POST', body: JSON.stringify({ repo }) }),
  abortMerge: (repo: string) =>
    request<OpResult>('./api/git/abort-merge', { method: 'POST', body: JSON.stringify({ repo }) }),
  continueMerge: (repo: string) =>
    request<OpResult>('./api/git/continue-merge', { method: 'POST', body: JSON.stringify({ repo }) }),
  resolveConflict: (repo: string, file: string) =>
    request<OpResult>('./api/git/resolve-conflict', {
      method: 'POST',
      body: JSON.stringify({ repo, file }),
    }),
  clearIndexLock: (repo: string) =>
    request<OpResult>('./api/git/clear-index-lock', { method: 'POST', body: JSON.stringify({ repo }) }),
  abortRebase: (repo: string) =>
    request<OpResult>('./api/git/abort-rebase', { method: 'POST', body: JSON.stringify({ repo }) }),
  continueRebase: (repo: string) =>
    request<OpResult>('./api/git/continue-rebase', { method: 'POST', body: JSON.stringify({ repo }) }),
  scanSync: (
    repo: string,
    source: string,
    target: string,
    remote?: string,
    doFetch = true,
  ) =>
    request<DualBranchSync>('./api/git/scan-sync', {
      method: 'POST',
      body: JSON.stringify({ repo, source, target, remote, fetch: doFetch }),
    }),
  pullBoth: (repo: string, source: string, target: string, remote?: string) =>
    request<OpResult>('./api/git/pull-both', {
      method: 'POST',
      body: JSON.stringify({ repo, source, target, remote }),
    }),
  previewIntegrate: (
    repo: string,
    source: string,
    target: string,
    mode: IntegrationMode,
  ) =>
    request<ActionPreview>('./api/git/preview-integrate', {
      method: 'POST',
      body: JSON.stringify({ repo, source, target, mode }),
    }),
  integrate: (
    repo: string,
    source: string,
    target: string,
    mode: IntegrationMode,
    strategy: DirtyStrategy,
  ) =>
    request<GuardedOpOutcome>('./api/git/integrate', {
      method: 'POST',
      body: JSON.stringify({ repo, source, target, mode, strategy }),
    }),
  previewMerge: (repo: string, source: string) =>
    request<ActionPreview>('./api/git/preview-merge', { method: 'POST', body: JSON.stringify({ repo, source }) }),
  previewPush: (repo: string, remote?: string) =>
    request<ActionPreview>('./api/git/preview-push', { method: 'POST', body: JSON.stringify({ repo, remote }) }),
  sendConflictToChat: (repo: string, conversationId: string) =>
    request<ConflictChatResponse>('./api/git/send-conflict-to-chat', {
      method: 'POST',
      body: JSON.stringify({ repo, conversation_id: conversationId || null }),
    }),
  getCommits: (repo: string) =>
    request<CommitInfo[]>(`./api/commits?repo=${encodeURIComponent(repo)}`),
  getGraph: (repo: string, all = true, author?: string, remote?: string) =>
    request<GraphResponse>(
      `./api/graph?repo=${encodeURIComponent(repo)}&all=${all}${author ? `&author=${encodeURIComponent(author)}` : ''}${remoteParam(remote)}`,
    ),
  getCommitDetails: (repo: string, hash: string) =>
    request<CommitDetails>(
      `./api/commit-details?repo=${encodeURIComponent(repo)}&hash=${encodeURIComponent(hash)}`,
    ),
  getPrs: (repo: string, remote?: string) =>
    request<PrListResponse>(`./api/prs?repo=${encodeURIComponent(repo)}${remoteParam(remote)}`),
  suggestCommit: (repo: string, conversationId: string) =>
    request<ConflictChatResponse>('./api/ai/suggest-commit', {
      method: 'POST',
      body: JSON.stringify({ repo, conversation_id: conversationId || null }),
    }),
  getDiff: (repo: string, mode: 'working' | 'branch' | 'commit' = 'working', commit?: string) =>
    request<DiffFile[]>(
      `./api/diff?repo=${encodeURIComponent(repo)}&mode=${mode}${commit ? `&commit=${encodeURIComponent(commit)}` : ''}`,
    ),
  acceptHunk: (repo: string, file: string, hunkIndex: number) =>
    request<{ ok: boolean }>('./api/diff/accept-hunk', {
      method: 'POST',
      body: JSON.stringify({ repo, file, hunk_index: hunkIndex }),
    }),
  rejectHunk: (repo: string, file: string, hunkIndex: number) =>
    request<{ ok: boolean }>('./api/diff/reject-hunk', {
      method: 'POST',
      body: JSON.stringify({ repo, file, hunk_index: hunkIndex }),
    }),
  stageFile: (repo: string, file: string) =>
    request<{ ok: boolean }>('./api/diff/stage-file', { method: 'POST', body: JSON.stringify({ repo, file }) }),
  unstageFile: (repo: string, file: string) =>
    request<{ ok: boolean }>('./api/diff/unstage-file', { method: 'POST', body: JSON.stringify({ repo, file }) }),
  discardFile: (repo: string, file: string) =>
    request<{ ok: boolean }>('./api/diff/discard-file', { method: 'POST', body: JSON.stringify({ repo, file }) }),
  askAi: (repo: string, file: string, snippet: string, question: string, conversationId: string) =>
    request<ConflictChatResponse>('./api/diff/ask-ai', {
      method: 'POST',
      body: JSON.stringify({ repo, file, snippet, question, conversation_id: conversationId || null }),
    }),
  startClone: (payload: StartCloneRequest) =>
    request<CloneStatusResponse>('./api/clone', { method: 'POST', body: JSON.stringify(payload) }),
  getCloneStatus: () => request<CloneStatusResponse>('./api/clone/status'),
  cancelClone: () => request<CloneStatusResponse>('./api/clone/cancel', { method: 'POST', body: '{}' }),
  pickFolder: (initialDir?: string | null) =>
    request<PickFolderResponse>('./api/fs/pick-folder', {
      method: 'POST',
      body: JSON.stringify({ initial_dir: initialDir ?? null }),
    }),
  openExplorer: async (path: string): Promise<void> => {
    await request<{ ok: boolean }>('./api/fs/open-explorer', {
      method: 'POST',
      body: JSON.stringify({ path }),
    });
  },
  listWorktrees: (repo: string) =>
    request<WorktreeListResponse>(`./api/worktrees?repo=${encodeURIComponent(repo)}`),
  addWorktree: (repo: string, branch: string, baseBranch?: string) =>
    request<WorktreeOpResult>('./api/worktrees/add', {
      method: 'POST',
      body: JSON.stringify({ repo, branch, base_branch: baseBranch || undefined }),
    }),
  removeWorktree: (repo: string, worktreePath: string, force: boolean, deleteBranch: boolean) =>
    request<WorktreeOpResult>('./api/worktrees/remove', {
      method: 'POST',
      body: JSON.stringify({
        repo,
        worktree_path: worktreePath,
        force,
        delete_branch: deleteBranch,
      }),
    }),
  pruneWorktrees: (repo: string) =>
    request<WorktreeOpResult>('./api/worktrees/prune', {
      method: 'POST',
      body: JSON.stringify({ repo }),
    }),
};
