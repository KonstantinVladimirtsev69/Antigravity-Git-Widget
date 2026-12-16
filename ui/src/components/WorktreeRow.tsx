import { useEffect, useMemo, useState } from 'react';
import { Picker } from '../Picker';
import type { WorktreeListResponse } from '../types';
import { normalizeWinPath } from '../utils/repoOptions';

interface WorktreeRowProps {
  selectedRepo: string;
  worktreeData: WorktreeListResponse | null;
  localBranches: string[];
  currentBranch: string;
  busy: boolean;
  onSelectWorktree: (path: string) => void;
  onCreateWorktree: (branch: string, baseBranch?: string) => Promise<void>;
  onRemoveWorktree: (path: string, force: boolean, deleteBranch: boolean) => Promise<void>;
  onPruneWorktrees: () => Promise<void>;
  onOpenFolder: (path: string) => Promise<void>;
}

function slugPreview(repoName: string, branch: string): string {
  const clean = (s: string) => s.replace(/[^a-zA-Z0-9_]+/g, '-').replace(/^-+|-+$/g, '');
  const r = clean(repoName) || 'repo';
  const b = clean(branch) || 'branch';
  return `../_worktrees/${r}-${b}`;
}

export function WorktreeRow({
  selectedRepo,
  worktreeData,
  localBranches,
  currentBranch,
  busy,
  onSelectWorktree,
  onCreateWorktree,
  onRemoveWorktree,
  onPruneWorktrees,
  onOpenFolder,
}: WorktreeRowProps) {
  const [mode, setMode] = useState<'none' | 'create' | 'remove'>('none');
  const [newBranch, setNewBranch] = useState('');
  const [baseBranch, setBaseBranch] = useState('');
  const [delPath, setDelPath] = useState('');
  const [deleteBranch, setDeleteBranch] = useState(false);
  const [forceRemove, setForceRemove] = useState(false);

  const worktrees = worktreeData?.worktrees ?? [];
  const linkedWorktrees = useMemo(() => worktrees.filter((w) => !w.is_main), [worktrees]);
  const removableWorktrees = useMemo(
    () => linkedWorktrees.filter((w) => !w.is_prunable),
    [linkedWorktrees],
  );
  const mainRepoName = useMemo(() => {
    const main = worktrees.find((w) => w.is_main);
    return main?.name ?? (selectedRepo.split(/[\\/]/).pop() || 'repo');
  }, [worktrees, selectedRepo]);

  useEffect(() => {
    const fallbackBase = worktreeData?.base_branch || currentBranch || localBranches[0] || '';
    if (!baseBranch || !localBranches.includes(baseBranch)) {
      setBaseBranch(fallbackBase);
    }
  }, [worktreeData?.base_branch, currentBranch, localBranches, baseBranch]);

  const options = useMemo(
    () =>
      worktrees.map((w) => {
        const rightParts = [w.last_commit_date];
        if (w.is_dirty) rightParts.push(`*${w.dirty_count}`);
        if (w.is_prunable) rightParts.push('missing');
        const subParts = [w.name];
        if (w.is_merged) subParts.push('merged');
        if (w.is_locked) subParts.push('locked');
        return {
          value: w.is_prunable ? `prunable:${w.path}` : w.path,
          label: w.is_main ? `root (${w.branch ?? 'HEAD'})` : (w.branch ?? w.name),
          right: rightParts.join(' · '),
          sub: subParts.join(' · '),
          title: w.path,
        };
      }),
    [worktrees],
  );

  const activeValue = useMemo(() => {
    const norm = normalizeWinPath(selectedRepo);
    return worktrees.find((w) => !w.is_prunable && normalizeWinPath(w.path) === norm)?.path ?? selectedRepo;
  }, [worktrees, selectedRepo]);

  const submitCreate = () => {
    const branch = newBranch.trim();
    if (!branch) return;
    setNewBranch('');
    setMode('none');
    void onCreateWorktree(branch, baseBranch || undefined);
  };

  const openRemoveMode = () => {
    const preferred =
      removableWorktrees.find((w) => normalizeWinPath(w.path) === normalizeWinPath(selectedRepo)) ??
      removableWorktrees.find((w) => w.is_merged) ??
      removableWorktrees[0];
    setDelPath(preferred?.path ?? '');
    setDeleteBranch(Boolean(preferred?.is_merged));
    setForceRemove(Boolean(preferred?.is_dirty));
    setMode((m) => (m === 'remove' ? 'none' : 'remove'));
  };

  const selectedRemoveInfo = removableWorktrees.find((w) => w.path === delPath);

  return (
    <div className="gw-stack" style={{ gap: 5 }}>
      <div className="gw-row">
        <span className="gw-muted" style={{ fontSize: 10.5, fontWeight: 600, width: 20, flexShrink: 0 }}>
          WT
        </span>
        <div style={{ flex: 1, minWidth: 0 }}>
          <Picker
            value={activeValue}
            placeholder="Worktree..."
            searchable={options.length >= 5}
            options={options}
            disabled={busy || options.length === 0}
            onChange={(val) => {
              if (val.startsWith('prunable:')) {
                setMode('remove');
                return;
              }
              if (normalizeWinPath(val) !== normalizeWinPath(selectedRepo)) {
                onSelectWorktree(val);
              }
            }}
          />
        </div>
        <button
          type="button"
          className="gw-btn"
          title="New worktree"
          disabled={busy}
          onClick={() => setMode((m) => (m === 'create' ? 'none' : 'create'))}
        >
          +
        </button>
        <button
          type="button"
          className="gw-btn"
          title="Open active worktree folder"
          disabled={busy || !selectedRepo}
          onClick={() => void onOpenFolder(selectedRepo)}
        >
          📂
        </button>
        <button
          type="button"
          className={`gw-btn${worktreeData?.has_prunable ? ' gw-btn-warn-outline' : ''}`}
          title={worktreeData?.has_prunable ? 'Remove or prune missing worktrees' : 'Remove worktree'}
          disabled={busy || (!worktreeData?.has_prunable && removableWorktrees.length === 0)}
          onClick={openRemoveMode}
        >
          ⌫
        </button>
      </div>

      {mode === 'create' && (
        <div className="gw-stack" style={{ gap: 5, paddingLeft: 26 }}>
          <div className="gw-row">
            <input
              className="gw-input"
              placeholder="feat/new-worktree"
              value={newBranch}
              onChange={(e) => setNewBranch(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter' && newBranch.trim()) submitCreate();
              }}
            />
            <button
              type="button"
              className="gw-btn gw-btn-primary"
              disabled={busy || !newBranch.trim()}
              onClick={submitCreate}
            >
              Create
            </button>
          </div>
          <div className="gw-row">
            <span className="gw-muted" style={{ flexShrink: 0 }}>from:</span>
            <div style={{ flex: 1, minWidth: 0 }}>
              <Picker
                value={baseBranch}
                options={localBranches.map((b) => ({ value: b, label: b }))}
                disabled={busy || localBranches.length === 0}
                onChange={setBaseBranch}
              />
            </div>
          </div>
          <div className="gw-muted" style={{ fontSize: 10.5, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
            → {slugPreview(mainRepoName, newBranch.trim() || 'branch')}
          </div>
        </div>
      )}

      {mode === 'remove' && (
        <div className="gw-stack" style={{ gap: 5, paddingLeft: 26 }}>
          {removableWorktrees.length > 0 && (
            <>
              <div className="gw-row">
                <div style={{ flex: 1, minWidth: 0 }}>
                  <Picker
                    value={delPath}
                    placeholder="Worktree to remove..."
                    options={removableWorktrees.map((w) => ({
                      value: w.path,
                      label: w.branch ?? w.name,
                      right: [w.last_commit_date, w.is_dirty ? `*${w.dirty_count}` : '']
                        .filter(Boolean)
                        .join(' · '),
                      sub: `${w.name}${w.is_merged ? ' · merged' : ''}`,
                    }))}
                    onChange={(p) => {
                      setDelPath(p);
                      const info = removableWorktrees.find((w) => w.path === p);
                      setDeleteBranch(Boolean(info?.is_merged));
                      setForceRemove(Boolean(info?.is_dirty));
                    }}
                  />
                </div>
                <button
                  type="button"
                  className="gw-btn gw-btn-danger"
                  disabled={busy || !delPath}
                  onClick={() => {
                    const target = delPath;
                    setMode('none');
                    void onRemoveWorktree(target, forceRemove, deleteBranch);
                  }}
                >
                  Remove
                </button>
              </div>
              <div className="gw-row" style={{ flexWrap: 'wrap', gap: 10 }}>
                <label className="gw-row gw-muted" style={{ cursor: 'pointer' }}>
                  <input
                    type="checkbox"
                    checked={deleteBranch}
                    onChange={(e) => setDeleteBranch(e.target.checked)}
                  />
                  Delete branch{selectedRemoveInfo?.is_merged ? ' (merged)' : ''}
                </label>
                <label className="gw-row gw-muted" style={{ cursor: 'pointer' }}>
                  <input
                    type="checkbox"
                    checked={forceRemove}
                    onChange={(e) => setForceRemove(e.target.checked)}
                  />
                  Force (--force)
                </label>
              </div>
            </>
          )}

          {worktreeData?.has_prunable && (
            <div className="gw-sync-banner">
              <span className="gw-muted">Missing worktree folder(s)</span>
              <button
                type="button"
                className="gw-btn gw-btn-xs gw-btn-warn-outline"
                disabled={busy}
                onClick={() => {
                  setMode('none');
                  void onPruneWorktrees();
                }}
              >
                Prune stale
              </button>
            </div>
          )}
        </div>
      )}
    </div>
  );
}
