//! Zero-dependency ULID generator, UTC RFC3339 formatter/parser, and identity matching.

use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

const CROCKFORD: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

static LAST_MS_AND_SEQ: AtomicU64 = AtomicU64::new(0);
static ENTROPY_COUNTER: AtomicU64 = AtomicU64::new(0x9e37_79b9_7f4a_7c15);

/// Generates a 26-character lexicographically monotonic Crockford Base32 ULID.
pub fn generate_ulid() -> String {
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
        & 0xFFFF_FFFF_FFFF;

    // Pack 48-bit ms and 16-bit monotonic sequence into one AtomicU64 so rapid calls stay strictly ordered.
    let mut prev = LAST_MS_AND_SEQ.load(Ordering::Relaxed);
    let (ts_ms, seq) = loop {
        let prev_ms = prev >> 16;
        let prev_seq = prev & 0xFFFF;
        let (next_ms, next_seq) = if now_ms > prev_ms {
            (now_ms, 0u64)
        } else if prev_seq < 0xFFFF {
            (prev_ms, prev_seq + 1)
        } else {
            (prev_ms + 1, 0u64)
        };
        let next = (next_ms << 16) | next_seq;
        match LAST_MS_AND_SEQ.compare_exchange_weak(prev, next, Ordering::SeqCst, Ordering::Relaxed) {
            Ok(_) => break (next_ms, next_seq),
            Err(actual) => prev = actual,
        }
    };

    // Mix process id, sequence, and splitmix64 counter for the remaining 64 random bits.
    let seed = ENTROPY_COUNTER
        .fetch_add(0x9e37_79b9_7f4a_7c15, Ordering::Relaxed)
        ^ ((std::process::id() as u64).wrapping_mul(0xbf58_476d_1ce4_e5b9))
        ^ ts_ms.rotate_left(17);
    let rand64 = splitmix64(seed);

    let mut chars = [b'0'; 26];
    // 10 chars (50 bits, top 2 bits zero) encode 48-bit timestamp.
    let mut t = ts_ms;
    for i in (0..10).rev() {
        chars[i] = CROCKFORD[(t & 31) as usize];
        t >>= 5;
    }
    // 16 chars (80 bits) = 16-bit monotonic seq + 64-bit pseudo-random bits.
    let mut low = ((seq as u128) << 64) | (rand64 as u128);
    for i in (10..26).rev() {
        chars[i] = CROCKFORD[(low & 31) as usize];
        low >>= 5;
    }
    String::from_utf8(chars.to_vec()).expect("CROCKFORD is valid ASCII")
}

fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

/// Returns current Unix timestamp in seconds.
pub fn now_unix_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Formats Unix epoch seconds as UTC RFC3339 (`YYYY-MM-DDTHH:MM:SSZ`).
pub fn format_rfc3339_utc(unix_secs: i64) -> String {
    let days = unix_secs.div_euclid(86_400);
    let secs_of_day = unix_secs.rem_euclid(86_400);
    let hour = secs_of_day / 3600;
    let minute = (secs_of_day % 3600) / 60;
    let second = secs_of_day % 60;
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

/// Parses UTC RFC3339 (`YYYY-MM-DDTHH:MM:SSZ`, optional fractional seconds) into Unix epoch seconds.
pub fn parse_rfc3339_utc(s: &str) -> Option<i64> {
    let trimmed = s.trim();
    let base = trimmed.strip_suffix('Z')?;
    let (date_part, time_part) = base.split_once('T')?;
    let time_no_frac = time_part.split('.').next()?;
    let mut d = date_part.split('-');
    let year: i64 = d.next()?.parse().ok()?;
    let month: u32 = d.next()?.parse().ok()?;
    let day: u32 = d.next()?.parse().ok()?;
    if d.next().is_some() || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let mut t = time_no_frac.split(':');
    let hour: i64 = t.next()?.parse().ok()?;
    let minute: i64 = t.next()?.parse().ok()?;
    let second: i64 = t.next()?.parse().ok()?;
    if t.next().is_some() || !(0..=23).contains(&hour) || !(0..=59).contains(&minute) || !(0..=59).contains(&second) {
        return None;
    }
    let days = days_from_civil(year, month, day);
    Some(days * 86_400 + hour * 3600 + minute * 60 + second)
}

/// Howard Hinnant's civil-from-days algorithm (days since 1970-01-01).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    (year, m as u32, d as u32)
}

/// Howard Hinnant's days-from-civil algorithm (inverse of `civil_from_days`).
fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = y - if m <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let m = m as u64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + (d as u64) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + (doe as i64) - 719_468
}

/// Case-insensitive trimmed email match against `{repo_user_email} ∪ aliases`.
pub fn matches_identity(candidate_email: &str, repo_user_email: Option<&str>, aliases: &[String]) -> bool {
    let cand = candidate_email.trim();
    if cand.is_empty() {
        return false;
    }
    if let Some(primary) = repo_user_email {
        let p = primary.trim();
        if !p.is_empty() && cand.eq_ignore_ascii_case(p) {
            return true;
        }
    }
    aliases
        .iter()
        .map(|a| a.trim())
        .filter(|a| !a.is_empty())
        .any(|a| cand.eq_ignore_ascii_case(a))
}
