export interface NotificationParticipant {
  name: string;
  email: string;
}

export interface RecipientAckView {
  email: string;
  status: 'pending' | 'seen' | 'done';
  reply: string | null;
  updated_at: string | null;
}

export interface NotificationItem {
  id: string;
  repo_path: string;
  repo_name: string;
  branch: string;
  from: NotificationParticipant;
  to: string[];
  message: string;
  created_at: string;
  my_status: 'new' | 'seen' | 'done' | null;
  recipients: RecipientAckView[];
}

export interface NotificationsSnapshot {
  inbox: NotificationItem[];
  sent: NotificationItem[];
  unread_count: number;
  repos_missing_email: string[];
  last_polled_at: string | null;
}

export interface RepoAuthor {
  name: string;
  email: string;
}

export interface RepoAuthorsResponse {
  authors: RepoAuthor[];
  user_email: string | null;
}
