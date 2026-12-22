use std::cmp::Reverse;

#[cfg_attr(kani, derive(kani::Arbitrary))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Session {
    Authorized,
    Unauthorized,
}

#[derive(Debug, Clone, Copy)]
pub struct Offer<'a> {
    pub id: &'a str,
    pub quality: u32,
    pub expected_retries: u32,
    pub cost: u64,
    pub warm: Option<Session>,
    pub local_files: bool,
}

impl Offer<'_> {
    fn reusable(self) -> bool {
        self.warm == Some(Session::Authorized)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pick<'a> {
    pub id: &'a str,
    pub reuse_session: bool,
}

fn rank(offer: &Offer<'_>) -> (Reverse<u32>, u32, Reverse<(u8, u8)>, u64) {
    orbist_trace::skip!("Pure ranking of a session reuse opportunity");
    (
        Reverse(offer.quality),
        offer.expected_retries,
        Reverse((u8::from(offer.reusable()), u8::from(offer.local_files))),
        offer.cost,
    )
}

#[must_use]
pub fn leaders<'a>(offers: &[Offer<'a>]) -> Vec<Pick<'a>> {
    orbist_trace::skip!("Builds the tied set before a placement is chosen");
    let Some(best) = offers.iter().map(rank).min() else {
        return Vec::new();
    };
    crate::ranked_by(
        offers,
        |offer| {
            (rank(offer) == best).then_some(Pick {
                id: offer.id,
                reuse_session: offer.reusable(),
            })
        },
        |a, b| a.id.cmp(b.id),
    )
}

#[must_use]
pub fn prefer<'a>(offers: &[Offer<'a>]) -> Option<Pick<'a>> {
    orbist_trace::skip!("Pure best-offer comparison before session reuse");
    offers
        .iter()
        .min_by_key(|offer| (rank(offer), offer.id))
        .map(|offer| Pick {
            id: offer.id,
            reuse_session: offer.reusable(),
        })
}

#[cfg(kani)]
mod proofs {
    #![allow(non_snake_case)]

    use super::*;
    use std::cmp::Ordering;

    fn offer(id: &'static str) -> Offer<'static> {
        Offer {
            id,
            quality: kani::any(),
            expected_retries: kani::any(),
            cost: kani::any(),
            warm: match kani::any::<u8>() % 3 {
                0 => None,
                1 => Some(Session::Authorized),
                _ => Some(Session::Unauthorized),
            },
            local_files: kani::any(),
        }
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn offer_reusable__only_an_authorized_warm_session() {
        let o = offer("a");
        assert_eq!(o.reusable(), o.warm == Some(Session::Authorized));
        let unauthorized = Offer {
            warm: Some(Session::Unauthorized),
            ..o
        };
        assert!(!unauthorized.reusable());
        assert!(!Offer { warm: None, ..o }.reusable());
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn rank__higher_quality_always_ranks_first() {
        let a = offer("a");
        let b = offer("b");
        kani::assume(a.quality > b.quality);
        kani::cover!(a.cost > b.cost);
        assert_eq!(super::rank(&a).cmp(&super::rank(&b)), Ordering::Less);
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn rank__fewer_retries_break_a_quality_tie() {
        let a = offer("a");
        let b = Offer {
            quality: a.quality,
            ..offer("b")
        };
        kani::assume(a.expected_retries < b.expected_retries);
        kani::cover!(true);
        assert_eq!(super::rank(&a).cmp(&super::rank(&b)), Ordering::Less);
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn rank__reuse_then_local_files_break_a_retry_tie() {
        let a = offer("a");
        let b = Offer {
            quality: a.quality,
            expected_retries: a.expected_retries,
            ..offer("b")
        };
        kani::assume(
            (a.reusable(), a.local_files).cmp(&(b.reusable(), b.local_files)) == Ordering::Greater,
        );
        kani::cover!(a.cost > b.cost);
        assert_eq!(super::rank(&a).cmp(&super::rank(&b)), Ordering::Less);
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn rank__cost_decides_last_and_ranking_ignores_the_id() {
        let a = offer("a");
        let b = Offer {
            quality: a.quality,
            expected_retries: a.expected_retries,
            warm: a.warm,
            local_files: a.local_files,
            ..offer("b")
        };
        assert_eq!(super::rank(&a).cmp(&super::rank(&b)), a.cost.cmp(&b.cost));
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn leaders__no_offers_no_leaders() {
        assert!(super::leaders(&[]).is_empty());
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn leaders__a_single_offer_leads_with_its_session_flag() {
        let o = offer("a");
        let got = super::leaders(&[o]);
        assert_eq!(got.len(), 1);
        assert_eq!(
            got[0],
            Pick {
                id: "a",
                reuse_session: o.reusable()
            }
        );
        std::mem::forget(got);
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn leaders__strictly_better_offer_leads_alone() {
        let a = Offer {
            quality: kani::any(),
            ..offer("b")
        };
        let b = Offer {
            quality: kani::any(),
            ..offer("a")
        };
        kani::assume(a.quality > b.quality);
        kani::cover!(true);
        let got = super::leaders(&[b, a]);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].id, "b");
        std::mem::forget(got);
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn leaders__ties_are_listed_once_each_in_id_order() {
        let a = offer("b");
        let b = Offer { id: "a", ..a };
        let got = super::leaders(&[a, b]);
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].id, "a");
        assert_eq!(got[1].id, "b");
        std::mem::forget(got);
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn prefer__none_without_offers_and_best_otherwise() {
        assert_eq!(super::prefer(&[]), None);
        let a = offer("a");
        let b = Offer {
            quality: kani::any(),
            ..offer("b")
        };
        let want = if super::rank(&a).cmp(&super::rank(&b)).is_le() {
            "a"
        } else {
            "b"
        };
        kani::cover!(super::rank(&a) == super::rank(&b));
        assert_eq!(super::prefer(&[a, b]).map(|p| p.id), Some(want));
    }
}
