import { useEffect, useRef, useState } from 'react';

export interface PickerOption {
  value: string;
  label: string;
  right?: string;
  sub?: string;
  title?: string;
}

interface PickerProps {
  value: string;
  options: PickerOption[];
  placeholder?: string;
  searchable?: boolean;
  disabled?: boolean;
  onChange: (value: string) => void;
}

export function Picker({
  value,
  options,
  placeholder = 'Select...',
  searchable = false,
  disabled = false,
  onChange,
}: PickerProps) {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState('');
  const rootRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const onDocClick = (e: MouseEvent) => {
      if (rootRef.current && !rootRef.current.contains(e.target as Node)) {
        setOpen(false);
      }
    };
    document.addEventListener('mousedown', onDocClick);
    return () => document.removeEventListener('mousedown', onDocClick);
  }, []);

  const current = options.find((o) => o.value.toLowerCase() === value.toLowerCase());
  const filtered = query.trim()
    ? options.filter(
        (o) =>
          o.label.toLowerCase().includes(query.toLowerCase()) ||
          (o.sub && o.sub.toLowerCase().includes(query.toLowerCase())) ||
          (o.right && o.right.toLowerCase().includes(query.toLowerCase())),
      )
    : options;

  return (
    <div className={`gw-picker ${open ? 'open' : ''}`} ref={rootRef}>
      <button
        type="button"
        className="gw-picker-btn"
        disabled={disabled}
        title={current?.title}
        onClick={() => {
          setQuery('');
          setOpen((v) => !v);
        }}
      >
        <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap', minWidth: 0, flex: 1 }}>
          {current ? current.label : placeholder}
        </span>
        <span className="gw-picker-btn-meta">
          {current?.right && <span className="gw-picker-right">{current.right}</span>}
          <span className="gw-muted">▾</span>
        </span>
      </button>

      {open && (
        <div className="gw-picker-menu">
          {searchable && (
            <input
              className="gw-input"
              autoFocus
              placeholder="Search..."
              value={query}
              onChange={(e) => setQuery(e.target.value)}
            />
          )}
          <div className="gw-picker-list">
            {filtered.length === 0 && <div className="gw-muted" style={{ padding: 6 }}>No matches</div>}
            {filtered.map((opt) => (
              <button
                key={opt.value}
                type="button"
                title={opt.title}
                className={`gw-picker-item ${opt.value.toLowerCase() === value.toLowerCase() ? 'active' : ''}`}
                onClick={() => {
                  onChange(opt.value);
                  setOpen(false);
                }}
              >
                <div className="gw-picker-item-row">
                  <span className="gw-picker-label">{opt.label}</span>
                  {opt.right && <span className="gw-picker-right">{opt.right}</span>}
                </div>
                {opt.sub && <div className="gw-muted">{opt.sub}</div>}
              </button>
            ))}
          </div>
        </div>
      )}
    </div>
  );
}
