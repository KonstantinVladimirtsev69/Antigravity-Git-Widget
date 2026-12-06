import type { useAppUpdater } from '../hooks/useAppUpdater';
import type { useClone } from '../hooks/useClone';
import type { useNotifications } from '../hooks/useNotifications';
import { RemoteModal, SettingsPanel } from '../Modals';
import type { NotificationItem, RepoInfo, ScannerConfig } from '../types';
import { CloneModal } from './CloneModal';
import { NotificationsModal } from './NotificationsModal';
import { NotifyModal } from './NotifyModal';
import { UpdateModal } from './UpdateModal';

interface AppModalsProps {
  updater: ReturnType<typeof useAppUpdater>;
  clone: ReturnType<typeof useClone>;
  notifications: ReturnType<typeof useNotifications>;
  showNotifyModal: boolean;
  currentBranch: string;
  isPublished: boolean;
  ahead: number;
  selectedRemote: string;
  showSettings: boolean;
  showRemoteForm: boolean;
  selectedRepo: string;
  existingRemotes: string[];
  repos: RepoInfo[];
  config: ScannerConfig;
  busy: boolean;
  onOpenNotify: () => void;
  onCloseNotify: () => void;
  onSubmitNotify: (recipients: string[], message: string, pushBeforeNotify: boolean) => Promise<void>;
  onFetchAndCheckoutNotification: (item: NotificationItem) => Promise<void>;
  onCloseSettings: () => void;
  onOpenUpdateFromSettings: () => void;
  onCloseRemote: () => void;
  onError: (msg: string) => void;
  onInitRepo: (path: string) => Promise<boolean>;
  onSaveConfig: (cfg: ScannerConfig) => Promise<void>;
  onAuthChanged: () => Promise<void>;
  onAddExistingRemote: (name: string, url: string) => Promise<void>;
  onCreateGithubRemote: (payload: {
    name: string;
    description: string;
    private: boolean;
    use_ssh: boolean;
    token?: string;
  }) => Promise<void>;
}

export function AppModals({
  updater,
  clone,
  notifications,
  showNotifyModal,
  currentBranch,
  isPublished,
  ahead,
  selectedRemote,
  showSettings,
  showRemoteForm,
  selectedRepo,
  existingRemotes,
  repos,
  config,
  busy,
  onOpenNotify,
  onCloseNotify,
  onSubmitNotify,
  onFetchAndCheckoutNotification,
  onCloseSettings,
  onOpenUpdateFromSettings,
  onCloseRemote,
  onError,
  onInitRepo,
  onSaveConfig,
  onAuthChanged,
  onAddExistingRemote,
  onCreateGithubRemote,
}: AppModalsProps) {
  const defaultCloneDir = config.last_clone_dir || config.roots[0] || 'C:\\Projects';

  return (
    <>
      {updater.modalOpen && updater.checkInfo && (
        <UpdateModal
          info={updater.checkInfo}
          status={updater.status}
          installing={updater.isInstalling}
          restartTimedOut={updater.restartTimedOut}
          reloadSuggested={updater.reloadSuggested}
          onInstall={() => void updater.startInstall()}
          onClose={updater.closeModal}
        />
      )}

      {clone.modalOpen && (
        <CloneModal
          status={clone.status}
          starting={clone.starting}
          cancelling={clone.cancelling}
          formError={clone.formError}
          defaultParentDir={defaultCloneDir}
          onStartClone={clone.startClone}
          onCancelClone={() => void clone.cancelClone()}
          onReset={clone.reset}
          onClose={clone.closeModal}
          onClearError={() => clone.setFormError('')}
        />
      )}

      {notifications.modalOpen && (
        <NotificationsModal
          snapshot={notifications.snapshot}
          polling={notifications.polling}
          busyId={notifications.busyId}
          canNotify={Boolean(selectedRepo && currentBranch && existingRemotes.length > 0)}
          onOpenNotify={onOpenNotify}
          onRefresh={() => void notifications.pollNow()}
          onMarkSeen={(r, id) => void notifications.markSeen(r, id)}
          onMarkDone={notifications.markDone}
          onDeletePing={notifications.deletePing}
          onFetchAndCheckout={onFetchAndCheckoutNotification}
          onClose={() => notifications.setModalOpen(false)}
        />
      )}

      {showNotifyModal && selectedRepo && currentBranch && (
        <NotifyModal
          repo={selectedRepo}
          branch={currentBranch}
          remote={selectedRemote || undefined}
          isPublished={isPublished}
          ahead={ahead}
          busy={busy}
          onSubmit={onSubmitNotify}
          onClose={onCloseNotify}
        />
      )}

      {showSettings && (
        <SettingsPanel
          config={config}
          busy={busy}
          currentVersion={updater.currentVersion}
          updateInfo={updater.checkInfo}
          checkingUpdates={updater.checking}
          updateCheckError={updater.manualError}
          onCheckUpdates={() => void updater.checkForUpdates()}
          onOpenUpdateModal={onOpenUpdateFromSettings}
          onClose={onCloseSettings}
          onInitRepo={onInitRepo}
          onSave={(cfg) => void onSaveConfig(cfg)}
        />
      )}

      {showRemoteForm && selectedRepo && (
        <RemoteModal
          defaultRepoName={
            repos.find((r) => r.path.toLowerCase() === selectedRepo.toLowerCase())?.name ??
            selectedRepo.split(/[\\/]/).pop() ??
            'new-repo'
          }
          existingRemotes={existingRemotes}
          hasSavedToken={Boolean(config.has_github_token)}
          busy={busy}
          onClose={onCloseRemote}
          onAuthChanged={onAuthChanged}
          onError={onError}
          onAddExisting={onAddExistingRemote}
          onCreateGithub={onCreateGithubRemote}
        />
      )}
    </>
  );
}
