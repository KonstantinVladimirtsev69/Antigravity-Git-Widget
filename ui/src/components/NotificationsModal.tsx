import { useEffect, useState } from 'react';
import type { NotificationItem, NotificationsSnapshot } from '../types';
import { InboxNotificationCard } from './InboxNotificationCard';
import { SentNotificationCard } from './SentNotificationCard';

const MAX_REPLY_CHARS = 500;

interface NotificationsModalProps {
  snapshot: NotificationsSnapshot;
  polling: boolean;
  busyId: string | null;
  canNotify?: boolean;
  onOpenNotify?: () => void;
  onRefresh: () => Promise<void>;
  onMarkSeen: (repo: string, pingId: string) => void;
  onMarkDone: (repo: string, pingId: string, reply?: string) => Promise<void>;
  onDeletePing: (repo: string, pingId: string) => Promise<void>;
  onFetchAndCheckout: (item: NotificationItem) => Promise<void>;
  onClose: () => void;
}

function formatShortTime(iso: string): string {
  const dt = new Date(iso);
  if (Number.isNaN(dt.getTime())) return iso;
  return dt.toLocaleString(undefined, { month: 'short', day: 'numeric', hour: '2-digit', minute: '2-digit' });
}

export function NotificationsModal({
  snapshot,
  polling,
  busyId,
  canNotify = false,
  onOpenNotify,
  onRefresh,
  onMarkSeen,
  onMarkDone,
  onDeletePing,
  onFetchAndCheckout,
  onClose,
}: NotificationsModalProps) {
  const [tab, setTab] = useState<'inbox' | 'sent'>('inbox');
  const [replyOpenId, setReplyOpenId] = useState<string | null>(null);
  const [replyDrafts, setReplyDrafts] = useState<Record<string, string>>({});
  const [actionError, setActionError] = useState('');

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose();
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [onClose]);

  useEffect(() => {
    if (tab !== 'inbox') return;
    for (const item of snapshot.inbox) {
      if (item.my_status === 'new') onMarkSeen(item.repo_path, item.id);
    }
  }, [tab, snapshot.inbox, onMarkSeen]);

  const submitDone = async (item: NotificationItem) => {
    const draft = replyDrafts[item.id] ?? '';
    if (Array.from(draft).length > MAX_REPLY_CHARS) {
      setActionError(`Reply exceeds ${MAX_REPLY_CHARS} characters.`);
      return;
    }
    setActionError('');
    try {
      await onMarkDone(item.repo_path, item.id, draft);
      setReplyOpenId(null);
      setReplyDrafts((prev) => {
        const next = { ...prev };
        delete next[item.id];
        return next;
      });
    } catch (e) {
      setActionError(e instanceof Error ? e.message : String(e));
    }
  };

  const handleCheckout = async (item: NotificationItem) => {
    setActionError('');
    try {
      if (item.my_status === 'new') onMarkSeen(item.repo_path, item.id);
      await onFetchAndCheckout(item);
      onClose();
    } catch (e) {
      setActionError(e instanceof Error ? e.message : String(e));
    }
  };

  const handleDelete = async (item: NotificationItem) => {
    setActionError('');
    try {
      await onDeletePing(item.repo_path, item.id);
    } catch (e) {
      setActionError(e instanceof Error ? e.message : String(e));
    }
  };

  const handleRefresh = async () => {
    setActionError('');
    try {
      await onRefresh();
    } catch (e) {
      setActionError(e instanceof Error ? e.message : String(e));
    }
  };

  return (
    <div
      className="gw-popover-backdrop"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div
        className="gw-popover"
        role="dialog"
        aria-modal="true"
        aria-label="Team Notifications"
      >
        <div className="gw-between">
          <div className="gw-tabs" role="tablist" aria-label="Notification views" style={{ flex: 1, minWidth: 0 }}>
            <button
              type="button"
              role="tab"
              aria-selected={tab === 'inbox'}
              className={`gw-tab ${tab === 'inbox' ? 'active' : ''}`}
              onClick={() => setTab('inbox')}
            >
              Inbox ({snapshot.inbox.length})
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={tab === 'sent'}
              className={`gw-tab ${tab === 'sent' ? 'active' : ''}`}
              onClick={() => setTab('sent')}
            >
              Sent ({snapshot.sent.length})
            </button>
          </div>
          <div className="gw-row" style={{ gap: 6 }}>
            {canNotify && onOpenNotify && (
              <button
                type="button"
                className="gw-btn gw-btn-xs"
                onClick={() => {
                  onClose();
                  onOpenNotify();
                }}
                title="Notify teammates about current branch"
              >
                + Notify
              </button>
            )}
            <button
              type="button"
              className="gw-btn gw-btn-xs"
              disabled={polling}
              onClick={() => void handleRefresh()}
              title="Poll all repositories now"
              aria-label="Poll all repositories now"
            >
              {polling ? '...' : '↻'}
            </button>
            <button
              type="button"
              className="gw-btn gw-btn-xs"
              onClick={onClose}
              title="Close"
              aria-label="Close notifications"
            >
              ×
            </button>
          </div>
        </div>

        {snapshot.repos_missing_email.length > 0 && (
          <div className="gw-warn-banner">
            Missing git user.email in: {snapshot.repos_missing_email.slice(0, 4).join(', ')}
            {snapshot.repos_missing_email.length > 4 ? ` (+${snapshot.repos_missing_email.length - 4} more)` : ''}.
            Configure email aliases in Settings for reliable matching.
          </div>
        )}

        {actionError && <div className="gw-error-text">{actionError}</div>}

        <div className="gw-stack" style={{ flex: 1, minHeight: 0, overflowY: 'auto', gap: 7 }}>
          {tab === 'inbox' && snapshot.inbox.length === 0 && (
            <div className="gw-muted" style={{ fontSize: 12, textAlign: 'center', padding: 12 }}>
              No incoming notifications yet.
            </div>
          )}

          {tab === 'inbox' &&
            snapshot.inbox.map((item) => (
              <InboxNotificationCard
                key={item.id}
                item={item}
                isBusy={busyId === item.id}
                timeLabel={formatShortTime(item.created_at)}
                replyOpen={replyOpenId === item.id}
                draft={replyDrafts[item.id] ?? ''}
                onToggleReply={() => setReplyOpenId((cur) => (cur === item.id ? null : item.id))}
                onDraftChange={(val) => setReplyDrafts((prev) => ({ ...prev, [item.id]: val }))}
                onCheckout={handleCheckout}
                onSubmitDone={submitDone}
              />
            ))}

          {tab === 'sent' && snapshot.sent.length === 0 && (
            <div className="gw-muted" style={{ fontSize: 12, textAlign: 'center', padding: 12 }}>
              No sent notifications yet.
            </div>
          )}

          {tab === 'sent' &&
            snapshot.sent.map((item) => (
              <SentNotificationCard
                key={item.id}
                item={item}
                busy={busyId === item.id}
                timeLabel={formatShortTime(item.created_at)}
                onDelete={handleDelete}
              />
            ))}
        </div>
      </div>
    </div>
  );
}
