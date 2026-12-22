#[derive(Clone, Copy, Debug)]
pub struct DecisionCard<'a> {
    pub id: &'a str,
    pub task_id: &'a str,
    pub created_at: u64,
    pub urgent: bool,
    pub pending: bool,
    pub actionable: bool,
}

#[must_use]
pub fn decision_order<'a>(
    cards: &[DecisionCard<'a>],
    authorized_and_visible: impl Fn(&str) -> bool,
) -> Vec<&'a str> {
    orbist_trace::skip!(
        "decision_order is a pure decision or conversion and the caller records the outcome"
    );
    let mut pending: Vec<_> = cards
        .iter()
        .filter(|card| card.pending && card.actionable && authorized_and_visible(card.task_id))
        .collect();
    pending.sort_by_key(|card| (u8::from(!card.urgent), card.created_at, card.id));
    pending.into_iter().map(|card| card.id).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Navigation {
    Next,
    Previous,
    AfterResolve,
}

#[must_use]
pub fn select<'a>(
    order: &[&'a str],
    current: Option<&str>,
    navigation: Navigation,
) -> Option<&'a str> {
    orbist_trace::skip!(
        "select is a pure decision or conversion and the caller records the outcome"
    );
    let index = order.iter().position(|&id| Some(id) == current);
    match (navigation, index) {
        (Navigation::Next, Some(i)) => order.get(i + 1).or_else(|| order.first()),
        (Navigation::Previous, i) => i.and_then(|i| order[..i].last()).or_else(|| order.last()),
        (Navigation::AfterResolve, Some(i)) => order.get(i + 1).or_else(|| order[..i].last()),
        (_, None) => order.first(),
    }
    .copied()
}

#[cfg(test)]
mod tests {
    use super::{DecisionCard, Navigation::*, decision_order, select};

    fn card(id: &str, created_at: u64) -> DecisionCard<'_> {
        DecisionCard {
            id,
            task_id: "visible",
            created_at,
            urgent: false,
            pending: true,
            actionable: true,
        }
    }

    #[test]
    fn oldest_first_with_id_tie_break_preserves_input() {
        let cards = [card("z", 2), card("b", 1), card("a", 1)];
        assert_eq!(decision_order(&cards, |_| true), ["a", "b", "z"]);
        assert_eq!(cards.map(|c| c.id), ["z", "b", "a"]);
    }

    #[test]
    fn urgency_then_age_then_id_across_pending_kinds() {
        let urgent = |id, age| DecisionCard {
            urgent: true,
            ..card(id, age)
        };
        let cards = [
            card("merge", 1),
            urgent("consent", 3),
            urgent("attention", 3),
            urgent("approval", 2),
            card("question", 1),
        ];
        assert_eq!(
            decision_order(&cards, |_| true),
            ["approval", "attention", "consent", "merge", "question"]
        );
    }

    #[test]
    fn only_visible_pending_actions_compete_for_priority() {
        let urgent = DecisionCard {
            urgent: true,
            ..card("urgent", 2)
        };
        let cards = [
            card("normal", 1),
            DecisionCard {
                task_id: "hidden",
                id: "hidden",
                ..urgent
            },
            DecisionCard {
                pending: false,
                id: "closed",
                ..urgent
            },
            DecisionCard {
                actionable: false,
                id: "report",
                ..urgent
            },
            urgent,
        ];
        let order = decision_order(&cards, |task| task == "visible");
        assert_eq!(order, ["urgent", "normal"]);
        assert_eq!(select(&order, Some("hidden"), Next), Some("urgent"));
        assert_eq!(decision_order(&cards, |_| false), Vec::<&str>::new());
    }

    #[test]
    fn keyboard_wraps_in_both_directions() {
        let ids = ["a", "b", "c"];
        assert_eq!(select(&ids, None, Next), Some("a"));
        assert_eq!(select(&ids, None, Previous), Some("c"));
        assert_eq!(select(&ids, Some("b"), Next), Some("c"));
        assert_eq!(select(&ids, Some("b"), Previous), Some("a"));
        assert_eq!(select(&ids, Some("c"), Next), Some("a"));
        assert_eq!(select(&ids, Some("a"), Previous), Some("c"));
        for direction in [Next, Previous, AfterResolve] {
            assert_eq!(select(&[], None, direction), None);
        }
    }

    #[test]
    fn resolving_advances_or_falls_back_to_last_remaining_card() {
        let ids = ["a", "b", "c"];
        assert_eq!(select(&ids, Some("b"), AfterResolve), Some("c"));
        assert_eq!(select(&ids, Some("c"), AfterResolve), Some("b"));
        assert_eq!(select(&ids, Some("gone"), AfterResolve), Some("a"));
        assert_eq!(select(&["a"], Some("a"), AfterResolve), None);
    }
}

#[cfg(kani)]
mod proofs {
    #![allow(non_snake_case)]

    use super::*;
    use Navigation::*;

    const CARD: DecisionCard<'_> = DecisionCard {
        id: "z",
        task_id: "t",
        created_at: 0,
        urgent: false,
        pending: true,
        actionable: true,
    };

    #[kani::proof]
    #[kani::unwind(5)]
    fn decision_order__filter() {
        for state in 0..4 {
            let card = DecisionCard {
                pending: state & 1 != 0,
                actionable: state & 2 != 0,
                urgent: true,
                id: "a",
                task_id: "u",
                ..CARD
            };
            for visibility in 0..4 {
                let order = decision_order(&[CARD, card], |task| match task {
                    "t" => visibility & 1 != 0,
                    "u" => visibility & 2 != 0,
                    _ => false,
                });
                let expected: &[&str] = match (state, visibility) {
                    (3, 3) => &["a", "z"],
                    (3, 2) => &["a"],
                    (_, 1 | 3) => &["z"],
                    _ => &[],
                };
                assert_eq!(order, expected);
            }
        }
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn decision_order__priority() {
        let a = DecisionCard {
            id: "a",
            urgent: kani::any(),
            created_at: kani::any(),
            ..CARD
        };
        let z = DecisionCard {
            urgent: kani::any(),
            created_at: kani::any(),
            ..CARD
        };
        let cards = if kani::any() { [a, z] } else { [z, a] };
        let order = decision_order(&cards, |_| true);
        let a_first = if a.urgent == z.urgent {
            a.created_at <= z.created_at
        } else {
            a.urgent
        };
        assert_eq!(order, if a_first { ["a", "z"] } else { ["z", "a"] });
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn select() {
        let (current, next, previous, resolved) = match kani::any::<u8>() % 5 {
            0 => (None, "a", "c", "a"),
            1 => (Some("gone"), "a", "c", "a"),
            2 => (Some("a"), "b", "c", "b"),
            3 => (Some("b"), "c", "a", "c"),
            _ => (Some("c"), "a", "b", "b"),
        };
        let ids = ["a", "b", "c"];
        assert_eq!(super::select(&ids, current, Next), Some(next));
        assert_eq!(super::select(&ids, current, Previous), Some(previous));
        assert_eq!(super::select(&ids, current, AfterResolve), Some(resolved));
        let direction = match kani::any::<u8>() % 3 {
            0 => Next,
            1 => Previous,
            _ => AfterResolve,
        };
        assert_eq!(super::select(&[], current, direction), None);
        let removed = direction == AfterResolve && current == Some("a");
        assert_eq!(
            super::select(&["a"], current, direction),
            (!removed).then_some("a")
        );
    }
}
