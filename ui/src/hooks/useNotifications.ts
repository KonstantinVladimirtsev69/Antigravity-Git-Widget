import { useCallback, useEffect, useRef, useState } from 'react';
import { notificationsApi } from '../api/notifications';
import type { NotificationsSnapshot } from '../types';

const EMPTY_SNAPSHOT: NotificationsSnapshot = {
  inbox: [],
  sent: [],
  unread_count: 0,
  repos_missing_email: [],
  last_polled_at: null,
};

function detectMobileWeb(): boolean {
  if (typeof navigator === 'undefined') return false;
  return /Android|iPhone|iPad|iPod|Mobile/i.test(navigator.userAgent);
}

export function useNotifications(activeRepo: string) {
  const [snapshot, setSnapshot] = useState<NotificationsSnapshot>(EMPTY_SNAPSHOT);
  const [modalOpen, setModalOpen] = useState(false);
  const [polling, setPolling] = useState(false);
  const [busyId, setBusyId] = useState<string | null>(null);
  const seenSentRef = useRef<Set<string>>(new Set());

  const refresh = useCallback(async () => {
    try {
      const next = await notificationsApi.getSnapshot();
      setSnapshot(next);
    } catch {
      // Background snapshot fetch stays silent on transient errors
    }
  }, []);

  const pollNow = useCallback(async (repo?: string) => {
    setPolling(true);
    try {
      const next = await notificationsApi.poll(repo);
      setSnapshot(next);
    } finally {
      setPolling(false);
    }
  }, []);

  // Poll snapshot every 30s without clobbering modal draft state
  useEffect(() => {
    void refresh();
    const id = window.setInterval(() => void refresh(), 30_000);
    return () => window.clearInterval(id);
  }, [refresh]);

  // Report desktop focus & active repo to sidecar for Windows Toast gating (AC-7)
  useEffect(() => {
    const isMobile = detectMobileWeb();
    const sendFocus = () => {
      const focused = document.visibilityState === 'visible' && document.hasFocus();
      void notificationsApi.reportFocus(focused, isMobile, activeRepo).catch(() => {});
    };
    sendFocus();
    window.addEventListener('focus', sendFocus);
    window.addEventListener('blur', sendFocus);
    document.addEventListener('visibilitychange', sendFocus);
    return () => {
      window.removeEventListener('focus', sendFocus);
      window.removeEventListener('blur', sendFocus);
      document.removeEventListener('visibilitychange', sendFocus);
    };
  }, [activeRepo]);

  const markSeen = useCallback(
    async (repo: string, pingId: string) => {
      const key = `${repo}::${pingId}`;
      if (seenSentRef.current.has(key)) return;
      seenSentRef.current.add(key);
      try {
        await notificationsApi.ack({ repo, ping_id: pingId, status: 'seen' });
        await refresh();
      } catch {
        seenSentRef.current.delete(key);
      }
    },
    [refresh],
  );

  const markDone = useCallback(
    async (repo: string, pingId: string, reply?: string) => {
      setBusyId(pingId);
      try {
        await notificationsApi.ack({
          repo,
          ping_id: pingId,
          status: 'done',
          reply: reply?.trim() ? reply.trim() : null,
        });
        await refresh();
      } finally {
        setBusyId(null);
      }
    },
    [refresh],
  );

  const deletePing = useCallback(
    async (repo: string, pingId: string) => {
      setBusyId(pingId);
      try {
        await notificationsApi.deletePing({ repo, ping_id: pingId });
        await refresh();
      } finally {
        setBusyId(null);
      }
    },
    [refresh],
  );

  return {
    snapshot,
    modalOpen,
    setModalOpen,
    polling,
    busyId,
    refresh,
    pollNow,
    markSeen,
    markDone,
    deletePing,
  };
}
