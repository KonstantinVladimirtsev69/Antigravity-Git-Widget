import { Picker } from '../Picker';
import type { PickerOption } from '../Picker';
import { normalizeVersion } from '../hooks/useAppUpdater';
import type { RepoStatus } from '../types';

interface HeaderBarProps {
  selectedRepo: string;
  repoOptions: PickerOption[];
  status: RepoStatus | null;
  selectedRemote: string;
  githubUrl?: string | null;
  tab: 'flow' | 'diff';
  diffCount: number;
  busy: boolean;
  updateVersion?: string | null;
  updateInProgress?: boolean;
  cloneInProgress?: boolean;
  unreadNotifications?: number;
  onOpenUpdateModal?: () => void;
  onToggleCloneModal?: () => void;
  onToggleNotifications?: () => void;
  onSelectRepo: (val: string) => void;
  onRefresh: () => void;
  onToggleSettings: () => void;
  onSelectRemote: (val: string) => void;
  onToggleRemoteForm: () => void;
  onSwitchTab: (tab: 'flow' | 'diff') => void;
}

export function HeaderBar({
  selectedRepo,
  repoOptions,
  status,
  selectedRemote,
  githubUrl,
  tab,
  diffCount,
  busy,
  updateVersion,
  updateInProgress = false,
  cloneInProgress = false,
  unreadNotifications = 0,
  onOpenUpdateModal,
  onToggleCloneModal,
  onToggleNotifications,
  onSelectRepo,
  onRefresh,
  onToggleSettings,
  onSelectRemote,
  onToggleRemoteForm,
  onSwitchTab,
}: HeaderBarProps) {
  const badgeVersion = normalizeVersion(updateVersion);

  return (
    <>
      <div className="gw-row">
        <div style={{ flex: 1, minWidth: 0 }}>
          <Picker
            value={selectedRepo}
            options={repoOptions}
            searchable
            placeholder="Select repository..."
            onChange={onSelectRepo}
          />
        </div>
        {(badgeVersion || updateInProgress) && onOpenUpdateModal && (
          <button
            type="button"
            className="gw-badge gw-badge-ok"
            style={{ cursor: 'pointer', whiteSpace: 'nowrap', flexShrink: 0 }}
            onClick={onOpenUpdateModal}
            title={badgeVersion ? `Update to v${badgeVersion}` : 'Updating widget'}
          >
            {updateInProgress ? 'Updating...' : `Update v${badgeVersion}`}
          </button>
        )}
        {onToggleCloneModal && (
          <button
            type="button"
            className={`gw-btn${cloneInProgress ? ' gw-btn-primary' : ''}`}
            onClick={onToggleCloneModal}
            title="Clone repository"
          >
            {cloneInProgress ? 'Cloning...' : 'Clone'}
          </button>
        )}
        {onToggleNotifications && (
          <button
            type="button"
            className={`gw-btn${unreadNotifications > 0 ? ' gw-btn-primary' : ''}`}
            onClick={onToggleNotifications}
            title={
              unreadNotifications > 0
                ? `Team Notifications (${unreadNotifications} unread)`
                : 'Team Notifications'
            }
            aria-label={
              unreadNotifications > 0
                ? `Team Notifications (${unreadNotifications} unread)`
                : 'Team Notifications'
            }
          >
            🔔{unreadNotifications > 0 ? ` ${unreadNotifications}` : ''}
          </button>
        )}
        <button
          type="button"
          className="gw-btn"
          onClick={onRefresh}
          disabled={busy}
          title="Refresh repository status"
          aria-label="Refresh repository status"
        >
          ↻
        </button>
        <button
          type="button"
          className="gw-btn"
          onClick={onToggleSettings}
          title="Settings"
          aria-label="Settings"
        >
          ⚙
        </button>
      </div>

      {status && (
        <div className="gw-row">
          <div style={{ flex: 1, minWidth: 0 }}>
            <Picker
              value={selectedRemote}
              placeholder="No remote configured..."
              options={status.remotes.map((r) => ({ value: r, label: `remote: ${r}` }))}
              disabled={busy || status.remotes.length === 0}
              onChange={onSelectRemote}
            />
          </div>
          <button
            type="button"
            className="gw-btn"
            title="Add remote"
            onClick={onToggleRemoteForm}
          >
            +
          </button>
          {githubUrl && (
            <a
              className="gw-btn"
              style={{ textDecoration: 'none' }}
              href={githubUrl}
              target="_blank"
              rel="noreferrer"
              title="Open remote on GitHub"
            >
              ↗
            </a>
          )}
        </div>
      )}

      {status?.is_merging && (
        <div className="gw-row">
          <span className="gw-badge gw-badge-danger">CONFLICT</span>
        </div>
      )}

      <div className="gw-tabs">
        <button
          type="button"
          className={`gw-tab ${tab === 'flow' ? 'active' : ''}`}
          onClick={() => onSwitchTab('flow')}
        >
          Git Flow
        </button>
        <button
          type="button"
          className={`gw-tab ${tab === 'diff' ? 'active' : ''}`}
          onClick={() => onSwitchTab('diff')}
        >
          Diff Review {diffCount > 0 ? `(${diffCount})` : ''}
        </button>
      </div>
    </>
  );
}
