import { useCallback, useEffect, useState } from 'react';
import { api } from '../api';
import type { WorktreeListResponse } from '../types';
import { normalizeWinPath } from '../utils/repoOptions';

interface UseWorktreesParams {
  selectedRepo: string;
  setBusy: (v: boolean) => void;
  setNotice: (v: string) => void;
  setError: (v: string) => void;
  onSelectRepo: (path: string) => void;
  refreshRepoData: (repo: string) => Promise<void>;
}

export function useWorktrees({
  selectedRepo,
  setBusy,
  setNotice,
  setError,
  onSelectRepo,
  refreshRepoData,
}: UseWorktreesParams) {
  const [worktreeData, setWorktreeData] = useState<WorktreeListResponse | null>(null);

  const refreshWorktrees = useCallback(async (repoPath: string) => {
    if (!repoPath) {
      setWorktreeData(null);
      return;
    }
    try {
      const res = await api.listWorktrees(repoPath);
      setWorktreeData(res);
    } catch {
      // ignore transient worktree listing errors
    }
  }, []);

  useEffect(() => {
    if (!selectedRepo) {
      setWorktreeData(null);
      return;
    }
    void refreshWorktrees(selectedRepo);
  }, [selectedRepo, refreshWorktrees]);

  const createWorktree = useCallback(
    async (branch: string, baseBranch?: string) => {
      if (!selectedRepo) return;
      setBusy(true);
      setError('');
      setNotice('');
      try {
        const res = await api.addWorktree(selectedRepo, branch, baseBranch);
        setNotice(res.message);
        if (res.worktree_path) {
          onSelectRepo(res.worktree_path);
          await refreshWorktrees(res.worktree_path);
        } else {
          await Promise.all([refreshRepoData(selectedRepo), refreshWorktrees(selectedRepo)]);
        }
      } catch (e) {
        setError(e instanceof Error ? e.message : String(e));
      } finally {
        setBusy(false);
      }
    },
    [selectedRepo, setBusy, setError, setNotice, onSelectRepo, refreshRepoData, refreshWorktrees],
  );

  const removeWorktree = useCallback(
    async (worktreePath: string, force: boolean, deleteBranch: boolean) => {
      if (!selectedRepo) return;
      setBusy(true);
      setError('');
      setNotice('');
      try {
        const removingCurrent = normalizeWinPath(worktreePath) === normalizeWinPath(selectedRepo);
        const res = await api.removeWorktree(selectedRepo, worktreePath, force, deleteBranch);
        setNotice(res.message);
        const nextRepo = removingCurrent && res.worktree_path ? res.worktree_path : selectedRepo;
        if (removingCurrent && res.worktree_path) {
          onSelectRepo(res.worktree_path);
        }
        await Promise.all([refreshRepoData(nextRepo), refreshWorktrees(nextRepo)]);
      } catch (e) {
        setError(e instanceof Error ? e.message : String(e));
      } finally {
        setBusy(false);
      }
    },
    [selectedRepo, setBusy, setError, setNotice, onSelectRepo, refreshRepoData, refreshWorktrees],
  );

  const pruneWorktrees = useCallback(async () => {
    if (!selectedRepo) return;
    setBusy(true);
    setError('');
    setNotice('');
    try {
      const res = await api.pruneWorktrees(selectedRepo);
      setNotice(res.message);
      await Promise.all([refreshRepoData(selectedRepo), refreshWorktrees(selectedRepo)]);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  }, [selectedRepo, setBusy, setError, setNotice, refreshRepoData, refreshWorktrees]);

  const openWorktreeFolder = useCallback(
    async (path: string) => {
      try {
        await api.openExplorer(path);
      } catch (e) {
        setError(e instanceof Error ? e.message : String(e));
      }
    },
    [setError],
  );

  return {
    worktreeData,
    refreshWorktrees,
    createWorktree,
    removeWorktree,
    pruneWorktrees,
    openWorktreeFolder,
  };
}
