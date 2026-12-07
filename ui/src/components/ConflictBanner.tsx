import type { RepoStatus } from '../types';

interface ConflictBannerProps {
  status: RepoStatus;
  busy: boolean;
  onSendConflict: () => void;
  onResolveConflict: (file: string) => void;
  onCompleteMerge: () => void;
  onContinueRebase: () => void;
  onAbortRebase: () => void;
  onAbortMerge: () => void;
}

export function ConflictBanner({
  status,
  busy,
  onSendConflict,
  onResolveConflict,
  onCompleteMerge,
  onContinueRebase,
  onAbortRebase,
  onAbortMerge,
}: ConflictBannerProps) {
  if (!status.is_merging && !status.is_rebasing && status.conflicts.length === 0) {
    return null;
  }

  const markerMap = new Map(
    (status.conflict_states ?? []).map((cs) => [cs.path, cs.has_markers]),
  );
  const hasAnyMarkers = status.conflicts.some((c) => markerMap.get(c) ?? true);
  const readyToComplete = !hasAnyMarkers;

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
                    onClick={() => onResolveConflict(c)}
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
          <button className="gw-btn gw-btn-primary" disabled={busy} onClick={onSendConflict}>
            Send to AI Chat
          </button>
        )}
        {status.is_rebasing ? (
          <>
            <button
              className="gw-btn gw-btn-ok"
              disabled={busy || status.conflicts.length > 0}
              onClick={onContinueRebase}
            >
              Continue Rebase
            </button>
            <button className="gw-btn gw-btn-danger" disabled={busy} onClick={onAbortRebase}>
              Abort Rebase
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
              onClick={onCompleteMerge}
            >
              Complete Merge
            </button>
            <button className="gw-btn gw-btn-danger" disabled={busy} onClick={onAbortMerge}>
              Abort Merge
            </button>
          </>
        )}
      </div>
    </div>
  );
}
