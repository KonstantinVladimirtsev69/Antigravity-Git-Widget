import { useCallback, useEffect, useRef, useState } from 'react';
import { CONVERSATION_ID, api } from './api';
import { BranchPanel } from './BranchPanel';
import { ChangesPanel } from './ChangesPanel';
import { AppModals } from './components/AppModals';
import { ConflictBanner } from './components/ConflictBanner';
import { FlowModals } from './components/FlowModals';
import { HeaderBar } from './components/HeaderBar';
import { NoticeFooter } from './components/NoticeFooter';
import { DiffReview } from './DiffReview';
import { GraphPanel } from './GraphPanel';
import { PrPanel } from './PrPanel';
import { StashPanel } from './StashPanel';
import { useAppUpdater } from './hooks/useAppUpdater';
import { useClone } from './hooks/useClone';
import { useIntegrationFlow } from './hooks/useIntegrationFlow';
import { useNotificationActions } from './hooks/useNotificationActions';
import { useNotifications } from './hooks/useNotifications';
import { MODE_STORAGE_KEY, VALID_MODES, useRepoData } from './hooks/useRepoData';
import { useWorktrees } from './hooks/useWorktrees';
import { IS_T3_HOST, deliverPromptToHost } from './utils/hostBridge';

declare global {
  interface Window {
    __gwBridge?: { workspaceUris: string[]; subscribe: (fn: (uris: string[]) => void) => () => void };
  }
}

const RELOAD_REPO_STORAGE_KEY = 'gw.reloadSelectedRepo';

function consumeReloadSavedRepo(): string | null {
  try {
    const val = window.sessionStorage.getItem(RELOAD_REPO_STORAGE_KEY);
    if (val !== null) window.sessionStorage.removeItem(RELOAD_REPO_STORAGE_KEY);
    return val && val.trim() ? val : null;
  } catch {
    return null;
  }
}

function parentDirOf(targetPath: string): string | null {
  const cleaned = targetPath.trim().replace(/[\\/]+$/, '');
  const idx = Math.max(cleaned.lastIndexOf('\\'), cleaned.lastIndexOf('/'));
  if (idx <= 0) return null;
  const dir = cleaned.slice(0, idx);
  return /^[A-Za-z]:$/.test(dir) ? `${dir}\\` : dir;
}

export default function App() {
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState('');
  const [error, setError] = useState('');
  const [showSettings, setShowSettings] = useState(false);
  const [showRemoteForm, setShowRemoteForm] = useState(false);
  const [showNotifyModal, setShowNotifyModal] = useState(false);

  const clearMessages = useCallback(() => { setNotice(''); setError(''); }, []);

  const updater = useAppUpdater();
  const onCloneSuccessRef = useRef<(targetPath: string) => void>(() => {});
  const clone = useClone((targetPath) => onCloneSuccessRef.current(targetPath));
  const data = useRepoData(busy, showSettings || showRemoteForm || updater.modalOpen || clone.modalOpen || showNotifyModal, setError, clearMessages);
  const notifications = useNotifications(data.selectedRepo);
  const worktrees = useWorktrees({
    selectedRepo: data.selectedRepo,
    setBusy,
    setNotice,
    setError,
    onSelectRepo: data.selectRepoKeepingMessages,
    refreshRepoData: data.refreshRepoData,
  });
  onCloneSuccessRef.current = (targetPath: string) => {
    data.addAdHocRepo(targetPath);
    const parent = parentDirOf(targetPath);
    if (parent) data.setConfig((prev) => ({ ...prev, last_clone_dir: parent }));
  };
  const flow = useIntegrationFlow({
    selectedRepo: data.selectedRepo, status: data.status, selectedRemote: data.selectedRemote,
    mergeTarget: data.mergeTarget, busy, setBusy, setNotice, setError,
    activeRepoRef: data.activeRepoRef, lastFetchAtRef: data.lastFetchAtRef, refreshRepoData: data.refreshRepoData,
    onSelectRepo: data.selectRepoKeepingMessages,
    onWorktreesChanged: worktrees.refreshWorktrees,
  });

  useEffect(() => {
    void (async () => {
      try {
        const res = await api.getRepos();
        data.setRepos(res.repos);
        data.setConfig(res.config);
        if (res.config.integration_mode && VALID_MODES.includes(res.config.integration_mode)) {
          flow.setIntegrationMode(res.config.integration_mode);
          try { window.localStorage.setItem(MODE_STORAGE_KEY, res.config.integration_mode); } catch { /* ignore */ }
        }
        const reloadSavedRepo = consumeReloadSavedRepo();
        if (reloadSavedRepo) {
          data.setAutoMatched(false);
          data.setSelectedRepo(reloadSavedRepo);
          return;
        }
        const uris = window.__gwBridge?.workspaceUris ?? [];
        if (uris.length > 0) {
          const matched = await api.resolveWorkspace(uris);
          if (matched.matched_path) {
            data.setSelectedRepo(matched.matched_path);
            data.setAutoMatched(true);
            return;
          }
        }
        if (!IS_T3_HOST) data.setSelectedRepo((prev) => prev || res.repos[0]?.path || '');
      } catch (e) {
        setError(e instanceof Error ? e.message : String(e));
      }
    })();
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => {
    if (!window.__gwBridge) return;
    return window.__gwBridge.subscribe((uris) => {
      if (uris.length === 0) {
        if (IS_T3_HOST) { data.setSelectedRepo(''); data.setAutoMatched(false); }
        return;
      }
      void api.resolveWorkspace(uris).then((res) => {
        if (res.matched_path) { data.setSelectedRepo(res.matched_path); data.setAutoMatched(true); }
      });
    });
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

  const reloadWidget = useCallback(() => {
    try {
      if (data.selectedRepo) window.sessionStorage.setItem(RELOAD_REPO_STORAGE_KEY, data.selectedRepo);
      else window.sessionStorage.removeItem(RELOAD_REPO_STORAGE_KEY);
    } catch { /* ignore */ }
    window.location.reload();
  }, [data.selectedRepo]);

  const { status, selectedRepo } = data;
  const diffCount =
    data.tab === 'diff' || data.diffMode !== 'working'
      ? data.diffFiles.length
      : (status?.changes.length ?? data.diffFiles.length);

  const handleSuggestCommit = async () => {
    await flow.runSimple(async () => {
      const res = await api.suggestCommit(selectedRepo, CONVERSATION_ID);
      return { message: await deliverPromptToHost(res.prompt, res.sent, 'Asked AI chat for commit message') };
    });
  };

  const { handleSubmitNotify, handleFetchAndCheckoutNotification } = useNotificationActions({
    selectedRepo, status, selectedRemote: data.selectedRemote,
    setBusy, setNotice, setAutoMatched: data.setAutoMatched, setSelectedRepo: data.setSelectedRepo,
    setTab: data.setTab, activeRepoRef: data.activeRepoRef, refreshRepoData: data.refreshRepoData,
    refreshNotifications: notifications.refresh, runSimple: flow.runSimple, setDirtyPrompt: flow.setDirtyPrompt,
  });

  return (
    <div className="gw-stack">
      <HeaderBar
        selectedRepo={data.getDisplayRepoValue(worktrees.worktreeData?.main_repo_path)} repoOptions={data.repoOptions} status={status}
        selectedRemote={data.selectedRemote} githubUrl={data.graphData?.github_url ?? null}
        tab={data.tab} diffCount={diffCount} busy={busy} updateVersion={updater.availableVersion}
        updateInProgress={updater.isInstalling} cloneInProgress={Boolean(clone.status?.in_progress)}
        unreadNotifications={notifications.snapshot.unread_count}
        onOpenUpdateModal={updater.openModal}
        onToggleCloneModal={() => (clone.modalOpen ? clone.closeModal() : clone.openModal())}
        onToggleNotifications={() => notifications.setModalOpen((v) => !v)}
        onSelectRepo={(val) => { data.setAutoMatched(false); data.setSelectedRepo(val); }}
        onRefresh={reloadWidget}
        onToggleSettings={() => setShowSettings((v) => !v)}
        onSelectRemote={(r) => void data.switchRemote(r)}
        onToggleRemoteForm={() => setShowRemoteForm((v) => !v)}
        onSwitchTab={(t) => { data.setTab(t); if (t === 'diff') void data.refreshRepoData(selectedRepo); }}
      />

      <AppModals
        updater={updater} clone={clone} notifications={notifications} showNotifyModal={showNotifyModal}
        currentBranch={status?.branch ?? ''} isPublished={status?.upstream != null} ahead={status?.ahead ?? 0}
        showSettings={showSettings} showRemoteForm={showRemoteForm}
        selectedRepo={selectedRepo} existingRemotes={status?.remotes ?? []} repos={data.repos}
        config={data.config} busy={busy}
        onOpenNotify={() => setShowNotifyModal(true)} onCloseNotify={() => setShowNotifyModal(false)}
        onSubmitNotify={handleSubmitNotify} onFetchAndCheckoutNotification={handleFetchAndCheckoutNotification}
        onCloseSettings={() => setShowSettings(false)}
        onOpenUpdateFromSettings={() => { setShowSettings(false); updater.openModal(); }}
        onCloseRemote={() => setShowRemoteForm(false)} onError={setError}
        onInitRepo={async (path) => {
          if (!(await flow.runSimple(() => api.initRepo(path)))) return false;
          data.addAdHocRepo(path);
          await data.refreshRepos();
          data.setSelectedRepo(path);
          setShowSettings(false);
          return true;
        }}
        onSaveConfig={async (cfg) => {
          setBusy(true);
          try {
            const prev = data.config;
            const res = await api.saveConfig(cfg);
            data.setRepos(res.repos);
            data.setConfig(res.config);
            setShowSettings(false);
            if ((prev.update_repo ?? null) !== (res.config.update_repo ?? null)) void updater.checkForUpdates();
            const notifChanged =
              prev.notifications_enabled !== res.config.notifications_enabled ||
              prev.notification_ref_namespace !== res.config.notification_ref_namespace ||
              JSON.stringify(prev.email_aliases) !== JSON.stringify(res.config.email_aliases) ||
              JSON.stringify(prev.roots) !== JSON.stringify(res.config.roots);
            if (notifChanged) void notifications.pollNow();
          } catch (e) { setError(e instanceof Error ? e.message : String(e)); } finally { setBusy(false); }
        }}
        onAuthChanged={async () => { data.setConfig((await api.getRepos()).config); }}
        onAddExistingRemote={async (name, url) => {
          if (await flow.runSimple(() => api.addRemote(selectedRepo, name, url))) setShowRemoteForm(false);
        }}
        onCreateGithubRemote={async (payload) => {
          if (await flow.runSimple(() => api.createGithubRepo(selectedRepo, payload))) {
            data.setConfig((await api.getRepos()).config);
            setShowRemoteForm(false);
          }
        }}
      />

      {IS_T3_HOST && !selectedRepo && !showSettings && !clone.modalOpen && (
        <div className="gw-card gw-muted" style={{ textAlign: 'center', padding: 16 }}>
          Open a thread in T3 Code to sync a repository.
        </div>
      )}

      {data.tab === 'diff' && selectedRepo && (
        <DiffReview
          repo={selectedRepo} files={data.diffFiles} commits={data.commits}
          selectedCommit={data.selectedCommit} mode={data.diffMode} focusFile={data.focusFile} busy={busy}
          onModeChange={(m) => { data.setDiffMode(m); void data.refreshRepoData(selectedRepo, { mode: m }); }}
          onCommitSelect={(h) => { data.setSelectedCommit(h); void data.refreshRepoData(selectedRepo, { mode: 'commit', commitHash: h }); }}
          onRefresh={() => data.refreshRepoData(selectedRepo)} onNotify={setNotice} onError={setError}
        />
      )}

      {data.tab === 'flow' && status && (
        <>
          <BranchPanel
            selectedRepo={selectedRepo}
            status={status}
            worktreeData={worktrees.worktreeData}
            selectedRemote={data.selectedRemote} mergeTarget={data.mergeTarget}
            mergeDir={flow.mergeDir} integrationMode={flow.integrationMode} dualSync={flow.dualSync}
            scanningSync={flow.scanningSync} busy={busy}
            onSelectWorktree={(path, branchHint) => {
              data.selectRepoKeepingMessages(path);
              if (branchHint) {
                const wtName = path.split(/[\\/]/).pop() || path;
                setNotice(`Switched to worktree ${wtName} (${branchHint})`);
              }
            }}
            onCreateWorktree={worktrees.createWorktree}
            onRemoveWorktree={worktrees.removeWorktree}
            onPruneWorktrees={worktrees.pruneWorktrees}
            onOpenWorktreeFolder={worktrees.openWorktreeFolder}
            onCheckoutLocal={(b) => void flow.executeGuarded('checkout', b, { mode: 'fail_if_dirty' })}
            onCheckoutRemote={(rb) => void flow.runSimple(() => api.checkoutRemote(selectedRepo, rb, data.selectedRemote || undefined))}
            onCreateBranch={async (n) => { await flow.runSimple(() => api.createBranch(selectedRepo, n)); }}
            onDeleteBranch={async (n, f) => { await flow.runSimple(() => api.deleteBranch(selectedRepo, n, f)); }}
            onFetch={() => { data.lastFetchAtRef.current = Date.now(); void flow.runSimple(() => api.fetchAll(selectedRepo, data.selectedRemote || undefined)); }}
            onPull={() => void flow.executeGuarded('pull', data.selectedRemote || null, { mode: 'fail_if_dirty' })}
            onPullBoth={() => void flow.handlePullBoth()}
            onPush={() => void flow.handlePushClick(() => setShowRemoteForm(true))}
            onNotify={() => setShowNotifyModal(true)}
            onMergeDirToggle={() => flow.setMergeDir((d) => (d === 'current_into_target' ? 'into_current' : 'current_into_target'))}
            onMergeTargetChange={data.setMergeTarget} onIntegrationModeChange={flow.handleIntegrationModeChange}
            onIntegrate={() => void flow.handleIntegrateClick()}
          />

          <FlowModals
            integrationMode={flow.integrationMode} busy={busy} unpulledPrompt={flow.unpulledPrompt}
            dirtyPrompt={flow.dirtyPrompt} protectedPrompt={flow.protectedPrompt}
            onPullAndIntegrate={() => void flow.confirmPullAndIntegrate()}
            onSkipPullAndIntegrate={() => void flow.skipPullAndIntegrate()}
            onCancelUnpulled={() => flow.setUnpulledPrompt(null)}
            onResolveDirty={flow.resolveDirtyPrompt} onCancelDirty={() => flow.setDirtyPrompt(null)}
            onConfirmProtected={() => void flow.confirmProtectedPrompt()}
            onCancelProtected={() => flow.setProtectedPrompt(null)}
          />

          <ConflictBanner
            status={status} busy={busy} error={error} onClearError={() => setError('')}
            onClearIndexLock={() => void flow.runSimple(() => api.clearIndexLock(selectedRepo))}
            onSendConflict={() => void flow.sendConflict()}
            onResolveConflict={(file) => void flow.runSimple(() => api.resolveConflict(selectedRepo, file))}
            onCompleteMerge={() => void flow.runSimple(() => api.continueMerge(selectedRepo))}
            onContinueRebase={() => void flow.runSimple(() => api.continueRebase(selectedRepo))}
            onAbortRebase={() => void flow.runSimple(() => api.abortRebase(selectedRepo))}
            onAbortMerge={() => void flow.runSimple(() => api.abortMerge(selectedRepo))}
          />

          <ChangesPanel
            staged={status.staged_changes} unstaged={status.unstaged_changes} busy={busy}
            onCommit={async (msg, amend) => { await flow.runSimple(() => api.commitAll(selectedRepo, msg, amend)); }}
            onSuggestCommit={handleSuggestCommit}
            onUndoCommit={async () => { await flow.runSimple(() => api.undoCommit(selectedRepo)); }}
            onStageFile={(p) => void flow.runSimple(async () => { await api.stageFile(selectedRepo, p); return { message: `Staged ${p}` }; })}
            onUnstageFile={(p) => void flow.runSimple(async () => { await api.unstageFile(selectedRepo, p); return { message: `Unstaged ${p}` }; })}
            onDiscardFile={(p) => void flow.runSimple(async () => { await api.discardFile(selectedRepo, p); return { message: `Discarded ${p}` }; })}
            onStageAll={() => void flow.runSimple(() => api.stageAll(selectedRepo))}
            onUnstageAll={() => void flow.runSimple(() => api.unstageAll(selectedRepo))}
            onDiscardAll={() => void flow.runSimple(() => api.discardAll(selectedRepo))}
            onOpenDiff={(p) => { data.setDiffMode('working'); data.setFocusFile(p); data.setTab('diff'); void data.refreshRepoData(selectedRepo, { mode: 'working' }); }}
          />

          <GraphPanel
            repo={selectedRepo} commits={data.graphData?.commits ?? []} authors={data.graphData?.authors ?? []}
            githubUrl={data.graphData?.github_url ?? null} allBranches={data.graphAll} authorFilter={data.graphAuthor} busy={busy}
            onToggleAll={(all) => { data.setGraphAll(all); void data.refreshRepoData(selectedRepo, { allBranches: all }); }}
            onAuthorFilter={(author) => { data.setGraphAuthor(author); void data.refreshRepoData(selectedRepo, { author }); }}
            onCherryPick={(hash) => void flow.runSimple(() => api.cherryPick(selectedRepo, hash))}
            onInspectCommit={(h, f) => {
              data.setSelectedCommit(h); data.setDiffMode('commit'); data.setFocusFile(f ?? null); data.setTab('diff');
              void data.refreshRepoData(selectedRepo, { mode: 'commit', commitHash: h });
            }}
            onNotify={setNotice}
          />

          <PrPanel prData={data.prData} currentBranch={status.branch} baseBranch={data.mergeTarget || 'main'} />

          <StashPanel
            stashes={data.stashes} isDirty={status.is_dirty} busy={busy}
            onSave={(m) => void flow.runSimple(() => api.stashSave(selectedRepo, m))}
            onApply={(idx) => void flow.runSimple(() => api.stashApply(selectedRepo, idx))}
            onPop={(idx) => void flow.runSimple(() => api.stashPopAt(selectedRepo, idx))}
            onDrop={(idx) => void flow.runSimple(() => api.stashDrop(selectedRepo, idx))}
          />
        </>
      )}

      <NoticeFooter
        notice={notice} error={error} fetchWarning={data.fetchWarning}
        onClearNotice={() => setNotice('')}
        onClearError={() => setError('')}
        onRetryFetch={() => { if (data.selectedRemote) void data.switchRemote(data.selectedRemote); }}
        onDismissFetchWarning={data.clearFetchWarning}
      />
    </div>
  );
}
