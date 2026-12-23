//! How long an exchange may take, from the request options a caller set (decision 0075, section
//! 3): the node tells its edge a rule's wait, and the edge sets it on its client as
//! `first-byte-timeout` and `between-bytes-timeout`.

/// How long a request may take from connecting to the end of its answer when no option says
/// otherwise, in ns: past the node's own 30 s for an answer (decision 0067, section 13.4), so the
/// node's `504` comes first.
pub(crate) const REQUEST_NS: u64 = 40_000_000_000;
/// The longest timeout an option may set, in ns: the longest wait an out rule may name, 600 s.
pub(crate) const MOST_NS: u64 = 600_000_000_000;
/// What an exchange is given past the longer of its two timeouts, in ns, so that the node's own
/// deadline (the rule's wait) passes first.
pub(crate) const PAST_NS: u64 = 10_000_000_000;

/// Whether a timeout option may be set to `ns`: cleared, or from 1 ns to [`MOST_NS`].
pub(crate) fn settable(ns: Option<u64>) -> bool {
    ns.is_none_or(|n| (1..=MOST_NS).contains(&n))
}

/// The deadline of a whole exchange, in ns, from its options: [`REQUEST_NS`], or the longer of the
/// two timeouts and [`PAST_NS`] more, whichever is longer.
pub(crate) fn exchange_ns(first_byte: Option<u64>, between_bytes: Option<u64>) -> u64 {
    let longest = first_byte.max(between_bytes).unwrap_or(0).min(MOST_NS);
    REQUEST_NS.max(longest.saturating_add(PAST_NS))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_setters_take_up_to_the_longest_wait() {
        assert!(settable(None));
        assert!(settable(Some(1)));
        assert!(settable(Some(MOST_NS)));
        assert!(!settable(Some(0)));
        assert!(!settable(Some(MOST_NS + 1)));
        assert!(!settable(Some(u64::MAX)));
    }

    #[test]
    fn the_exchange_outlasts_the_longer_timeout() {
        assert_eq!(exchange_ns(None, None), REQUEST_NS);
        // A wait under 30 s keeps today's 40 s.
        assert_eq!(exchange_ns(Some(5_000_000_000), None), REQUEST_NS);
        // A rule's 300 s: the exchange ends 10 s after it, so the node's 504 is first.
        let wait = 300_000_000_000;
        assert_eq!(exchange_ns(Some(wait), Some(wait)), wait + PAST_NS);
        assert_eq!(exchange_ns(None, Some(wait)), wait + PAST_NS);
        assert_eq!(exchange_ns(Some(u64::MAX), None), MOST_NS + PAST_NS);
    }
}
