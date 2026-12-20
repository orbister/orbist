use std::cmp::Reverse;

#[cfg_attr(kani, derive(kani::Arbitrary))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quota {
    Unknown,
    Stale(u64),
    Fresh(u64),
}

#[derive(Debug, Clone, Copy)]
pub struct Subscription<'a> {
    pub account: &'a str,
    pub quota: Quota,
    pub resets_in: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shortage {
    pub demand: u64,
    pub resets_in: Option<u64>,
}

pub fn plan<'a>(demand: u64, subscriptions: &[Subscription<'a>]) -> Result<&'a str, Shortage> {
    subscriptions
        .iter()
        .filter(|known| matches!(known.quota, Quota::Fresh(left) if left >= demand))
        .min_by_key(|known| {
            let headroom = match known.quota {
                Quota::Fresh(left) | Quota::Stale(left) => left,
                Quota::Unknown => 0,
            };
            (
                known.resets_in.unwrap_or(u64::MAX),
                Reverse(headroom),
                known.account,
            )
        })
        .map(|known| known.account)
        .ok_or_else(|| Shortage {
            demand,
            resets_in: subscriptions
                .iter()
                .filter(|known| matches!(known.quota, Quota::Fresh(_)))
                .filter_map(|known| known.resets_in)
                .min(),
        })
}

#[must_use]
pub fn estimate(samples: &[u64], threshold: usize, fallback: u64) -> u64 {
    if samples.len() < threshold {
        return fallback;
    }
    let mut ordered = samples.to_vec();
    ordered.sort_unstable();
    ordered.get(ordered.len() / 2).copied().unwrap_or(fallback)
}

#[cfg(kani)]
mod proofs {
    #![allow(non_snake_case)]

    use super::*;

    #[kani::proof]
    #[kani::unwind(4)]
    fn plan__only_a_fresh_sufficient_subscription_is_chosen() {
        let demand: u64 = kani::any();
        let subs = [
            Subscription {
                account: "a",
                quota: kani::any(),
                resets_in: kani::any(),
            },
            Subscription {
                account: "b",
                quota: kani::any(),
                resets_in: kani::any(),
            },
        ];
        let result = super::plan(demand, &subs);
        kani::cover!(result.is_ok());
        kani::cover!(result.is_err());
        match result {
            Ok(chosen) => {
                let ok = |s: &Subscription<'_>| {
                    s.account == chosen && matches!(s.quota, Quota::Fresh(left) if left >= demand)
                };
                assert!(ok(&subs[0]) || ok(&subs[1]));
            }
            Err(shortage) => {
                assert_eq!(shortage.demand, demand);
                let confirmed = |s: &Subscription<'_>| match s.quota {
                    Quota::Fresh(_) => s.resets_in,
                    _ => None,
                };
                let soonest = match (confirmed(&subs[0]), confirmed(&subs[1])) {
                    (Some(a), Some(b)) => Some(a.min(b)),
                    (a, b) => a.or(b),
                };
                kani::cover!(soonest.is_some());
                kani::cover!(soonest.is_none());
                assert_eq!(shortage.resets_in, soonest);
                for s in &subs {
                    assert!(!matches!(s.quota, Quota::Fresh(left) if left >= demand));
                }
            }
        }
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn plan__soonest_reset_wins_among_sufficient() {
        let demand: u64 = kani::any();
        let a = Subscription {
            account: "a",
            quota: Quota::Fresh(kani::any()),
            resets_in: kani::any(),
        };
        let b = Subscription {
            account: "b",
            quota: Quota::Fresh(kani::any()),
            resets_in: kani::any(),
        };
        let (Quota::Fresh(la), Quota::Fresh(lb)) = (a.quota, b.quota) else {
            return;
        };
        kani::assume(la >= demand && lb >= demand);
        let key = |s: &Subscription<'_>| s.resets_in.unwrap_or(u64::MAX);
        kani::assume(key(&a) < key(&b));
        kani::cover!(true);
        assert_eq!(super::plan(demand, &[a, b]), Ok("a"));
        assert_eq!(super::plan(demand, &[b, a]), Ok("a"));
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn plan__equal_resets_prefer_more_quota_then_account_id() {
        let demand = u64::from(kani::any::<u8>());
        let left = u64::from(kani::any::<u8>());
        let right = u64::from(kani::any::<u8>());
        kani::assume(left >= demand && right >= demand);
        kani::cover!(left == right);
        kani::cover!(left < right);
        kani::cover!(left > right);
        let resets_in = kani::any();
        let a = Subscription {
            account: "a",
            quota: Quota::Fresh(left),
            resets_in,
        };
        let b = Subscription {
            account: "b",
            quota: Quota::Fresh(right),
            resets_in,
        };
        let expected = if left >= right { "a" } else { "b" };
        assert_eq!(super::plan(demand, &[a, b]), Ok(expected));
        assert_eq!(super::plan(demand, &[b, a]), Ok(expected));
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn plan__stale_and_unknown_quota_never_count() {
        let demand: u64 = kani::any();
        let stale = Subscription {
            account: "a",
            quota: Quota::Stale(kani::any()),
            resets_in: kani::any(),
        };
        let unknown = Subscription {
            account: "b",
            quota: Quota::Unknown,
            resets_in: kani::any(),
        };
        let result = super::plan(demand, &[stale, unknown]);
        assert_eq!(
            result,
            Err(Shortage {
                demand,
                resets_in: None
            })
        );
    }

    #[kani::proof]
    #[kani::unwind(6)]
    fn estimate__falls_back_below_threshold() {
        let samples: [u64; 3] = kani::any();
        let threshold: usize = kani::any();
        let fallback: u64 = kani::any();
        kani::assume(threshold > 3);
        kani::cover!(true);
        assert_eq!(super::estimate(&samples, threshold, fallback), fallback);
    }

    #[kani::proof]
    #[kani::unwind(6)]
    fn estimate__is_the_median_sample_once_enough_samples_exist() {
        let samples: [u64; 3] = kani::any();
        let threshold: usize = kani::any();
        let fallback: u64 = kani::any();
        kani::assume(threshold <= 3);
        kani::cover!(true);
        let got = super::estimate(&samples, threshold, fallback);
        assert!(samples.contains(&got));
        let at_most = samples.iter().filter(|s| **s <= got).count();
        let at_least = samples.iter().filter(|s| **s >= got).count();
        assert!(at_most >= 2);
        assert!(at_least >= 2);
    }

    #[kani::proof]
    #[kani::unwind(6)]
    fn estimate__no_samples_fall_back_whatever_the_threshold() {
        let threshold: usize = kani::any();
        let fallback: u64 = kani::any();
        assert_eq!(super::estimate(&[], threshold, fallback), fallback);
    }
}
