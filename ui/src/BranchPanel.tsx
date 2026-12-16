import { useMemo } from 'react';
import { BranchCreateDelete } from './components/BranchCreateDelete';
import { PushSplitButton } from './components/PushSplitButton';
import { WorktreeRow } from './components/WorktreeRow';
import { IntegrateSplitButton, getModeLabel } from './IntegrateSplitButton';
import { Picker } from './Picker';
import type { DualBranchSync, IntegrationMode, RepoStatus, WorktreeListResponse } from './types';
import { filterRemoteBranchesForRemote, isDiverged } from './utils/remoteFocus';
import { normalizeWinPath } from './utils/repoOptions';

interface BranchPanelProps {
  selectedRepo: string;
  status: RepoStatus;
  worktreeData: WorktreeListResponse | null;
  selectedRemote: string;
  mergeTarget: string;
  mergeDir: 'into_current' | 'current_into_target';
  integrationMode: IntegrationMode;
  dualSync: DualBranchSync | null;
  scanningSync: boolean;
  busy: boolean;
  onSelectWorktree: (path: string, branchHint?: string) => void;
  onCreateWorktree: (branch: string, baseBranch?: string) => Promise<void>;
  onRemoveWorktree: (path: string, force: boolean, deleteBranch: boolean) => Promise<void>;
  onPruneWorktrees: () => Promise<void>;
  onOpenWorktreeFolder: (path: string) => Promise<void>;
  onCheckoutLocal: (branch: string) => void;
  onCheckoutRemote: (remoteBranch: string) => void;
  onCreateBranch: (name: string) => Promise<void>;
  onDeleteBranch: (name: string, force: boolean) => Promise<void>;
  onFetch: () => void;
  onPull: () => void;
  onPullBoth: () => void;
  onPush: () => void;
  onNotify?: () => void;
  onMergeDirToggle: () => void;
  onMergeTargetChange: (branch: string) => void;
  onIntegrationModeChange: (mode: IntegrationMode) => void;
  onIntegrate: () => void;
}

export function BranchPanel({
  selectedRepo,
  status,
  worktreeData,
  selectedRemote,
  mergeTarget,
  mergeDir,
  integrationMode,
  dualSync,
  scanningSync,
  busy,
  onSelectWorktree,
  onCreateWorktree,
  onRemoveWorktree,
  onPruneWorktrees,
  onOpenWorktreeFolder,
  onCheckoutLocal,
  onCheckoutRemote,
  onCreateBranch,
  onDeleteBranch,
  onFetch,
  onPull,
  onPullBoth,
  onPush,
  onNotify,
  onMergeDirToggle,
  onMergeTargetChange,
  onIntegrationModeChange,
  onIntegrate,
}: BranchPanelProps) {
  const hasRemote = status.remotes.length > 0;
  const isPublished = status.upstream != null;
  const diverged = isDiverged(status);
  const hasConflictState = status.is_merging || status.is_rebasing || status.conflicts.length > 0;
  const conflictLockTitle = 'Complete or abort the active merge/rebase first';
  const curNorm = normalizeWinPath(selectedRepo);

  const formatTracking = (branch: string) => {
    const tr = status.branch_tracking?.[branch];
    if (!tr) return undefined;
    const parts: string[] = [];
    if (tr.behind > 0) parts.push(`↓${tr.behind}`);
    if (tr.ahead > 0) parts.push(`↑${tr.ahead}`);
    if (tr.gone) parts.push('gone');
    return parts.length > 0 ? parts.join(' ') : undefined;
  };

  const getOtherWorktree = (branch: string): { path: string; name: string } | null => {
    const wtPath = status.branch_worktrees?.[branch];
    if (!wtPath || normalizeWinPath(wtPath) === curNorm) return null;
    const name = wtPath.split(/[\\/]/).pop() || wtPath;
    return { path: wtPath, name };
  };

  const formatBranchRight = (branch: string, includeWt = true) => {
    const date = status.branch_tracking?.[branch]?.last_commit_date;
    const track = formatTracking(branch);
    const otherWt = includeWt ? getOtherWorktree(branch) : null;
    const parts = [date, track, otherWt ? 'wt' : undefined].filter(Boolean);
    return parts.length > 0 ? parts.join(' · ') : undefined;
  };

  const branchOptions = useMemo(() => {
    const localNames =
      status.branch &&
      status.branch !== 'HEAD' &&
      status.branch !== '(detached)' &&
      !status.local_branches.includes(status.branch)
        ? [status.branch, ...status.local_branches]
        : status.local_branches;
    const locals = localNames.map((b) => {
      const otherWt = getOtherWorktree(b);
      return {
        value: `local:${b}`,
        label: b,
        right: formatBranchRight(b),
        sub: otherWt ? `in worktree: ${otherWt.name}` : (status.branch_tracking?.[b]?.upstream ?? undefined),
      };
    });
    const remotes = filterRemoteBranchesForRemote(
      status.remote_branches,
      localNames,
      selectedRemote,
      status.remotes,
    ).map((rb) => ({
      value: `remote:${rb}`,
      label: rb,
      right: status.remote_branch_dates?.[rb] || undefined,
      sub: 'remote',
    }));
    return [...locals, ...remotes];
  }, [
    status.branch,
    status.local_branches,
    status.remote_branches,
    status.branch_tracking,
    status.remote_branch_dates,
    status.branch_worktrees,
    status.remotes,
    selectedRemote,
    curNorm,
  ]); // eslint-disable-line react-hooks/exhaustive-deps

  const otherLocals = useMemo(
    () => status.local_branches.filter((b) => b !== status.branch),
    [status.local_branches, status.branch],
  );

  const deletableLocals = useMemo(
    () => otherLocals.filter((b) => !getOtherWorktree(b)),
    [otherLocals, status.branch_worktrees, curNorm], // eslint-disable-line react-hooks/exhaustive-deps
  );

  const currentBehind = Math.max(
    status.behind,
    status.branch_tracking?.[status.branch]?.behind ?? 0,
  );
  const targetBehind = mergeTarget
    ? (dualSync &&
      (dualSync.source.branch === mergeTarget || dualSync.target.branch === mergeTarget)
        ? dualSync.source.branch === mergeTarget
          ? dualSync.source.behind
          : dualSync.target.behind
        : status.branch_tracking?.[mergeTarget]?.behind ?? 0)
    : 0;

  const unpulledItems: string[] = [];
  if (currentBehind > 0) unpulledItems.push(`${status.branch} ↓${currentBehind}`);
  if (mergeTarget && targetBehind > 0) unpulledItems.push(`${mergeTarget} ↓${targetBehind}`);
  const modeLabel = getModeLabel(integrationMode);

  return (
    <div className="gw-card gw-stack">
      <WorktreeRow
        selectedRepo={selectedRepo}
        worktreeData={worktreeData}
        localBranches={status.local_branches}
        currentBranch={status.branch}
        busy={busy || hasConflictState}
        onSelectWorktree={(path) => onSelectWorktree(path)}
        onCreateWorktree={onCreateWorktree}
        onRemoveWorktree={onRemoveWorktree}
        onPruneWorktrees={onPruneWorktrees}
        onOpenFolder={onOpenWorktreeFolder}
      />

      <BranchCreateDelete
        otherLocals={deletableLocals}
        busy={busy}
        onCreateBranch={onCreateBranch}
        onDeleteBranch={onDeleteBranch}
      >
        <Picker
          value={`local:${status.branch}`}
          searchable
          options={branchOptions}
          disabled={busy || hasConflictState}
          onChange={(val) => {
            if (hasConflictState) return;
            if (val.startsWith('local:')) {
              const name = val.slice(6);
              const otherWt = getOtherWorktree(name);
              if (otherWt) {
                onSelectWorktree(otherWt.path, name);
              } else if (name !== status.branch) {
                onCheckoutLocal(name);
              }
            } else if (val.startsWith('remote:')) {
              onCheckoutRemote(val.slice(7));
            }
          }}
        />
      </BranchCreateDelete>

      <div className="gw-row" style={{ flexWrap: 'wrap' }}>
        <button
          className="gw-btn"
          style={{ flex: '1 1 70px' }}
          disabled={busy || !hasRemote || hasConflictState}
          title={hasConflictState ? conflictLockTitle : undefined}
          onClick={onFetch}
        >
          Fetch
        </button>
        <button
          className={`gw-btn ${status.behind > 0 ? 'gw-btn-primary' : ''}`}
          style={{ flex: '1 1 70px' }}
          disabled={busy || !hasRemote || hasConflictState}
          title={hasConflictState ? conflictLockTitle : undefined}
          onClick={onPull}
        >
          {status.behind > 0 ? `Pull ↓${status.behind}` : 'Pull'}
        </button>
        <PushSplitButton
          hasRemote={hasRemote}
          isPublished={isPublished}
          ahead={status.ahead}
          selectedRemote={selectedRemote}
          busy={busy || hasConflictState}
          onPush={onPush}
          onNotify={onNotify}
        />
        {diverged && (
          <span
            className="gw-badge gw-badge-warn"
            title="Branch has diverged from selected remote; Pull to merge or review conflicts"
          >
            Diverged ↑{status.ahead} ↓{status.behind}
          </span>
        )}
      </div>

      <div className="gw-row">
        <button
          type="button"
          className="gw-btn"
          disabled={busy || hasConflictState}
          title={
            hasConflictState
              ? conflictLockTitle
              : mergeDir === 'current_into_target'
                ? `${modeLabel}: ${status.branch} → ${mergeTarget || 'target'}`
                : `${modeLabel}: ${mergeTarget || 'source'} → ${status.branch}`
          }
          onClick={onMergeDirToggle}
        >
          {mergeDir === 'current_into_target' ? '→' : '←'}
        </button>
        <div style={{ flex: 1, minWidth: 0 }}>
          <Picker
            value={mergeTarget}
            placeholder="Target branch..."
            options={otherLocals.map((b) => {
              const otherWt = getOtherWorktree(b);
              return {
                value: b,
                label: b,
                right: formatBranchRight(b),
                sub: otherWt ? `in worktree: ${otherWt.name}` : undefined,
              };
            })}
            disabled={busy || hasConflictState}
            onChange={onMergeTargetChange}
          />
        </div>
        <IntegrateSplitButton
          mode={integrationMode}
          disabled={busy || !mergeTarget || hasConflictState}
          hasUnpulled={unpulledItems.length > 0}
          onModeChange={onIntegrationModeChange}
          onExecute={onIntegrate}
        />
      </div>

      {hasConflictState && (
        <div className="gw-muted" style={{ fontSize: 11, color: '#fcd34d' }}>
          {status.is_rebasing ? 'Rebase' : 'Merge'} in progress on <strong>{status.branch}</strong> — complete or abort below before switching branches.
        </div>
      )}

      {(scanningSync || unpulledItems.length > 0) && mergeTarget && (
        <div className="gw-sync-banner">
          <span className="gw-muted" style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
            {scanningSync
              ? `Scanning ${status.branch} & ${mergeTarget}...`
              : `Unpulled: ${unpulledItems.join(' · ')}`}
          </span>
          {unpulledItems.length > 0 && (
            <button
              type="button"
              className="gw-btn gw-btn-xs gw-btn-primary"
              disabled={busy}
              onClick={onPullBoth}
            >
              {unpulledItems.length > 1 ? 'Pull both' : 'Pull'}
            </button>
          )}
        </div>
      )}
    </div>
  );
}
