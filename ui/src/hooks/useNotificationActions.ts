import type { MutableRefObject } from 'react';
import { api } from '../api';
import { notificationsApi } from '../api/notifications';
import type { GuardedOpKind, NotificationItem, RepoStatus } from '../types';

interface NotificationActionsParams {
  selectedRepo: string;
  status: RepoStatus | null;
  selectedRemote: string;
  setBusy: (v: boolean) => void;
  setNotice: (v: string) => void;
  setAutoMatched: (v: boolean) => void;
  setSelectedRepo: (v: string) => void;
  setTab: (t: 'flow' | 'diff') => void;
  activeRepoRef: MutableRefObject<string>;
  refreshRepoData: (repo: string) => Promise<void>;
  refreshNotifications: () => Promise<void>;
  runSimple: (fn: () => Promise<{ message?: string }>) => Promise<boolean>;
  setDirtyPrompt: (
    prompt: { kind: GuardedOpKind; target: string | null; files: string[] } | null,
  ) => void;
}

export function useNotificationActions(p: NotificationActionsParams) {
  const handleSubmitNotify = async (
    recipients: string[],
    message: string,
    pushBeforeNotify: boolean,
  ) => {
    if (!p.selectedRepo || !p.status) return;
    const remote = p.selectedRemote || undefined;
    if (pushBeforeNotify) {
      const ok = await p.runSimple(() =>
        p.status!.upstream
          ? api.push(p.selectedRepo, remote)
          : api.publish(p.selectedRepo, remote),
      );
      if (!ok) throw new Error('Push failed — notification not sent.');
    }
    await notificationsApi.send({
      repo: p.selectedRepo,
      remote,
      branch: p.status.branch,
      to: recipients,
      message,
    });
    p.setNotice(
      `Notified ${recipients.length} ${recipients.length === 1 ? 'teammate' : 'teammates'} about ${p.status.branch}`,
    );
    await p.refreshNotifications();
  };

  const handleFetchAndCheckoutNotification = async (item: NotificationItem) => {
    if (item.repo_path !== p.selectedRepo) {
      p.setAutoMatched(false);
      p.setSelectedRepo(item.repo_path);
      p.activeRepoRef.current = item.repo_path;
    }
    p.setBusy(true);
    try {
      await api.fetchAll(item.repo_path);
      const st = await api.getStatus(item.repo_path);
      if (st.is_dirty) {
        p.setTab('flow');
        p.setDirtyPrompt({
          kind: 'checkout',
          target: item.branch,
          files: st.changes.map((c) => c.path),
        });
        return;
      }
      if (st.local_branches.includes(item.branch)) {
        await api.runGuarded(item.repo_path, 'checkout', item.branch, { mode: 'fail_if_dirty' });
      } else {
        const remote = st.remotes.includes('origin') ? 'origin' : (st.remotes[0] || 'origin');
        await api.checkoutRemote(item.repo_path, `${remote}/${item.branch}`, remote);
      }
      p.setNotice(`Checked out ${item.branch} in ${item.repo_name}`);
      await p.refreshRepoData(item.repo_path);
    } finally {
      p.setBusy(false);
    }
  };

  return { handleSubmitNotify, handleFetchAndCheckoutNotification };
}
