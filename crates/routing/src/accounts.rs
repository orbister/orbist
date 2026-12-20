use std::cmp::Reverse;

pub const UNCAPPED: u32 = u32::MAX;

#[cfg_attr(kani, derive(kani::Arbitrary))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Barrier {
    Disabled,
    SignedOut,
    OutOfScope,
    CoolingDown,
    HostIneligible,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountState<'a> {
    pub id: &'a str,
    pub barrier: Option<Barrier>,
    pub reserved_for_interactive: bool,
    pub active: u32,
    pub cap: u32,
    pub headroom: u32,
    pub burn: u32,
    pub resets_in: u64,
    pub local_holder: bool,
    pub warm: bool,
    pub priority: u32,
    pub last_used: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice<'a> {
    Auto,
    Pinned { account: &'a str, failover: bool },
}

#[cfg_attr(kani, derive(kani::Arbitrary))]
#[derive(Debug, Clone, Copy)]
pub struct AccountRequest {
    pub interactive: bool,
    pub demand: u64,
}

#[must_use]
pub fn eligible(account: &AccountState<'_>, request: AccountRequest, pinned: bool) -> bool {
    account.barrier.is_none()
        && account.active < account.cap
        && account.headroom > 0
        && u64::from(account.headroom) >= request.demand
        && (!account.reserved_for_interactive || request.interactive || pinned)
}

type RankKey<'a> = (
    u32,
    u64,
    u8,
    u8,
    u32,
    Reverse<u32>,
    u64,
    Reverse<u32>,
    &'a str,
);

fn rank_key<'a>(account: &AccountState<'a>) -> RankKey<'a> {
    orbist_trace::skip!("Pure sort key recalculated for each account comparison");
    (
        account.burn,
        account.resets_in,
        u8::from(!account.local_holder),
        u8::from(!account.warm),
        account.active,
        Reverse(account.priority),
        account.last_used,
        Reverse(account.headroom),
        account.id,
    )
}

#[must_use]
pub fn rank_accounts<'a>(
    accounts: &[AccountState<'a>],
    request: AccountRequest,
    choice: Choice<'_>,
) -> Vec<&'a str> {
    orbist_trace::skip!("Orders eligible accounts without assigning one");
    let fitting = crate::ranked_by(
        accounts,
        |account| {
            let matches = match choice {
                Choice::Auto => eligible(account, request, false),
                Choice::Pinned { account: pin, .. } => {
                    account.id == pin && eligible(account, request, true)
                }
            };
            matches.then_some(account)
        },
        |a, b| rank_key(a).cmp(&rank_key(b)),
    );
    let mut ids = Vec::with_capacity(fitting.len());
    for account in fitting {
        ids.push(account.id);
    }
    ids
}

#[must_use]
pub fn widest_sibling<'a>(
    accounts: &[AccountState<'a>],
    request: AccountRequest,
    exhausted: &str,
) -> Option<&'a str> {
    accounts
        .iter()
        .filter(|account| account.id != exhausted && eligible(account, request, false))
        .max_by_key(|account| (account.headroom, Reverse(account.id)))
        .map(|account| account.id)
}

#[test]
fn spread_thirty_launches() {
    let mut accounts = ["c", "a", "b"].map(|id| AccountState {
        id,
        barrier: None,
        reserved_for_interactive: false,
        active: 0,
        cap: 30,
        headroom: 100,
        burn: 0,
        resets_in: 1,
        local_holder: true,
        warm: false,
        priority: 0,
        last_used: 0,
    });
    for i in 0..30 {
        let ranked = rank_accounts(
            &accounts,
            AccountRequest {
                interactive: false,
                demand: 1,
            },
            Choice::Auto,
        );
        let id = ranked[0].to_owned();
        assert_eq!(id, ["a", "b", "c"][i % 3]);
        accounts.iter_mut().find(|a| a.id == id).unwrap().active += 1;
    }
    assert!(accounts.iter().all(|a| a.active == 10));
}

#[cfg(kani)]
mod proofs {
    #![allow(non_snake_case)]

    use super::*;
    use std::cmp::Ordering;

    fn account(id: &'static str) -> AccountState<'static> {
        AccountState {
            id,
            barrier: kani::any(),
            reserved_for_interactive: kani::any(),
            active: kani::any(),
            cap: kani::any(),
            headroom: kani::any(),
            burn: kani::any(),
            resets_in: kani::any(),
            local_holder: kani::any(),
            warm: kani::any(),
            priority: kani::any(),
            last_used: kani::any(),
        }
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn eligible__never_with_a_barrier_or_without_room() {
        let a = account("a");
        let request: AccountRequest = kani::any();
        let pinned: bool = kani::any();
        if super::eligible(&a, request, pinned) {
            assert!(a.barrier.is_none());
            assert!(a.active < a.cap);
            assert!(a.headroom > 0);
            assert!(u64::from(a.headroom) >= request.demand);
            assert!(!a.reserved_for_interactive || request.interactive || pinned);
        }
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn eligible__a_free_account_with_room_is_eligible() {
        let mut a = account("a");
        let request: AccountRequest = kani::any();
        a.barrier = None;
        kani::assume(a.active < a.cap);
        kani::assume(a.headroom > 0 && u64::from(a.headroom) >= request.demand);
        kani::cover!(a.reserved_for_interactive);
        assert!(super::eligible(&a, request, true));
        if !a.reserved_for_interactive {
            assert!(super::eligible(&a, request, false));
        }
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn eligible__pinning_or_interactive_only_widens_and_reserve_blocks_background() {
        let a = account("a");
        let request: AccountRequest = kani::any();
        if super::eligible(&a, request, false) {
            assert!(super::eligible(&a, request, true));
        }
        let background = AccountRequest {
            interactive: false,
            ..request
        };
        if a.reserved_for_interactive {
            assert!(!super::eligible(&a, background, false));
        }
        if super::eligible(&a, background, false) {
            assert!(super::eligible(&a, request, false));
        }
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn rank_key__lower_burn_ranks_first_then_sooner_reset() {
        let a = account("b");
        let b = account("a");
        kani::assume(a.burn < b.burn);
        kani::cover!(a.id > b.id);
        assert_eq!(
            super::rank_key(&a).cmp(&super::rank_key(&b)),
            Ordering::Less
        );
        let c = AccountState {
            burn: a.burn,
            ..b.clone()
        };
        kani::assume(a.resets_in < c.resets_in);
        kani::cover!(a.priority > c.priority);
        assert_eq!(
            super::rank_key(&a).cmp(&super::rank_key(&c)),
            Ordering::Less
        );
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn rank_key__is_antisymmetric_and_ties_break_by_id() {
        let a = account("b");
        let b = AccountState {
            id: "a",
            ..a.clone()
        };
        assert_eq!(
            super::rank_key(&b).cmp(&super::rank_key(&a)),
            Ordering::Less
        );
        assert_eq!(
            super::rank_key(&a).cmp(&super::rank_key(&b)),
            Ordering::Greater
        );
        let c = account("a");
        assert_eq!(
            super::rank_key(&a).cmp(&super::rank_key(&c)),
            super::rank_key(&c).cmp(&super::rank_key(&a)).reverse()
        );
        assert_eq!(
            super::rank_key(&c).cmp(&super::rank_key(&c)),
            Ordering::Equal
        );
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn rank_key__prefers_warm_local_idle_and_high_priority_on_equal_burn() {
        let a = account("a");
        let b = AccountState {
            id: "b",
            burn: a.burn,
            resets_in: a.resets_in,
            local_holder: a.local_holder,
            warm: a.warm,
            active: a.active,
            ..account("b")
        };
        kani::assume(a.priority > b.priority);
        kani::cover!(a.last_used > b.last_used);
        assert_eq!(
            super::rank_key(&a).cmp(&super::rank_key(&b)),
            Ordering::Less
        );
        let warm = AccountState {
            warm: true,
            ..b.clone()
        };
        let cold = AccountState {
            warm: false,
            ..b.clone()
        };
        assert_eq!(
            super::rank_key(&warm).cmp(&super::rank_key(&cold)),
            Ordering::Less
        );
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn rank_accounts__lists_an_account_exactly_when_eligible() {
        let a = account("a");
        let request: AccountRequest = kani::any();
        let got = super::rank_accounts(&[a.clone()], request, Choice::Auto);
        assert_eq!(got.len(), usize::from(super::eligible(&a, request, false)));
        std::mem::forget(got);
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn rank_accounts__a_pin_returns_only_the_pinned_eligible_account() {
        let a = account("a");
        let request: AccountRequest = kani::any();
        let failover: bool = kani::any();
        let by_pin = super::rank_accounts(
            &[a.clone()],
            request,
            Choice::Pinned {
                account: "a",
                failover,
            },
        );
        assert_eq!(
            by_pin.len(),
            usize::from(super::eligible(&a, request, true))
        );
        kani::cover!(by_pin.len() == 1);
        std::mem::forget(by_pin);
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn rank_accounts__an_absent_pin_matches_nothing() {
        let a = account("a");
        let got = super::rank_accounts(
            &[a],
            kani::any(),
            Choice::Pinned {
                account: "missing",
                failover: kani::any(),
            },
        );
        assert!(got.is_empty());
        assert!(super::rank_accounts(&[], kani::any(), Choice::Auto).is_empty());
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn rank_accounts__two_eligible_accounts_follow_the_total_order() {
        let ready = |id| AccountState {
            active: 0,
            cap: 1,
            barrier: None,
            headroom: kani::any::<u32>().max(1),
            ..account(id)
        };
        let pair = [ready("b"), ready("a")];
        let request = AccountRequest {
            interactive: true,
            demand: 1,
        };
        let ranked = super::rank_accounts(&pair, request, Choice::Auto);
        assert_eq!(ranked.len(), 2);
        let first = super::rank_key(&pair[0])
            .cmp(&super::rank_key(&pair[1]))
            .is_lt();
        assert_eq!(ranked[0], if first { "b" } else { "a" });
        assert_eq!(ranked[1], if first { "a" } else { "b" });
        kani::cover!(first);
        kani::cover!(!first && pair[0].burn == pair[1].burn);
        std::mem::forget(ranked);
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn widest_sibling__is_an_eligible_other_account_with_the_most_headroom() {
        let a = account("a");
        let b = account("b");
        let request: AccountRequest = kani::any();
        let exhausted = if kani::any() { "a" } else { "z" };
        let got = super::widest_sibling(&[a.clone(), b.clone()], request, exhausted);
        let ok = |s: &AccountState<'_>| s.id != exhausted && super::eligible(s, request, false);
        match got {
            None => {
                assert!(!ok(&a) && !ok(&b));
            }
            Some(id) => {
                assert!(id != exhausted);
                assert!(id == a.id || id == b.id);
                let chosen = if id == "a" { &a } else { &b };
                let other = if id == "a" { &b } else { &a };
                assert!(ok(chosen));
                if ok(other) {
                    assert!(chosen.headroom >= other.headroom);
                    if chosen.headroom == other.headroom {
                        assert_eq!(id, "a");
                    }
                }
            }
        }
        kani::cover!(got.is_some());
        kani::cover!(got.is_none());
    }
}
