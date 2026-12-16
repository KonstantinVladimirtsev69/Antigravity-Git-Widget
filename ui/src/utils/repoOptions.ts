import type { PickerOption } from '../Picker';
import type { RepoInfo } from '../types';

const ADHOC_STORAGE_KEY = 'gw.adHocRepos';

export function normalizeWinPath(p: string): string {
  return p.trim().replace(/\//g, '\\').replace(/\\+$/, '').toLowerCase();
}

export function loadAdHocRepos(): RepoInfo[] {
  try {
    const raw = window.sessionStorage.getItem(ADHOC_STORAGE_KEY);
    if (!raw) return [];
    const parsed: unknown = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    const result: RepoInfo[] = [];
    for (const item of parsed) {
      if (
        typeof item === 'object' &&
        item !== null &&
        typeof (item as RepoInfo).path === 'string' &&
        typeof (item as RepoInfo).name === 'string' &&
        (item as RepoInfo).path.trim().length > 0
      ) {
        const mainRepo =
          typeof (item as RepoInfo).main_repo_path === 'string' &&
          (item as RepoInfo).main_repo_path!.trim().length > 0
            ? (item as RepoInfo).main_repo_path
            : undefined;
        result.push({
          name: (item as RepoInfo).name,
          path: (item as RepoInfo).path,
          is_worktree: Boolean((item as RepoInfo).is_worktree),
          ...(mainRepo ? { main_repo_path: mainRepo } : {}),
        });
      }
    }
    return result;
  } catch {
    return [];
  }
}

export function saveAdHocRepos(items: RepoInfo[]): void {
  try {
    window.sessionStorage.setItem(ADHOC_STORAGE_KEY, JSON.stringify(items));
  } catch {
    // ignore storage quota / restricted context errors
  }
}

export function mergeRepoOptions(repos: RepoInfo[], adHocRepos: RepoInfo[]): PickerOption[] {
  const seen = new Set<string>();
  const all: RepoInfo[] = [];
  for (const repo of [...repos, ...adHocRepos]) {
    const norm = normalizeWinPath(repo.path);
    if (!norm || seen.has(norm)) continue;
    seen.add(norm);
    all.push(repo);
  }

  const mainPaths = new Set(all.filter((r) => !r.is_worktree).map((r) => normalizeWinPath(r.path)));
  const visible = all.filter((r) => {
    if (!r.is_worktree) return true;
    const parent = r.main_repo_path ? normalizeWinPath(r.main_repo_path) : '';
    return !parent || !mainPaths.has(parent);
  });

  return visible.map((r) => ({
    value: r.path,
    label: `${r.name}${r.is_worktree ? ' (wt)' : ''}`,
    sub: r.path,
  }));
}

export function resolveDisplayRepoValue(
  selectedRepo: string,
  repos: RepoInfo[],
  adHocRepos: RepoInfo[],
  worktreesMainPath?: string | null,
): string {
  if (!selectedRepo) return '';
  if (worktreesMainPath) {
    const mainNorm = normalizeWinPath(worktreesMainPath);
    const match = [...repos, ...adHocRepos].find((r) => normalizeWinPath(r.path) === mainNorm);
    if (match) return match.path;
  }
  const selNorm = normalizeWinPath(selectedRepo);
  const found = [...repos, ...adHocRepos].find((r) => normalizeWinPath(r.path) === selNorm);
  if (found?.is_worktree && found.main_repo_path) {
    const mainNorm = normalizeWinPath(found.main_repo_path);
    const mainRepo = [...repos, ...adHocRepos].find((r) => normalizeWinPath(r.path) === mainNorm);
    if (mainRepo) return mainRepo.path;
  }
  return selectedRepo;
}
