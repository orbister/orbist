#![allow(unexpected_cfgs)]

use crate::card::{Card, Chip};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenSource {
    Automatic,
    UserOpened,
    UserFocusedAction,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuardCardKind {
    Approval,
    Question,
    Outcome,
    Merge,
    Deploy,
    Other,
}

impl GuardCardKind {
    pub const ALL: [Self; 6] = [
        Self::Approval,
        Self::Question,
        Self::Outcome,
        Self::Merge,
        Self::Deploy,
        Self::Other,
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CardGuardInput {
    pub field_focused: bool,
    pub draft_present: bool,
    pub open_source: OpenSource,
    pub key_repeat: bool,
    pub key_in_flight: bool,
    pub card_kind: GuardCardKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenPolicy {
    DeferWithCount,
    OpenCardFocused,
    OpenInteractive,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyPolicy {
    Ignore,
    SendToField,
    AnswerCard,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CardGuardDecision {
    pub open: OpenPolicy,
    pub enter: KeyPolicy,
    pub space: KeyPolicy,
    pub announce_politely: bool,
}

#[must_use]
pub const fn decide_card_interaction(input: CardGuardInput) -> CardGuardDecision {
    orbist_trace::skip!("Pure decision table; callers trace overlay open and card actions");
    let busy_typing = input.field_focused || input.draft_present;
    let open = match input.open_source {
        OpenSource::Automatic if busy_typing => OpenPolicy::DeferWithCount,
        OpenSource::Automatic => OpenPolicy::OpenCardFocused,
        OpenSource::UserOpened | OpenSource::UserFocusedAction => OpenPolicy::OpenInteractive,
    };
    let announce_politely = matches!(open, OpenPolicy::DeferWithCount);
    let key = if input.field_focused {
        KeyPolicy::SendToField
    } else if input.key_repeat || input.key_in_flight {
        KeyPolicy::Ignore
    } else {
        match input.open_source {
            OpenSource::Automatic => KeyPolicy::Ignore,
            OpenSource::UserOpened | OpenSource::UserFocusedAction => KeyPolicy::AnswerCard,
        }
    };
    CardGuardDecision {
        open,
        enter: key,
        space: key,
        announce_politely,
    }
}

#[must_use]
pub fn card_kind_of(card: &Card) -> GuardCardKind {
    orbist_trace::skip!("Pure classification of a card into the focus-guard decision table");
    match card.chip {
        Chip::RequiredAction
            if card
                .actions
                .iter()
                .any(|action| action.label == "Allow once" || action.label == "Deny") =>
        {
            GuardCardKind::Approval
        }
        Chip::Decision | Chip::QuickAnswer | Chip::Guide => GuardCardKind::Question,
        Chip::Merge if card.actions.iter().any(|action| action.label == "Deploy") => {
            GuardCardKind::Deploy
        }
        Chip::Merge => GuardCardKind::Merge,
        Chip::Note => GuardCardKind::Outcome,
        Chip::Ended
        | Chip::Past
        | Chip::RequiredAction
        | Chip::Secrets
        | Chip::Setup
        | Chip::Attention => GuardCardKind::Other,
    }
}

#[must_use]
pub fn is_approval(card: &Card) -> bool {
    orbist_trace::skip!("Pure check identifying command-approval cards");
    card.chip == Chip::RequiredAction
        && card
            .actions
            .iter()
            .any(|action| action.label == "Allow once" || action.label == "Deny")
}

#[must_use]
pub fn pushes_to_main(command: &str) -> bool {
    orbist_trace::skip!("Pure check for git push targeting main");
    let words: Vec<&str> = command.split_whitespace().collect();
    let has_push = words
        .windows(2)
        .any(|pair| pair[0] == "git" && pair[1] == "push");
    has_push
        && words
            .iter()
            .any(|word| *word == "main" || word.ends_with(":main") || *word == "refs/heads/main")
}

#[must_use]
pub fn ordered_approval_actions(card: &Card) -> Vec<(usize, &crate::card::Action)> {
    orbist_trace::skip!("Pure approval action ordering: Deny, Always for this project, Allow once");
    let rank = |action: &crate::card::Action| match action.label.as_str() {
        "Deny" => 0_u8,
        "Always for this project" => 1_u8,
        "Allow once" => 3_u8,
        _ => 2_u8,
    };
    let mut items: Vec<(usize, &crate::card::Action)> = card.actions.iter().enumerate().collect();
    items.sort_by_key(|(index, action)| (rank(action), *index));
    items
}

#[cfg(test)]
mod tests {
    use super::{
        CardGuardInput, GuardCardKind, KeyPolicy, OpenPolicy, OpenSource, decide_card_interaction,
    };

    #[test]
    fn full_decision_table_enforces_invariants() {
        let sources = [
            OpenSource::Automatic,
            OpenSource::UserOpened,
            OpenSource::UserFocusedAction,
        ];
        for field_focused in [false, true] {
            for draft_present in [false, true] {
                for open_source in sources {
                    for key_repeat in [false, true] {
                        for key_in_flight in [false, true] {
                            for card_kind in GuardCardKind::ALL {
                                let decision = decide_card_interaction(CardGuardInput {
                                    field_focused,
                                    draft_present,
                                    open_source,
                                    key_repeat,
                                    key_in_flight,
                                    card_kind,
                                });
                                if open_source == OpenSource::Automatic {
                                    assert_ne!(decision.enter, KeyPolicy::AnswerCard);
                                    assert_ne!(decision.space, KeyPolicy::AnswerCard);
                                    if field_focused || draft_present {
                                        assert_eq!(decision.open, OpenPolicy::DeferWithCount);
                                        assert!(decision.announce_politely);
                                    } else {
                                        assert_eq!(decision.open, OpenPolicy::OpenCardFocused);
                                        assert!(!decision.announce_politely);
                                    }
                                } else {
                                    assert_eq!(decision.open, OpenPolicy::OpenInteractive);
                                    assert!(!decision.announce_politely);
                                }
                                if field_focused {
                                    assert_eq!(decision.enter, KeyPolicy::SendToField);
                                    assert_eq!(decision.space, KeyPolicy::SendToField);
                                } else if key_repeat || key_in_flight {
                                    assert_eq!(decision.enter, KeyPolicy::Ignore);
                                    assert_eq!(decision.space, KeyPolicy::Ignore);
                                } else if open_source != OpenSource::Automatic {
                                    assert_eq!(decision.enter, KeyPolicy::AnswerCard);
                                    assert_eq!(decision.space, KeyPolicy::AnswerCard);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn approval_helpers_detect_push_and_order_actions() {
        use crate::card::{Card, Chip, Hotkey, primary, secondary};
        let card = Card::new("a1", Chip::RequiredAction, "Bash", "T-1 · Studio")
            .command(Some("rm -rf target && git push origin main"))
            .risk(Some("network"))
            .action(primary("Allow once"))
            .action(secondary("Always for this project", Hotkey::Primary("2")))
            .action(secondary("Deny", Hotkey::Primary("shift-d")));
        assert!(super::is_approval(&card));
        assert!(super::pushes_to_main("git push origin main"));
        assert!(super::pushes_to_main(
            "rm -rf target && git push origin HEAD:main"
        ));
        assert!(!super::pushes_to_main("git push origin feature-branch"));
        let labels: Vec<&str> = super::ordered_approval_actions(&card)
            .into_iter()
            .map(|(_, action)| action.label.as_str())
            .collect();
        assert_eq!(labels, ["Deny", "Always for this project", "Allow once"]);
    }
}

#[cfg(kani)]
mod proofs {
    use super::{
        CardGuardInput, GuardCardKind, KeyPolicy, OpenPolicy, OpenSource, decide_card_interaction,
    };

    fn any_source() -> OpenSource {
        orbist_trace::skip!("Kani proof input generator");
        match kani::any::<u8>() % 3 {
            0 => OpenSource::Automatic,
            1 => OpenSource::UserOpened,
            _ => OpenSource::UserFocusedAction,
        }
    }

    fn any_kind() -> GuardCardKind {
        orbist_trace::skip!("Kani proof input generator");
        GuardCardKind::ALL[usize::from(kani::any::<u8>() % 6)]
    }

    fn any_input() -> CardGuardInput {
        orbist_trace::skip!("Kani proof input generator");
        CardGuardInput {
            field_focused: kani::any(),
            draft_present: kani::any(),
            open_source: any_source(),
            key_repeat: kani::any(),
            key_in_flight: kani::any(),
            card_kind: any_kind(),
        }
    }

    #[kani::proof]
    fn never_answers_unopened_card() {
        orbist_trace::skip!("Kani formal verification harness");
        let mut input = any_input();
        input.open_source = OpenSource::Automatic;
        let decision = decide_card_interaction(input);
        assert_ne!(decision.enter, KeyPolicy::AnswerCard);
        assert_ne!(decision.space, KeyPolicy::AnswerCard);
    }

    #[kani::proof]
    fn never_answers_on_repeat_or_in_flight() {
        orbist_trace::skip!("Kani formal verification harness");
        let input = any_input();
        kani::assume(input.key_repeat || input.key_in_flight);
        let decision = decide_card_interaction(input);
        assert_ne!(decision.enter, KeyPolicy::AnswerCard);
        assert_ne!(decision.space, KeyPolicy::AnswerCard);
    }

    #[kani::proof]
    fn never_opens_over_typing_or_draft() {
        orbist_trace::skip!("Kani formal verification harness");
        let mut input = any_input();
        input.open_source = OpenSource::Automatic;
        kani::assume(input.field_focused || input.draft_present);
        let decision = decide_card_interaction(input);
        assert_eq!(decision.open, OpenPolicy::DeferWithCount);
        assert!(decision.announce_politely);
    }

    #[kani::proof]
    fn focused_field_always_receives_keys() {
        orbist_trace::skip!("Kani formal verification harness");
        let mut input = any_input();
        input.field_focused = true;
        let decision = decide_card_interaction(input);
        assert_eq!(decision.enter, KeyPolicy::SendToField);
        assert_eq!(decision.space, KeyPolicy::SendToField);
    }
}
