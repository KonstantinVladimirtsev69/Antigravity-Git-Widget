//! Hosting-agnostic team branch notifications & handoff over commit-backed Git refs.

pub mod gc;
pub mod git_exec;
pub mod transport;
pub mod types;
pub mod util;

pub use gc::{delete_ping_refs, run_ttl_gc};
pub use git_exec::{get_repo_user_email, has_any_remote, list_repo_authors, resolve_notification_remote};
pub use transport::{fetch_notification_refs, publish_ack, read_local_notifications, send_ping};
pub use types::{
    normalize_namespace, normalize_recipients, recipient_hash, validate_ping_id,
    validate_text_limit, AckPayload, AckRequest, AckStatus, GcStats, LocalNotifications,
    Participant, PingPayload, RepoAuthor, SendPingRequest, DEFAULT_POLL_TIMEOUT_SECS,
    DEFAULT_REF_NAMESPACE, FALLBACK_REF_NAMESPACE, MAX_TEXT_CHARS, TTL_ANY_SECS, TTL_DONE_SECS,
};
pub use util::{format_rfc3339_utc, generate_ulid, matches_identity, now_unix_secs, parse_rfc3339_utc};
