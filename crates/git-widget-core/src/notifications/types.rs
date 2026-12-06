//! Data types, constants, and validation helpers for pure-Git team notifications.

use crate::error::{CoreError, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const DEFAULT_REF_NAMESPACE: &str = "refs/git-widget";
pub const FALLBACK_REF_NAMESPACE: &str = "refs/notes/git-widget";
pub const MAX_TEXT_CHARS: usize = 500;
pub const MAX_NOTIFICATION_REFS: usize = 500;
pub const MAX_NOTIFICATION_BLOB_BYTES: usize = 16 * 1024;
pub const DEFAULT_POLL_TIMEOUT_SECS: u64 = 8;
pub const TTL_DONE_SECS: i64 = 14 * 86_400;
pub const TTL_ANY_SECS: i64 = 30 * 86_400;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Participant {
    pub name: String,
    pub email: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PingPayload {
    #[serde(default = "default_schema_version")]
    pub version: u8,
    pub id: String,
    pub from: Participant,
    pub to: Vec<String>,
    pub branch: String,
    pub message: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum AckStatus {
    Seen,
    Done,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AckPayload {
    #[serde(default = "default_schema_version")]
    pub version: u8,
    pub ping_id: String,
    pub by: Participant,
    pub status: AckStatus,
    #[serde(default)]
    pub reply: Option<String>,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RepoAuthor {
    pub name: String,
    pub email: String,
}

#[derive(Debug, Clone, Default)]
pub struct LocalNotifications {
    pub pings: Vec<PingPayload>,
    pub acks: Vec<AckPayload>,
}

#[derive(Debug, Clone)]
pub struct SendPingRequest {
    pub to: Vec<String>,
    pub branch: String,
    pub message: String,
}

#[derive(Debug, Clone)]
pub struct AckRequest {
    pub ping_id: String,
    pub status: AckStatus,
    pub reply: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct GcStats {
    pub deleted_pings: usize,
    pub deleted_acks: usize,
}

fn default_schema_version() -> u8 {
    1
}

/// Validates and normalizes the custom ref namespace to one of the sanctioned prefixes.
pub fn normalize_namespace(ns: &str) -> Result<&'static str> {
    match ns.trim().trim_end_matches('/') {
        "" | DEFAULT_REF_NAMESPACE => Ok(DEFAULT_REF_NAMESPACE),
        FALLBACK_REF_NAMESPACE => Ok(FALLBACK_REF_NAMESPACE),
        other => Err(CoreError::InvalidInput(format!(
            "unsupported notification_ref_namespace '{other}': expected '{DEFAULT_REF_NAMESPACE}' or '{FALLBACK_REF_NAMESPACE}'"
        ))),
    }
}

/// Computes deterministic 16-char lowercase hex hash for an email address.
pub fn recipient_hash(email: &str) -> String {
    let normalized = email.trim().to_ascii_lowercase();
    let digest = Sha256::digest(normalized.as_bytes());
    let mut out = String::with_capacity(16);
    for byte in &digest[..8] {
        use std::fmt::Write as _;
        let _ = write!(out, "{byte:02x}");
    }
    out
}

/// Validates a ULID / ping_id token to prevent ref injection or path traversal.
pub fn validate_ping_id(id: &str) -> Result<()> {
    if id.is_empty() || id.len() > 64 || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
        return Err(CoreError::InvalidInput(format!("invalid ping_id: '{id}'")));
    }
    Ok(())
}

/// Validates optional message/reply text length in Unicode scalar values.
pub fn validate_text_limit(text: &str, field: &str) -> Result<()> {
    let count = text.chars().count();
    if count > MAX_TEXT_CHARS {
        return Err(CoreError::InvalidInput(format!(
            "{field} exceeds maximum length of {MAX_TEXT_CHARS} characters (got {count})"
        )));
    }
    Ok(())
}

/// Normalizes and deduplicates recipient email list; requires at least 1 recipient.
pub fn normalize_recipients(raw: &[String]) -> Result<Vec<String>> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for item in raw {
        let trimmed = item.trim();
        if trimmed.is_empty() {
            continue;
        }
        if !trimmed.contains('@') || trimmed.chars().any(char::is_whitespace) {
            return Err(CoreError::InvalidInput(format!(
                "invalid recipient email: '{trimmed}'"
            )));
        }
        let lower = trimmed.to_ascii_lowercase();
        if seen.insert(lower) {
            out.push(trimmed.to_string());
        }
    }
    if out.is_empty() {
        return Err(CoreError::InvalidInput(
            "at least one recipient email is required".to_string(),
        ));
    }
    Ok(out)
}
