import type { NotificationsSnapshot, RepoAuthorsResponse } from '../types';
import { request } from '../utils/http';

export const notificationsApi = {
  getSnapshot: () => request<NotificationsSnapshot>('./api/notifications'),

  poll: (repo?: string) =>
    request<NotificationsSnapshot>('./api/notifications/poll', {
      method: 'POST',
      body: JSON.stringify({ repo: repo || null }),
    }),

  getAuthors: (repo: string) =>
    request<RepoAuthorsResponse>(`./api/notifications/authors?repo=${encodeURIComponent(repo)}`),

  send: (payload: {
    repo: string;
    remote?: string;
    branch: string;
    to: string[];
    message: string;
  }) =>
    request<{ id: string }>('./api/notifications/send', {
      method: 'POST',
      body: JSON.stringify(payload),
    }),

  ack: (payload: {
    repo: string;
    remote?: string;
    ping_id: string;
    status: 'seen' | 'done';
    reply?: string | null;
  }) =>
    request<{ ping_id: string; status: string }>('./api/notifications/ack', {
      method: 'POST',
      body: JSON.stringify(payload),
    }),

  deletePing: (payload: { repo: string; remote?: string; ping_id: string }) =>
    request<{ ok: boolean; deleted_acks: number }>('./api/notifications/delete', {
      method: 'POST',
      body: JSON.stringify(payload),
    }),

  reportFocus: (focused: boolean, isMobile: boolean, activeRepo?: string) =>
    request<{ ok: boolean }>('./api/notifications/focus', {
      method: 'POST',
      body: JSON.stringify({
        focused,
        is_mobile: isMobile,
        active_repo: activeRepo || null,
      }),
    }),
};
