#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Judged<'a> {
    pub id: &'a str,
    pub fresh: bool,
}

#[must_use]
pub fn residual<'a>(
    tied: &[&'a str],
    remembered: Option<&str>,
    ask: impl FnOnce(&[&'a str]) -> Option<String>,
) -> Option<Judged<'a>> {
    let first = *tied.first()?;
    let among = |wanted: &str| tied.iter().copied().find(|choice| *choice == wanted);
    let judged = |id, fresh| Some(Judged { id, fresh });
    if tied.len() == 1 {
        return judged(first, false);
    }
    if let Some(known) = remembered.and_then(among) {
        return judged(known, false);
    }
    match ask(tied).as_deref().and_then(among) {
        Some(chosen) => judged(chosen, true),
        None => judged(first, false),
    }
}

#[cfg(kani)]
mod proofs {
    #![allow(non_snake_case)]

    use super::*;

    #[kani::proof]
    #[kani::unwind(4)]
    fn residual__empty_tie_has_no_judgment_and_never_asks() {
        let asked = std::cell::Cell::new(false);
        let remembered: Option<&str> = if kani::any() { Some("a") } else { None };
        let got = super::residual(&[], remembered, |_| {
            asked.set(true);
            None
        });
        assert_eq!(got, None);
        assert!(!asked.get());
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn residual__single_candidate_is_kept_without_asking() {
        let asked = std::cell::Cell::new(false);
        let remembered: Option<&str> = if kani::any() { Some("z") } else { None };
        let got = super::residual(&["a"], remembered, |_| {
            asked.set(true);
            Some("z".to_string())
        });
        assert_eq!(
            got,
            Some(Judged {
                id: "a",
                fresh: false
            })
        );
        assert!(!asked.get());
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn residual__remembered_member_wins_without_asking() {
        let asked = std::cell::Cell::new(false);
        let pick_b: bool = kani::any();
        let remembered = if pick_b { "b" } else { "a" };
        let got = super::residual(&["a", "b"], Some(remembered), |_| {
            asked.set(true);
            None
        });
        assert_eq!(
            got,
            Some(Judged {
                id: remembered,
                fresh: false
            })
        );
        assert!(!asked.get());
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn residual__answer_is_always_one_of_the_tied() {
        let remembered: Option<&str> = match kani::any::<u8>() % 3 {
            0 => None,
            1 => Some("z"),
            _ => Some("b"),
        };
        let answer: u8 = kani::any();
        let got = super::residual(&["a", "b"], remembered, |_| match answer % 3 {
            0 => None,
            1 => Some("outsider".to_string()),
            _ => Some("b".to_string()),
        })
        .unwrap();
        assert!(got.id == "a" || got.id == "b");
        if got.fresh {
            assert_eq!(got.id, "b");
            assert!(remembered != Some("b"));
            assert_eq!(answer % 3, 2);
        }
        if remembered != Some("b") && answer % 3 != 2 {
            assert_eq!(
                got,
                Judged {
                    id: "a",
                    fresh: false
                }
            );
        }
        kani::cover!(got.fresh);
    }
}
