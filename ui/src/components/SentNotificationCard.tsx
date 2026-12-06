import { useState } from 'react';
import type { NotificationItem } from '../types';

interface SentNotificationCardProps {
  item: NotificationItem;
  busy: boolean;
  timeLabel: string;
  onDelete: (item: NotificationItem) => Promise<void>;
}

export function SentNotificationCard({
  item,
  busy,
  timeLabel,
  onDelete,
}: SentNotificationCardProps) {
  const [confirmDelete, setConfirmDelete] = useState(false);

  return (
    <div
      className="gw-stack"
      style={{
        padding: 8,
        borderRadius: 6,
        border: '1px solid var(--gw-border)',
        gap: 6,
      }}
    >
      <div className="gw-between">
        <div className="gw-row" style={{ gap: 6, flexWrap: 'wrap' }}>
          <span className="gw-badge">{item.repo_name}</span>
          <span className="gw-badge">{item.branch}</span>
        </div>
        <span className="gw-muted" style={{ flexShrink: 0, whiteSpace: 'nowrap' }}>
          {timeLabel}
        </span>
      </div>
      {item.message && (
        <div style={{ fontSize: 12, whiteSpace: 'pre-wrap', overflowWrap: 'anywhere' }}>
          {item.message}
        </div>
      )}
      <div className="gw-stack" style={{ gap: 4 }}>
        {item.recipients.map((r) => (
          <div key={r.email} style={{ fontSize: 11, overflowWrap: 'anywhere' }}>
            <span className="gw-muted">{r.email}:</span>{' '}
            <span
              className={`gw-badge ${
                r.status === 'done'
                  ? 'gw-badge-ok'
                  : r.status === 'seen'
                    ? ''
                    : 'gw-badge-warn'
              }`}
            >
              {r.status === 'done' ? 'Done' : r.status === 'seen' ? 'Seen' : 'Pending'}
            </span>
            {r.reply && <span style={{ marginLeft: 6 }}>— {r.reply}</span>}
          </div>
        ))}
      </div>
      <div className="gw-row" style={{ justifyContent: 'flex-end' }}>
        {confirmDelete ? (
          <>
            <button
              type="button"
              className="gw-btn gw-btn-xs"
              disabled={busy}
              onClick={() => setConfirmDelete(false)}
            >
              Cancel
            </button>
            <button
              type="button"
              className="gw-btn gw-btn-xs gw-btn-danger"
              disabled={busy}
              onClick={() => {
                setConfirmDelete(false);
                void onDelete(item);
              }}
            >
              {busy ? 'Deleting...' : 'Confirm Delete'}
            </button>
          </>
        ) : (
          <button
            type="button"
            className="gw-btn gw-btn-xs"
            disabled={busy}
            onClick={() => setConfirmDelete(true)}
          >
            {busy ? 'Deleting...' : 'Delete / Archive'}
          </button>
        )}
      </div>
    </div>
  );
}
