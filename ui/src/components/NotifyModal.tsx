import { useEffect, useMemo, useState } from 'react';
import { notificationsApi } from '../api/notifications';
import type { RepoAuthor } from '../types';

const MAX_MESSAGE_CHARS = 500;
const EMAIL_RE = /^[^\s@]+@[^\s@]+\.[^\s@]+$/;

interface NotifyModalProps {
  repo: string;
  branch: string;
  isPublished: boolean;
  ahead: number;
  busy: boolean;
  onSubmit: (recipients: string[], message: string, pushBeforeNotify: boolean) => Promise<void>;
  onClose: () => void;
}

export function NotifyModal({
  repo,
  branch,
  isPublished,
  ahead,
  busy,
  onSubmit,
  onClose,
}: NotifyModalProps) {
  const [authors, setAuthors] = useState<RepoAuthor[]>([]);
  const [authorsError, setAuthorsError] = useState('');
  const [userEmail, setUserEmail] = useState<string | null>(null);
  const [loadingAuthors, setLoadingAuthors] = useState(true);
  const [selected, setSelected] = useState<string[]>([]);
  const [manualEmail, setManualEmail] = useState('');
  const [message, setMessage] = useState('');
  const [pushBeforeNotify, setPushBeforeNotify] = useState(!isPublished);
  const [formError, setFormError] = useState('');
  const [submitting, setSubmitting] = useState(false);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape' && !submitting) onClose();
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [onClose, submitting]);

  useEffect(() => {
    let active = true;
    setLoadingAuthors(true);
    setAuthorsError('');
    void notificationsApi
      .getAuthors(repo)
      .then((res) => {
        if (!active) return;
        setAuthors(res.authors);
        setUserEmail(res.user_email);
      })
      .catch((e) => {
        if (active) {
          setAuthors([]);
          setAuthorsError(e instanceof Error ? e.message : 'Failed to load repository authors');
        }
      })
      .finally(() => {
        if (active) setLoadingAuthors(false);
      });
    return () => {
      active = false;
    };
  }, [repo]);

  const charCount = useMemo(() => Array.from(message).length, [message]);
  const tooLong = charCount > MAX_MESSAGE_CHARS;

  const toggleEmail = (email: string) => {
    const lower = email.toLowerCase();
    setSelected((prev) =>
      prev.some((e) => e.toLowerCase() === lower)
        ? prev.filter((e) => e.toLowerCase() !== lower)
        : [...prev, email],
    );
    setFormError('');
  };

  const addManual = () => {
    const trimmed = manualEmail.trim();
    if (!trimmed) return;
    if (!EMAIL_RE.test(trimmed)) {
      setFormError('Enter a valid email address.');
      return;
    }
    const lower = trimmed.toLowerCase();
    if (!selected.some((e) => e.toLowerCase() === lower)) {
      setSelected((prev) => [...prev, trimmed]);
    }
    setManualEmail('');
    setFormError('');
  };

  const handleSubmit = async () => {
    if (selected.length === 0) {
      setFormError('Select at least one recipient.');
      return;
    }
    if (tooLong) {
      setFormError(`Message exceeds ${MAX_MESSAGE_CHARS} characters.`);
      return;
    }
    setSubmitting(true);
    setFormError('');
    try {
      await onSubmit(selected, message, pushBeforeNotify);
      onClose();
    } catch (e) {
      const msg = e instanceof Error ? e.message : String(e);
      setFormError(msg);
    } finally {
      setSubmitting(false);
    }
  };

  const showNamespaceHint =
    formError.toLowerCase().includes('hook') ||
    formError.toLowerCase().includes('rejected') ||
    formError.toLowerCase().includes('remote');

  return (
    <div
      className="gw-card gw-stack"
      role="dialog"
      aria-modal="true"
      aria-label="Notify Teammates"
      style={{ borderColor: 'var(--gw-accent)' }}
    >
      <div className="gw-between">
        <div style={{ fontWeight: 600, color: 'var(--gw-fg-strong)' }}>Notify Teammates</div>
        <span className="gw-badge">{branch}</span>
      </div>

      {!loadingAuthors && !userEmail && (
        <div className="gw-warn-banner">
          Git user.email is not configured in this repository. Add an alias in Settings or configure git user.email.
        </div>
      )}

      <div className="gw-stack" style={{ gap: 6 }}>
        <span className="gw-muted">
          Recipients (select from git log or add email):
        </span>
        {loadingAuthors ? (
          <div className="gw-muted">Loading repository authors...</div>
        ) : authorsError ? (
          <div className="gw-error-text">{authorsError}</div>
        ) : authors.length === 0 ? (
          <div className="gw-muted">No commit authors found — add email manually below.</div>
        ) : (
          <div
            className="gw-stack"
            style={{ maxHeight: 110, overflowY: 'auto', gap: 3, padding: '2px 0' }}
          >
            {authors.map((a) => {
              const checked = selected.some((e) => e.toLowerCase() === a.email.toLowerCase());
              const isSelf = userEmail && a.email.toLowerCase() === userEmail.toLowerCase();
              return (
                <label
                  key={a.email}
                  className="gw-row"
                  style={{ fontSize: 12, cursor: 'pointer', gap: 6 }}
                >
                  <input
                    type="checkbox"
                    checked={checked}
                    disabled={busy || submitting}
                    onChange={() => toggleEmail(a.email)}
                  />
                  <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                    {a.name} &lt;{a.email}&gt;{isSelf ? ' (you)' : ''}
                  </span>
                </label>
              );
            })}
          </div>
        )}
      </div>

      <div className="gw-row">
        <input
          className="gw-input"
          placeholder="teammate@company.com"
          value={manualEmail}
          disabled={busy || submitting}
          onChange={(e) => setManualEmail(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === 'Enter') {
              e.preventDefault();
              addManual();
            }
          }}
        />
        <button
          type="button"
          className="gw-btn"
          disabled={busy || submitting || !manualEmail.trim()}
          onClick={addManual}
        >
          Add
        </button>
      </div>

      {selected.length > 0 && (
        <div className="gw-row" style={{ flexWrap: 'wrap' }}>
          {selected.map((email) => (
            <span
              key={email}
              className="gw-badge"
              style={{ display: 'inline-flex', gap: 4, alignItems: 'center', maxWidth: '100%', overflow: 'hidden' }}
            >
              <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>{email}</span>
              <button
                type="button"
                style={{ background: 'none', border: 'none', color: 'inherit', cursor: 'pointer', padding: '2px 4px' }}
                onClick={() => toggleEmail(email)}
                title={`Remove ${email}`}
                aria-label={`Remove ${email}`}
              >
                ×
              </button>
            </span>
          ))}
        </div>
      )}

      <div className="gw-stack" style={{ gap: 4 }}>
        <div className="gw-between">
          <span className="gw-muted">Optional note:</span>
          <span className={tooLong ? 'gw-error-text' : 'gw-muted'}>
            {charCount} / {MAX_MESSAGE_CHARS}
          </span>
        </div>
        <textarea
          className="gw-textarea"
          rows={2}
          placeholder="e.g. Ready for review, updated API spec..."
          value={message}
          disabled={busy || submitting}
          onChange={(e) => setMessage(e.target.value)}
        />
      </div>

      {formError && (
        <div className="gw-error-text">
          <div>{formError}</div>
          {showNamespaceHint && (
            <div className="gw-muted" style={{ marginTop: 4 }}>
              Tip: If your Git host blocks custom refs, switch Ref Namespace to refs/notes/git-widget in Settings.
            </div>
          )}
        </div>
      )}

      <label className="gw-row" style={{ fontSize: 12, cursor: 'pointer' }}>
        <input
          type="checkbox"
          checked={pushBeforeNotify}
          disabled={busy || submitting}
          onChange={(e) => setPushBeforeNotify(e.target.checked)}
        />
        <span>
          {!isPublished
            ? 'Publish & push before notifying'
            : ahead > 0
              ? `Push before notifying (↑${ahead})`
              : 'Push before notifying'}
        </span>
      </label>

      <div className="gw-row" style={{ justifyContent: 'flex-end' }}>
        <button type="button" className="gw-btn" disabled={submitting} onClick={onClose}>
          Cancel
        </button>
        <button
          type="button"
          className="gw-btn gw-btn-primary"
          disabled={busy || submitting || selected.length === 0 || tooLong}
          onClick={() => void handleSubmit()}
        >
          {submitting
            ? 'Sending...'
            : pushBeforeNotify
              ? !isPublished
                ? 'Publish & Notify'
                : 'Push & Notify'
              : 'Send Notification'}
        </button>
      </div>
    </div>
  );
}
