//! Snapshot aggregation and Toast event derivation for NotificationManager.

use super::toast::{NotifiedStore, ToastEvent};
use git_widget_core::{
    notifications::{
        format_rfc3339_utc, matches_identity, now_unix_secs, recipient_hash, AckPayload, AckStatus,
        Participant, PingPayload,
    },
    scanner::ScannerConfig,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecipientAckView {
    pub email: String,
    pub status: String, // "pending" | "seen" | "done"
    pub reply: Option<String>,
    pub updated_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NotificationItem {
    pub id: String,
    pub repo_path: String,
    pub repo_name: String,
    pub branch: String,
    pub from: Participant,
    pub to: Vec<String>,
    pub message: String,
    pub created_at: String,
    pub my_status: Option<String>, // "new" | "seen" | "done" for inbox items
    pub recipients: Vec<RecipientAckView>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct NotificationsSnapshot {
    pub inbox: Vec<NotificationItem>,
    pub sent: Vec<NotificationItem>,
    pub unread_count: usize,
    pub repos_missing_email: Vec<String>,
    pub last_polled_at: Option<String>,
}

#[derive(Debug, Clone)]
pub(crate) struct RepoCacheEntry {
    pub repo_name: String,
    pub user_email: Option<String>,
    pub pings: Vec<PingPayload>,
    pub acks: Vec<AckPayload>,
}

/// Builds sorted Inbox/Sent snapshot and collects new Toast events (persisting dedupe keys).
pub(crate) fn build_snapshot(
    cache: &HashMap<String, RepoCacheEntry>,
    cfg: &ScannerConfig,
    can_toast: bool,
    store: &mut NotifiedStore,
) -> (NotificationsSnapshot, Vec<ToastEvent>) {
    let mut inbox = Vec::new();
    let mut sent = Vec::new();
    let mut missing_email = Vec::new();
    let mut toasts_to_send = Vec::new();
    let mut store_dirty = false;

    for (repo_path, entry) in cache {
        if entry.user_email.is_none() {
            missing_email.push(entry.repo_name.clone());
        }
        for ping in &entry.pings {
            let ping_acks: Vec<&AckPayload> =
                entry.acks.iter().filter(|a| a.ping_id == ping.id).collect();
            let recipients = build_recipient_views(ping, &ping_acks);

            let is_recipient = ping
                .to
                .iter()
                .any(|e| matches_identity(e, entry.user_email.as_deref(), &cfg.email_aliases));
            let is_sender =
                matches_identity(&ping.from.email, entry.user_email.as_deref(), &cfg.email_aliases);

            if is_recipient {
                let my_ack = ping_acks.iter().find(|a| {
                    matches_identity(&a.by.email, entry.user_email.as_deref(), &cfg.email_aliases)
                });
                let my_status = match my_ack.map(|a| a.status) {
                    Some(AckStatus::Done) => "done",
                    Some(AckStatus::Seen) => "seen",
                    None => "new",
                };
                if my_status == "new" && can_toast {
                    let key = format!("ping:{}", ping.id);
                    if store.mark_if_new(&key) {
                        store_dirty = true;
                        toasts_to_send.push(ToastEvent {
                            key,
                            title: format!("{} · {}", entry.repo_name, ping.branch),
                            body: if ping.message.is_empty() {
                                format!("Ping from {}", ping.from.name)
                            } else {
                                format!("{}: {}", ping.from.name, ping.message)
                            },
                        });
                    }
                }
                inbox.push(NotificationItem {
                    id: ping.id.clone(),
                    repo_path: repo_path.clone(),
                    repo_name: entry.repo_name.clone(),
                    branch: ping.branch.clone(),
                    from: ping.from.clone(),
                    to: ping.to.clone(),
                    message: ping.message.clone(),
                    created_at: ping.created_at.clone(),
                    my_status: Some(my_status.to_string()),
                    recipients: recipients.clone(),
                });
            }

            if is_sender {
                for ack in &ping_acks {
                    let is_self_ack = matches_identity(
                        &ack.by.email,
                        entry.user_email.as_deref(),
                        &cfg.email_aliases,
                    );
                    if ack.status == AckStatus::Done && can_toast && !is_self_ack {
                        let key = format!("ack-done:{}:{}", ping.id, recipient_hash(&ack.by.email));
                        if store.mark_if_new(&key) {
                            store_dirty = true;
                            toasts_to_send.push(ToastEvent {
                                key,
                                title: format!("Done · {} ({})", entry.repo_name, ping.branch),
                                body: match &ack.reply {
                                    Some(r) => format!("{}: {r}", ack.by.name),
                                    None => format!("{} marked your ping as Done", ack.by.name),
                                },
                            });
                        }
                    }
                }
                sent.push(NotificationItem {
                    id: ping.id.clone(),
                    repo_path: repo_path.clone(),
                    repo_name: entry.repo_name.clone(),
                    branch: ping.branch.clone(),
                    from: ping.from.clone(),
                    to: ping.to.clone(),
                    message: ping.message.clone(),
                    created_at: ping.created_at.clone(),
                    my_status: None,
                    recipients,
                });
            }
        }
    }

    if store_dirty {
        store.save();
    }

    let cmp = |a: &NotificationItem, b: &NotificationItem| {
        b.created_at.cmp(&a.created_at).then_with(|| b.id.cmp(&a.id))
    };
    inbox.sort_by(cmp);
    sent.sort_by(cmp);
    missing_email.sort();
    missing_email.dedup();
    let unread_count = inbox
        .iter()
        .filter(|i| i.my_status.as_deref() == Some("new"))
        .count();

    (
        NotificationsSnapshot {
            inbox,
            sent,
            unread_count,
            repos_missing_email: missing_email,
            last_polled_at: Some(format_rfc3339_utc(now_unix_secs())),
        },
        toasts_to_send,
    )
}

fn build_recipient_views(ping: &PingPayload, ping_acks: &[&AckPayload]) -> Vec<RecipientAckView> {
    ping.to
        .iter()
        .map(|to_email| {
            let ack = ping_acks
                .iter()
                .find(|a| a.by.email.trim().eq_ignore_ascii_case(to_email.trim()));
            match ack {
                Some(a) => RecipientAckView {
                    email: to_email.clone(),
                    status: match a.status {
                        AckStatus::Seen => "seen".into(),
                        AckStatus::Done => "done".into(),
                    },
                    reply: a.reply.clone(),
                    updated_at: Some(a.updated_at.clone()),
                },
                None => RecipientAckView {
                    email: to_email.clone(),
                    status: "pending".into(),
                    reply: None,
                    updated_at: None,
                },
            }
        })
        .collect()
}
