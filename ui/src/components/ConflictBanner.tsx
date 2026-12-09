import { useEffect, useState } from 'react';
import type { RepoStatus } from '../types';

interface ConflictBannerProps {
  status: RepoStatus;
  busy: boolean;
  error?: string;
  onClearError?: () => void;
  onClearIndexLock?: () => void;
  onSendConflict: () => void;
  onResolveConflict: (file: string) => void;
  onCompleteMerge: () => void;
  onContinueRebase: () => void;
  onAbortRebase: () => void;
  onAbortMerge: () => void;
}

type ConflictAction = 'send' | 'resolve' | 'complete' | 'abort' | 'rebase_continue' | 'rebase_abort' | 'unlock' | null;

export function ConflictBanner({
  status,
  busy,
  error,
  onClearError,
  onClearIndexLock,
  onSendConflict,
  onResolveConflict,
  onCompleteMerge,
  onContinueRebase,
  onAbortRebase,
  onAbortMerge,
}: ConflictBannerProps) {
  const [activeAction, setActiveAction] = useState<ConflictAction>(null);

  useEffect(() => {
    if (!busy) setActiveAction(null);
  }, [busy]);

  if (!status.is_merging && !status.is_rebasing && status.conflicts.length === 0) {
    return null;
  }

  const markerMap = new Map(
    (status.conflict_states ?? []).map((cs) => [cs.path, cs.has_markers]),
  );
  const hasAnyMarkers = status.conflicts.some((c) => markerMap.get(c) ?? true);
  const readyToComplete = !hasAnyMarkers;
  const showIndexLockWarning = Boolean(status.has_index_lock || (error && /index\.lock/i.test(error)));

  const title = status.is_rebasing
    ? status.conflicts.length === 0
      ? `Rebase on ${status.branch} — ready to continue`
      : `Rebase Conflict on ${status.branch}`
    : status.conflicts.length === 0
      ? `Merge on ${status.branch} — conflicts resolved, ready to complete`
      : readyToComplete
        ? `Merge on ${status.branch} — markers removed, ready to complete`
        : `Merge Conflict on ${status.branch}`;

  return (
    <div
      className="gw-card gw-stack"
      style={{
        borderColor: readyToComplete && !status.is_rebasing
          ? 'rgba(34, 197, 94, 0.45)'
          : 'rgba(239, 68, 68, 0.45)',
      }}
    >
      <strong style={{ color: readyToComplete && !status.is_rebasing ? '#86efac' : '#fca5a5' }}>
        {title}
      </strong>
      {error && (
        <div
          className="gw-between"
          style={{
            gap: 6,
            padding: '5px 7px',
            borderRadius: 6,
            background: 'rgba(239, 68, 68, 0.12)',
            border: '1px solid rgba(239, 68, 68, 0.4)',
            color: '#fca5a5',
            alignItems: 'flex-start',
          }}
        >
          <span style={{ flex: 1, whiteSpace: 'pre-wrap', wordBreak: 'break-word', fontSize: 11 }}>{error}</span>
          {onClearError && (
            <button type="button" className="gw-btn gw-btn-xs" onClick={onClearError}>✕</button>
          )}
        </div>
      )}
      {showIndexLockWarning && onClearIndexLock && (
        <div className="gw-sync-banner" style={{ flexWrap: 'wrap' }}>
          <span style={{ color: '#fde68a', fontSize: 11, flex: '1 1 160px' }}>
            Git index is locked by <code>.git/index.lock</code>. Wait for active git tasks or remove stale lock:
          </span>
          <button
            type="button"
            className="gw-btn gw-btn-xs gw-btn-warn-outline"
            disabled={busy}
            onClick={() => { setActiveAction('unlock'); onClearIndexLock(); }}
          >
            {busy && activeAction === 'unlock' ? 'Removing...' : 'Remove Stale index.lock'}
          </button>
        </div>
      )}
      {status.conflicts.length > 0 && (
        <ul className="gw-list" style={{ listStyle: 'none', paddingLeft: 0 }}>
          {status.conflicts.map((c) => {
            const hasMarkers = markerMap.get(c) ?? true;
            return (
              <li key={c} className="gw-between" style={{ gap: 6, marginBottom: 4 }}>
                <span style={{ overflow: 'hidden', textOverflow: 'ellipsis' }}>{c}</span>
                <div className="gw-row" style={{ gap: 4 }}>
                  <span className={`gw-badge ${hasMarkers ? 'gw-badge-warn' : 'gw-badge-ok'}`}>
                    {hasMarkers ? 'markers' : 'edited'}
                  </span>
                  <button
                    type="button"
                    className="gw-btn gw-btn-xs gw-btn-ok"
                    disabled={busy || hasMarkers}
                    title={
                      hasMarkers
                        ? 'Remove conflict markers before marking resolved'
                        : 'Stage resolved file in git index'
                    }
                    onClick={() => { setActiveAction('resolve'); onResolveConflict(c); }}
                  >
                    Mark Resolved
                  </button>
                </div>
              </li>
            );
          })}
        </ul>
      )}
      <div className="gw-row" style={{ flexWrap: 'wrap' }}>
        {status.conflicts.length > 0 && (
          <button
            className="gw-btn gw-btn-primary"
            disabled={busy}
            onClick={() => { setActiveAction('send'); onSendConflict(); }}
          >
            {busy && activeAction === 'send' ? 'Sending...' : 'Send to AI Chat'}
          </button>
        )}
        {status.is_rebasing ? (
          <>
            <button
              className="gw-btn gw-btn-ok"
              disabled={busy || status.conflicts.length > 0}
              onClick={() => { setActiveAction('rebase_continue'); onContinueRebase(); }}
            >
              {busy && activeAction === 'rebase_continue' ? 'Continuing...' : 'Continue Rebase'}
            </button>
            <button
              className="gw-btn gw-btn-danger"
              disabled={busy}
              onClick={() => { setActiveAction('rebase_abort'); onAbortRebase(); }}
            >
              {busy && activeAction === 'rebase_abort' ? 'Aborting...' : 'Abort Rebase'}
            </button>
          </>
        ) : (
          <>
            <button
              className="gw-btn gw-btn-ok"
              disabled={busy || hasAnyMarkers}
              title={
                hasAnyMarkers
                  ? 'Resolve all conflict markers first'
                  : 'Stage resolved files and complete merge commit'
              }
              onClick={() => { setActiveAction('complete'); onCompleteMerge(); }}
            >
              {busy && activeAction === 'complete' ? 'Completing...' : 'Complete Merge'}
            </button>
            <button
              className="gw-btn gw-btn-danger"
              disabled={busy}
              onClick={() => { setActiveAction('abort'); onAbortMerge(); }}
            >
              {busy && activeAction === 'abort' ? 'Aborting...' : 'Abort Merge'}
            </button>
          </>
        )}
      </div>
    </div>
  );
}
