//! Identifier and timestamp helpers.
//!
//! The Python control plane identifies agents and threads with ULIDs
//! (`agents.agent_id`, `threads.thread_id`, both `TEXT`), so the Rust side must
//! mint the same shape: 26 characters, Crockford base32, lexicographically
//! sortable by creation time.

/// New ULID, uppercase Crockford base32, e.g. `01JD3ZK8Q9V6M2WQ4S7T1B5XHC`.
pub fn new_ulid() -> String {
    ulid::Ulid::new().to_string()
}

/// Random Crockford base32 id of `length` characters, e.g. `K3M9QX`.
///
/// `infra/utils/ulid.py::new_short_id` uses the same alphabet for knowledge-base
/// ids; the random tail of a ULID is exactly that alphabet, so no second RNG is
/// needed.
pub fn new_short_id(length: usize) -> String {
    let ulid = new_ulid();
    let chars: Vec<char> = ulid.chars().collect();
    let take = length.min(chars.len());
    chars[chars.len() - take..].iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, UNIX_EPOCH};

    #[test]
    fn new_ulids_are_26_parsable_chars() {
        let first = new_ulid();
        let second = new_ulid();
        assert_eq!(first.len(), 26);
        assert_eq!(second.len(), 26);
        assert_ne!(first, second, "two fresh ULIDs must differ");
        assert!(ulid::Ulid::from_string(&first).is_ok());
        assert!(ulid::Ulid::from_string(&second).is_ok());
    }

    #[test]
    fn short_ids_use_the_crockford_alphabet() {
        let id = new_short_id(6);
        assert_eq!(id.len(), 6);
        assert!(
            id.chars()
                .all(|ch| "0123456789ABCDEFGHJKMNPQRSTVWXYZ".contains(ch)),
            "{id}"
        );
        assert_ne!(id, new_short_id(6));
    }

    #[test]
    fn later_timestamps_sort_lexicographically_later() {
        // Explicit timestamps: the random tail decides ordering inside one
        // millisecond, so a wall-clock based assertion would be flaky.
        let base = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let earlier = ulid::Ulid::from_datetime(base).to_string();
        let later = ulid::Ulid::from_datetime(base + Duration::from_millis(1)).to_string();
        assert!(earlier < later, "{earlier} should sort before {later}");
    }
}
