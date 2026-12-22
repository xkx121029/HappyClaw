//! Identity for the single-user local host.
//!
//! HappyClaw has no login: every request is served as the one local owner.
//! This crate is the single place that maps "the user" to a `users` row so the
//! legacy `user_id` columns and foreign keys stay valid, mirroring
//! `infra/users/owner.py`.

pub mod owner;
pub mod permissions;

pub use owner::{me_payload, resolve_owner, LocalOwner};

use std::time::SystemTime;

/// Compare two secrets without leaking length or prefix timing.
///
/// Python uses `secrets.compare_digest`; this is the equivalent primitive (the
/// length check is intentionally separate because the comparison itself cannot
/// hide the length of a configured secret).
pub fn secret_eq(left: &str, right: &str) -> bool {
    let (left, right) = (left.as_bytes(), right.as_bytes());
    if left.len() != right.len() {
        return false;
    }
    let mut diff = 0u8;
    for (a, b) in left.iter().zip(right.iter()) {
        diff |= a ^ b;
    }
    diff == 0
}

/// Epoch seconds; kept here so `hc-auth` has no clock dependency beyond std.
pub fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_comparison_handles_length_and_prefix() {
        assert!(secret_eq("abc", "abc"));
        assert!(!secret_eq("abc", "abd"));
        assert!(!secret_eq("abc", "ab"));
        assert!(!secret_eq("", "x"));
    }
}
