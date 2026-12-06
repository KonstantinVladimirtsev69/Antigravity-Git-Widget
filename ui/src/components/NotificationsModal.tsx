import { useEffect, useState } from 'react';
import type { NotificationItem, NotificationsSnapshot } from '../types';
import { SentNotificationCard } from './SentNotificationCard';

const MAX_REPLY_CHARS = 500;

interface NotificationsModalProps {
  snapshot: NotificationsSnapshot;
  polling: boolean;
  busyId: string | null;
  canNotify?: boolean;
  onOpenNotify?: () => void;
  onRefresh: () => void;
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

  // Auto-mark unread Inbox pings as Seen when viewed (idempotent)
  useEffect(() => {
    if (tab !== 'inbox') return;
    for (const item of snapshot.inbox) {
      if (item.my_status === 'new') {
        onMarkSeen(item.repo_path, item.id);
      }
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
      if (item.my_status === 'new') {
        onMarkSeen(item.repo_path, item.id);
      }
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

  return (
    <div
      style={{
        position: 'fixed',
        inset: 0,
        zIndex: 50,
        background: 'rgba(0, 0, 0, 0.35)',
        padding: '44px 10px 10px',
        display: 'flex',
        alignItems: 'flex-start',
        justifyContent: 'center',
      }}
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div
        className="gw-card gw-stack"
        style={{
          width: '100%',
          maxHeight: 'calc(100vh - 58px)',
          borderColor: 'var(--gw-accent, #60a5fa)',
          boxShadow: '0 12px 32px rgba(0, 0, 0, 0.55)',
          overflow: 'hidden',
        }}
      >
        <div className="gw-between">
          <div className="gw-row" style={{ gap: 6 }}>
            <button
              type="button"
              className={`gw-btn gw-btn-xs ${tab === 'inbox' ? 'gw-btn-primary' : ''}`}
              onClick={() => setTab('inbox')}
            >
              Inbox ({snapshot.inbox.length})
            </button>
            <button
              type="button"
              className={`gw-btn gw-btn-xs ${tab === 'sent' ? 'gw-btn-primary' : ''}`}
              onClick={() => setTab('sent')}
            >
              Sent ({snapshot.sent.length})
            </button>
          </div>
          <div className="gw-row" style={{ gap: 4 }}>
            {canNotify && onOpenNotify && (
              <button
                type="button"
                className="gw-btn gw-btn-xs gw-btn-primary"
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
              onClick={onRefresh}
              title="Poll all repositories now"
            >
              {polling ? '...' : '↻'}
            </button>
            <button type="button" className="gw-btn gw-btn-xs" onClick={onClose} title="Close">
              ×
            </button>
          </div>
        </div>

      {snapshot.repos_missing_email.length > 0 && (
        <div
          style={{
            fontSize: 11,
            color: '#fde68a',
            padding: '4px 6px',
            borderRadius: 4,
            background: 'rgba(250,204,21,0.1)',
          }}
        >
          Missing git user.email in: {snapshot.repos_missing_email.slice(0, 4).join(', ')}
          {snapshot.repos_missing_email.length > 4 ? ` (+${snapshot.repos_missing_email.length - 4} more)` : ''}.
          Configure email aliases in Settings for reliable matching.
        </div>
      )}

      {actionError && <div style={{ fontSize: 11, color: '#fca5a5' }}>{actionError}</div>}

      <div className="gw-stack" style={{ maxHeight: 320, overflowY: 'auto', gap: 8 }}>
        {tab === 'inbox' && snapshot.inbox.length === 0 && (
          <div className="gw-muted" style={{ fontSize: 12, textAlign: 'center', padding: 12 }}>
            No incoming notifications yet.
          </div>
        )}

        {tab === 'inbox' &&
          snapshot.inbox.map((item) => {
            const draft = replyDrafts[item.id] ?? '';
            const draftLen = Array.from(draft).length;
            const isBusy = busyId === item.id;
            return (
              <div
                key={item.id}
                className="gw-stack"
                style={{
                  padding: 8,
                  borderRadius: 6,
                  border: '1px solid var(--gw-border)',
                  gap: 5,
                }}
              >
                <div className="gw-between">
                  <div className="gw-row" style={{ gap: 4, flexWrap: 'wrap' }}>
                    <span className="gw-badge">{item.repo_name}</span>
                    <span className="gw-badge gw-badge-ok">{item.branch}</span>
                    {item.my_status === 'new' && <span className="gw-badge gw-badge-warn">New</span>}
                    {item.my_status === 'seen' && <span className="gw-badge">Seen</span>}
                    {item.my_status === 'done' && <span className="gw-badge gw-badge-ok">Done</span>}
                  </div>
                  <span className="gw-muted" style={{ fontSize: 10 }}>
                    {formatShortTime(item.created_at)}
                  </span>
                </div>
                <div className="gw-muted" style={{ fontSize: 11 }}>
                  From: {item.from.name} &lt;{item.from.email}&gt;
                </div>
                {item.message && <div style={{ fontSize: 12, whiteSpace: 'pre-wrap' }}>{item.message}</div>}
                <div className="gw-row" style={{ gap: 6, flexWrap: 'wrap' }}>
                  <button
                    type="button"
                    className="gw-btn gw-btn-xs gw-btn-primary"
                    disabled={isBusy}
                    onClick={() => void handleCheckout(item)}
                  >
                    Fetch &amp; Checkout
                  </button>
                  {item.my_status !== 'done' && (
                    <button
                      type="button"
                      className="gw-btn gw-btn-xs"
                      disabled={isBusy}
                      onClick={() => setReplyOpenId((cur) => (cur === item.id ? null : item.id))}
                    >
                      Mark Done
                    </button>
                  )}
                </div>
                {replyOpenId === item.id && (
                  <div className="gw-stack" style={{ gap: 4, marginTop: 4 }}>
                    <textarea
                      className="gw-textarea"
                      rows={2}
                      placeholder="Optional reply (e.g. Reviewed, looks good!)"
                      value={draft}
                      onChange={(e) =>
                        setReplyDrafts((prev) => ({ ...prev, [item.id]: e.target.value }))
                      }
                    />
                    <div className="gw-between">
                      <span
                        className="gw-muted"
                        style={{ fontSize: 10, color: draftLen > MAX_REPLY_CHARS ? '#fca5a5' : undefined }}
                      >
                        {draftLen} / {MAX_REPLY_CHARS}
                      </span>
                      <button
                        type="button"
                        className="gw-btn gw-btn-xs gw-btn-ok"
                        disabled={isBusy || draftLen > MAX_REPLY_CHARS}
                        onClick={() => void submitDone(item)}
                      >
                        {isBusy ? 'Sending...' : 'Confirm Done'}
                      </button>
                    </div>
                  </div>
                )}
              </div>
            );
          })}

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
