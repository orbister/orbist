#[must_use]
pub fn admit(spent: Option<u64>, limit: u64) -> bool {
    #[cfg(not(kani))]
    orbist_trace::skip!("Pure spending arithmetic, the coordinator records holds and releases");
    spent.is_some_and(|value| value < limit)
}

#[must_use]
pub fn add(total: Option<u64>, receipt: Option<u64>) -> Option<u64> {
    #[cfg(not(kani))]
    orbist_trace::skip!("Pure spending arithmetic, the coordinator records holds and releases");
    Some(total?.saturating_add(receipt?))
}

#[must_use]
pub fn release(limit: u64, spent: Option<u64>, expected: u64, shown: u64) -> Option<u64> {
    #[cfg(not(kani))]
    orbist_trace::skip!("Pure spending arithmetic, the coordinator records holds and releases");
    if limit != expected || spent != Some(shown) || shown < limit || limit == 0 {
        return None;
    }
    shown.checked_add(limit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_receipts_overflow_and_stale_grants_fail_closed() {
        assert!(!admit(add(Some(10), None), 20));
        assert!(!admit(add(Some(u64::MAX), Some(1)), u64::MAX));
        assert_eq!(release(10, Some(12), 10, 12), Some(22));
        assert_eq!(release(22, Some(12), 10, 12), None);
        assert_eq!(release(10, None, 10, 12), None);
    }
}

#[cfg(kani)]
mod proofs {
    use super::*;

    #[kani::proof]
    fn admission() {
        #[cfg(not(kani))]
        orbist_trace::skip!("Pure spending arithmetic, the coordinator records holds and releases");
        let spent: Option<u64> = kani::any();
        let limit: u64 = kani::any();
        assert_eq!(admit(spent, limit), matches!(spent,Some(s) if s < limit));
    }

    #[kani::proof]
    fn total_with_unknowns() {
        #[cfg(not(kani))]
        orbist_trace::skip!("Pure spending arithmetic, the coordinator records holds and releases");
        let a: Option<u64> = kani::any();
        let b: Option<u64> = kani::any();
        match (a, b) {
            (Some(x), Some(y)) => assert!(add(a, b).is_some_and(|v| v >= x && v >= y)),
            _ => assert!(add(a, b).is_none()),
        }
    }

    #[kani::proof]
    fn release_once() {
        #[cfg(not(kani))]
        orbist_trace::skip!("Pure spending arithmetic, the coordinator records holds and releases");
        let limit: u64 = kani::any();
        let spent: Option<u64> = kani::any();
        let shown: u64 = kani::any();
        if let Some(next) = release(limit, spent, limit, shown) {
            assert!(admit(spent, next));
            assert!(release(next, spent, limit, shown).is_none());
        }
    }
}
