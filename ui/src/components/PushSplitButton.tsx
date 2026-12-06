import { useEffect, useRef, useState } from 'react';

interface PushSplitButtonProps {
  hasRemote: boolean;
  isPublished: boolean;
  ahead: number;
  selectedRemote: string;
  busy: boolean;
  onPush: () => void;
  onNotify?: () => void;
}

export function PushSplitButton({
  hasRemote,
  isPublished,
  ahead,
  selectedRemote,
  busy,
  onPush,
  onNotify,
}: PushSplitButtonProps) {
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const onDocClick = (e: MouseEvent) => {
      if (rootRef.current && !rootRef.current.contains(e.target as Node)) {
        setOpen(false);
      }
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') setOpen(false);
    };
    document.addEventListener('mousedown', onDocClick);
    window.addEventListener('keydown', onKeyDown);
    return () => {
      document.removeEventListener('mousedown', onDocClick);
      window.removeEventListener('keydown', onKeyDown);
    };
  }, []);

  const isPrimary = !isPublished || ahead > 0;
  const label = !hasRemote
    ? 'Set Remote'
    : !isPublished
      ? 'Publish Branch'
      : ahead > 0
        ? `Push ↑${ahead}`
        : 'Push';
  const mainDisabled = busy || (hasRemote && isPublished && ahead === 0 && !selectedRemote);

  if (!hasRemote || !onNotify) {
    return (
      <button
        type="button"
        className={`gw-btn ${isPrimary ? 'gw-btn-primary' : ''}`}
        style={{ flex: '1 1 90px' }}
        disabled={mainDisabled}
        onClick={onPush}
      >
        {label}
      </button>
    );
  }

  return (
    <div className={`gw-split ${open ? 'open' : ''}`} style={{ flex: '1 1 110px' }} ref={rootRef}>
      <button
        type="button"
        className={`gw-btn gw-split-main ${isPrimary ? 'gw-btn-primary' : ''}`}
        style={{ flex: 1 }}
        disabled={mainDisabled}
        onClick={onPush}
      >
        {label}
      </button>
      <button
        type="button"
        className={`gw-btn gw-split-arrow ${isPrimary ? 'gw-btn-primary' : ''}`}
        disabled={busy}
        title="More push & notify actions"
        aria-label="More push & notify actions"
        aria-expanded={open}
        aria-haspopup="menu"
        onClick={() => setOpen((v) => !v)}
      >
        ▾
      </button>
      {open && (
        <div className="gw-split-menu" role="menu">
          <button
            type="button"
            role="menuitem"
            className="gw-picker-item"
            onClick={() => {
              setOpen(false);
              onNotify();
            }}
          >
            <div style={{ fontWeight: 500 }}>Notify teammates…</div>
            <div className="gw-muted">
              Ping teammates about this branch
            </div>
          </button>
        </div>
      )}
    </div>
  );
}
