import type { NotificationItem } from '../types';

const MAX_REPLY_CHARS = 500;

interface InboxNotificationCardProps {
  item: NotificationItem;
  isBusy: boolean;
  timeLabel: string;
  replyOpen: boolean;
  draft: string;
  onToggleReply: () => void;
  onDraftChange: (value: string) => void;
  onCheckout: (item: NotificationItem) => Promise<void>;
  onSubmitDone: (item: NotificationItem) => Promise<void>;
}

export function InboxNotificationCard({
  item,
  isBusy,
  timeLabel,
  replyOpen,
  draft,
  onToggleReply,
  onDraftChange,
  onCheckout,
  onSubmitDone,
}: InboxNotificationCardProps) {
  const draftLen = Array.from(draft).length;

  return (
    <div
      className="gw-stack"
      style={{ padding: 8, borderRadius: 6, border: '1px solid var(--gw-border)', gap: 6 }}
    >
      <div className="gw-between">
        <div className="gw-row" style={{ gap: 6, flexWrap: 'wrap' }}>
          <span className="gw-badge">{item.repo_name}</span>
          <span className="gw-badge">{item.branch}</span>
          {item.my_status === 'new' && <span className="gw-badge gw-badge-warn">New</span>}
          {item.my_status === 'seen' && <span className="gw-badge">Seen</span>}
          {item.my_status === 'done' && <span className="gw-badge gw-badge-ok">Done</span>}
        </div>
        <span className="gw-muted" style={{ flexShrink: 0, whiteSpace: 'nowrap' }}>
          {timeLabel}
        </span>
      </div>
      <div className="gw-muted">
        From: {item.from.name} &lt;{item.from.email}&gt;
      </div>
      {item.message && (
        <div style={{ fontSize: 12, whiteSpace: 'pre-wrap', overflowWrap: 'anywhere' }}>
          {item.message}
        </div>
      )}
      <div className="gw-row" style={{ flexWrap: 'wrap' }}>
        <button
          type="button"
          className="gw-btn gw-btn-xs gw-btn-primary"
          disabled={isBusy}
          onClick={() => void onCheckout(item)}
        >
          Fetch &amp; Checkout
        </button>
        {item.my_status !== 'done' && (
          <button
            type="button"
            className="gw-btn gw-btn-xs"
            disabled={isBusy}
            onClick={onToggleReply}
          >
            Mark Done
          </button>
        )}
      </div>
      {replyOpen && (
        <div className="gw-stack" style={{ gap: 6, marginTop: 4 }}>
          <textarea
            className="gw-textarea"
            rows={2}
            placeholder="Optional reply (e.g. Reviewed, looks good!)"
            value={draft}
            onChange={(e) => onDraftChange(e.target.value)}
          />
          <div className="gw-between">
            <span
              className={draftLen > MAX_REPLY_CHARS ? 'gw-error-text' : 'gw-muted'}
            >
              {draftLen} / {MAX_REPLY_CHARS}
            </span>
            <button
              type="button"
              className="gw-btn gw-btn-xs gw-btn-ok"
              disabled={isBusy || draftLen > MAX_REPLY_CHARS}
              onClick={() => void onSubmitDone(item)}
            >
              {isBusy ? 'Sending...' : 'Send Done'}
            </button>
          </div>
        </div>
      )}
    </div>
  );
}
