#![allow(unexpected_cfgs)]

pub const CARD_SETTLE_MS: u64 = 500;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionRoute {
    Enter,
    Space,
    Digit,
    PrimaryShortcut,
    MouseClick,
    DetailSheet,
    DesktopConsent,
}

impl ActionRoute {
    pub const ALL: [Self; 7] = [
        Self::Enter,
        Self::Space,
        Self::Digit,
        Self::PrimaryShortcut,
        Self::MouseClick,
        Self::DetailSheet,
        Self::DesktopConsent,
    ];

    #[must_use]
    pub const fn is_click(self) -> bool {
        orbist_trace::skip!("Only pointer routes may act without arming");
        matches!(self, Self::MouseClick | Self::DetailSheet)
    }

    #[must_use]
    pub const fn is_keyboard_entry(self) -> bool {
        orbist_trace::skip!("Pure classification of keyboard card entry routes");
        matches!(self, Self::Enter | Self::Space | Self::Digit)
    }
}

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
    DesktopConsent,
    Other,
}

impl GuardCardKind {
    pub const ALL: [Self; 7] = [
        Self::Approval,
        Self::Question,
        Self::Outcome,
        Self::Merge,
        Self::Deploy,
        Self::DesktopConsent,
        Self::Other,
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardActionKind {
    AllowOnce,
    AlwaysForProject,
    Deny,
    FreeReply,
    Other,
}

impl CardActionKind {
    pub const ALL: [Self; 5] = [
        Self::AllowOnce,
        Self::AlwaysForProject,
        Self::Deny,
        Self::FreeReply,
        Self::Other,
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArmState {
    Unarmed,
    Armed,
}

impl ArmState {
    pub const ALL: [Self; 2] = [Self::Unarmed, Self::Armed];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RepeatState {
    Fresh,
    Held,
}

impl RepeatState {
    pub const ALL: [Self; 2] = [Self::Fresh, Self::Held];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldState {
    Clear,
    Focused,
    Composing,
}

impl FieldState {
    pub const ALL: [Self; 3] = [Self::Clear, Self::Focused, Self::Composing];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DraftState {
    Empty,
    Present,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandState {
    Present,
    Missing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocationState {
    Complete,
    Missing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandVisibility {
    AllVisible,
    Truncated,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rememberable {
    Yes,
    No,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenPolicy {
    DeferWithCount,
    OpenCardFocused,
    OpenInteractive,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CardOpenInput {
    pub open_source: OpenSource,
    pub field_state: FieldState,
    pub draft_state: DraftState,
    pub card_kind: GuardCardKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CardOpenDecision {
    pub open: OpenPolicy,
    pub announce_politely: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CardActionInput {
    pub route: ActionRoute,
    pub card_kind: GuardCardKind,
    pub action_kind: CardActionKind,
    pub armed: ArmState,
    pub age_ms: u64,
    pub repeat: RepeatState,
    pub field_state: FieldState,
    pub command_state: CommandState,
    pub location_state: LocationState,
    pub command_visibility: CommandVisibility,
    pub rememberable: Rememberable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardActionBlock {
    Composing,
    FieldFocused,
    KeyRepeat,
    Unarmed,
    Settling,
    FreeReplyNotAllowed,
    MissingCommand,
    MissingLocation,
    CommandTruncated,
    NotRememberable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardActionDecision {
    Allow,
    Block(CardActionBlock),
}

#[doc = r#"Only the gate may issue a token for a reviewed answer.

```compile_fail
use orbist_policy::card_guard::{AuthorizedCardAction, CardFingerprint};
let card = CardFingerprint { id: "a".into(), revision: 1 };
let forged = AuthorizedCardAction { card, answer: 1 };
```
"#]
#[derive(Debug)]
pub struct AuthorizedCardAction<T> {
    card: CardFingerprint,
    answer: T,
}

impl<T: PartialEq> AuthorizedCardAction<T> {
    #[must_use]
    pub fn permits(&self, card: &CardFingerprint, answer: &T) -> bool {
        orbist_trace::skip!("Compare the exact reviewed revision and answer before recording it");
        &self.card == card && &self.answer == answer
    }
}

#[must_use]
pub const fn decide_card_open(input: CardOpenInput) -> CardOpenDecision {
    orbist_trace::skip!("Pure card open decision; callers trace overlay transitions");
    let busy = !matches!(input.field_state, FieldState::Clear)
        || matches!(input.draft_state, DraftState::Present);
    let open = match input.open_source {
        OpenSource::Automatic if busy => OpenPolicy::DeferWithCount,
        OpenSource::Automatic => OpenPolicy::OpenCardFocused,
        OpenSource::UserOpened | OpenSource::UserFocusedAction => OpenPolicy::OpenInteractive,
    };
    CardOpenDecision {
        open,
        announce_politely: matches!(open, OpenPolicy::DeferWithCount),
    }
}

#[must_use]
pub const fn decide_card_action(input: CardActionInput) -> CardActionDecision {
    orbist_trace::skip!("Pure single gate decision; callers trace blocked reasons");
    if matches!(input.field_state, FieldState::Composing) {
        return CardActionDecision::Block(CardActionBlock::Composing);
    }
    if matches!(input.field_state, FieldState::Focused) && input.route.is_keyboard_entry() {
        return CardActionDecision::Block(CardActionBlock::FieldFocused);
    }
    if matches!(input.repeat, RepeatState::Held) {
        return CardActionDecision::Block(CardActionBlock::KeyRepeat);
    }
    if matches!(input.armed, ArmState::Unarmed) && !input.route.is_click() {
        return CardActionDecision::Block(CardActionBlock::Unarmed);
    }
    if input.age_ms < CARD_SETTLE_MS {
        return CardActionDecision::Block(CardActionBlock::Settling);
    }
    if matches!(input.action_kind, CardActionKind::FreeReply)
        && matches!(
            input.card_kind,
            GuardCardKind::Approval
                | GuardCardKind::Merge
                | GuardCardKind::Deploy
                | GuardCardKind::DesktopConsent
        )
    {
        return CardActionDecision::Block(CardActionBlock::FreeReplyNotAllowed);
    }
    if matches!(input.card_kind, GuardCardKind::Approval) {
        if matches!(
            input.action_kind,
            CardActionKind::AllowOnce | CardActionKind::AlwaysForProject
        ) {
            if matches!(input.command_state, CommandState::Missing) {
                return CardActionDecision::Block(CardActionBlock::MissingCommand);
            }
            if matches!(input.location_state, LocationState::Missing) {
                return CardActionDecision::Block(CardActionBlock::MissingLocation);
            }
            if matches!(input.command_visibility, CommandVisibility::Truncated) {
                return CardActionDecision::Block(CardActionBlock::CommandTruncated);
            }
        }
        if matches!(input.rememberable, Rememberable::No)
            && matches!(input.action_kind, CardActionKind::AlwaysForProject)
        {
            return CardActionDecision::Block(CardActionBlock::NotRememberable);
        }
    }
    CardActionDecision::Allow
}

pub fn authorize_card_action<T>(
    card: &CardFingerprint,
    answer: T,
    input: CardActionInput,
) -> Result<AuthorizedCardAction<T>, CardActionBlock> {
    orbist_trace::skip!("Pure token-issuing wrapper; callers trace outcomes");
    match decide_card_action(input) {
        CardActionDecision::Allow => Ok(AuthorizedCardAction {
            card: card.clone(),
            answer,
        }),
        CardActionDecision::Block(reason) => Err(reason),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardFingerprint {
    pub id: String,
    pub revision: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardPressRecord {
    pub button_key: String,
    pub card: CardFingerprint,
    pub age_at_down_ms: u64,
    pub settled_at_down: bool,
}

#[must_use]
pub fn press_permits_click(
    press: Option<&CardPressRecord>,
    button_key: &str,
    card: &CardFingerprint,
    moved_since_press: bool,
) -> bool {
    orbist_trace::skip!("Accept pointer click only if the press began on this settled card");
    press.is_some_and(|p| {
        p.button_key == button_key
            && &p.card == card
            && p.settled_at_down
            && p.age_at_down_ms >= CARD_SETTLE_MS
            && !moved_since_press
    })
}

#[derive(Clone, Debug)]
pub struct CardGuardState {
    shown: Option<CardFingerprint>,
    shown_at_ms: u64,
    armed: Option<CardFingerprint>,
    armed_at_ms: u64,
    open_source: OpenSource,
}

impl Default for CardGuardState {
    fn default() -> Self {
        orbist_trace::skip!("Default guard state starts unarmed with no card shown");
        Self {
            shown: None,
            shown_at_ms: 0,
            armed: None,
            armed_at_ms: 0,
            open_source: OpenSource::UserOpened,
        }
    }
}

impl CardGuardState {
    #[must_use]
    pub fn shown(&self) -> Option<&CardFingerprint> {
        orbist_trace::skip!("Pure accessor for the currently tracked card fingerprint");
        self.shown.as_ref()
    }

    #[must_use]
    pub fn open_source(&self) -> OpenSource {
        orbist_trace::skip!("Pure accessor for how the current card was opened");
        self.open_source
    }

    pub fn open_automatic(&mut self, card: Option<CardFingerprint>, now_ms: u64) {
        orbist_trace::skip!("Tracks an automatically opened card without arming it");
        self.shown = card;
        self.shown_at_ms = now_ms;
        self.armed = None;
        self.armed_at_ms = 0;
        self.open_source = OpenSource::Automatic;
    }

    pub fn open_by_user(&mut self, card: Option<CardFingerprint>, now_ms: u64) {
        orbist_trace::skip!("Tracks a user-opened card, arming only that card with grace");
        self.armed.clone_from(&card);
        self.armed_at_ms = now_ms;
        self.shown = card;
        self.shown_at_ms = now_ms;
        self.open_source = OpenSource::UserOpened;
    }

    pub fn observe_shown(&mut self, card: Option<CardFingerprint>, now_ms: u64) {
        orbist_trace::skip!("Resets settle timer and disarms whenever shown card changes");
        if self.shown != card {
            self.open_source = if card.is_some() {
                OpenSource::Automatic
            } else {
                OpenSource::UserOpened
            };
            self.shown = card;
            self.shown_at_ms = now_ms;
            self.armed = None;
            self.armed_at_ms = 0;
        }
    }

    pub fn arm_current(&mut self, card: &CardFingerprint, now_ms: u64) {
        orbist_trace::skip!("Arms only the exact current card and restarts grace from arming");
        if self.shown.as_ref() == Some(card) {
            if self.armed.as_ref() != Some(card) {
                self.armed = Some(card.clone());
                self.armed_at_ms = now_ms;
            }
            self.open_source = OpenSource::UserFocusedAction;
        }
    }

    pub fn disarm(&mut self) {
        orbist_trace::skip!("Clears armed card state on answer, change, or reactivation");
        self.armed = None;
        self.armed_at_ms = 0;
        if self.shown.is_some() {
            self.open_source = OpenSource::Automatic;
        }
    }

    pub fn reset_for_reactivation(&mut self, now_ms: u64) {
        orbist_trace::skip!("Disarms and restarts settle window when window regains focus");
        self.armed = None;
        self.armed_at_ms = 0;
        self.shown_at_ms = now_ms;
        if self.shown.is_some() {
            self.open_source = OpenSource::Automatic;
        }
    }

    #[must_use]
    pub fn arm_state(&self, card: &CardFingerprint) -> ArmState {
        orbist_trace::skip!("Pure arm-state check for an exact card id and revision");
        if self.armed.as_ref() == Some(card) && self.shown.as_ref() == Some(card) {
            ArmState::Armed
        } else {
            ArmState::Unarmed
        }
    }

    #[must_use]
    pub fn visible_ms(&self, now_ms: u64) -> u64 {
        orbist_trace::skip!("Clicks depend on appearance independently of keyboard focus");
        now_ms.saturating_sub(self.shown_at_ms)
    }

    #[must_use]
    pub fn age_ms(&self, now_ms: u64) -> u64 {
        orbist_trace::skip!("Pure grace age from both appearance and arming interaction");
        let since = if self.armed.is_some() {
            self.shown_at_ms.max(self.armed_at_ms)
        } else {
            self.shown_at_ms
        };
        now_ms.saturating_sub(since)
    }

    #[must_use]
    pub fn is_any_armed(&self) -> bool {
        orbist_trace::skip!("Pure check for whether any card is currently armed");
        self.armed.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exhaustive_action_gate_matrix() {
        for route in ActionRoute::ALL {
            for card_kind in GuardCardKind::ALL {
                for armed in ArmState::ALL {
                    for age_ms in [0_u64, CARD_SETTLE_MS - 1, CARD_SETTLE_MS, 5_000] {
                        for repeat in RepeatState::ALL {
                            let decision = decide_card_action(CardActionInput {
                                route,
                                card_kind,
                                action_kind: CardActionKind::AllowOnce,
                                armed,
                                age_ms,
                                repeat,
                                field_state: FieldState::Clear,
                                command_state: CommandState::Present,
                                location_state: LocationState::Complete,
                                command_visibility: CommandVisibility::AllVisible,
                                rememberable: Rememberable::Yes,
                            });
                            let expected = if repeat == RepeatState::Held {
                                CardActionDecision::Block(CardActionBlock::KeyRepeat)
                            } else if armed == ArmState::Unarmed
                                && !matches!(
                                    route,
                                    ActionRoute::MouseClick | ActionRoute::DetailSheet
                                )
                            {
                                CardActionDecision::Block(CardActionBlock::Unarmed)
                            } else if age_ms < CARD_SETTLE_MS {
                                CardActionDecision::Block(CardActionBlock::Settling)
                            } else {
                                CardActionDecision::Allow
                            };
                            assert_eq!(
                                decision, expected,
                                "route={route:?} kind={card_kind:?} armed={armed:?} age={age_ms} repeat={repeat:?}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn approval_invariants_and_free_reply_blocking() -> Result<(), CardActionBlock> {
        let base = CardActionInput {
            route: ActionRoute::Enter,
            card_kind: GuardCardKind::Approval,
            action_kind: CardActionKind::AllowOnce,
            armed: ArmState::Armed,
            age_ms: CARD_SETTLE_MS,
            repeat: RepeatState::Fresh,
            field_state: FieldState::Clear,
            command_state: CommandState::Present,
            location_state: LocationState::Complete,
            command_visibility: CommandVisibility::AllVisible,
            rememberable: Rememberable::Yes,
        };
        assert_eq!(
            decide_card_action(CardActionInput {
                location_state: LocationState::Missing,
                ..base
            }),
            CardActionDecision::Block(CardActionBlock::MissingLocation)
        );
        assert_eq!(
            decide_card_action(CardActionInput {
                location_state: LocationState::Missing,
                action_kind: CardActionKind::Deny,
                ..base
            }),
            CardActionDecision::Allow
        );
        assert_eq!(
            decide_card_action(CardActionInput {
                command_visibility: CommandVisibility::Truncated,
                ..base
            }),
            CardActionDecision::Block(CardActionBlock::CommandTruncated)
        );
        assert_eq!(
            decide_card_action(CardActionInput {
                rememberable: Rememberable::No,
                action_kind: CardActionKind::AlwaysForProject,
                ..base
            }),
            CardActionDecision::Block(CardActionBlock::NotRememberable)
        );
        for card_kind in [
            GuardCardKind::Approval,
            GuardCardKind::Merge,
            GuardCardKind::Deploy,
            GuardCardKind::DesktopConsent,
        ] {
            assert_eq!(
                decide_card_action(CardActionInput {
                    card_kind,
                    action_kind: CardActionKind::FreeReply,
                    ..base
                }),
                CardActionDecision::Block(CardActionBlock::FreeReplyNotAllowed)
            );
        }
        let card = CardFingerprint {
            id: "review".into(),
            revision: 1,
        };
        let token = authorize_card_action(&card, 1, base)?;
        assert!(token.permits(&card, &1));
        assert!(!token.permits(&card, &2));
        assert!(!token.permits(
            &CardFingerprint {
                id: "review".into(),
                revision: 2
            },
            &1
        ));
        assert!(
            authorize_card_action(
                &card,
                1,
                CardActionInput {
                    armed: ArmState::Unarmed,
                    ..base
                }
            )
            .is_err()
        );
        Ok(())
    }

    #[test]
    fn grace_runs_from_arming_interaction_as_well_as_appearance() {
        let f1 = CardFingerprint {
            id: "c1".into(),
            revision: 1,
        };
        let mut state = CardGuardState::default();
        state.open_automatic(Some(f1.clone()), 1_000);
        assert_eq!(state.arm_state(&f1), ArmState::Unarmed);
        assert_eq!(state.age_ms(2_000), 1_000);
        state.arm_current(&f1, 2_000);
        assert_eq!(state.arm_state(&f1), ArmState::Armed);
        assert_eq!(state.age_ms(2_499), 499);
        assert_eq!(state.age_ms(2_500), 500);
        state.arm_current(&f1, 2_600);
        assert_eq!(state.age_ms(2_600), 600);
    }

    #[test]
    fn open_table_defers_over_field_or_draft_or_composing() {
        for field_state in FieldState::ALL {
            for draft_state in [DraftState::Empty, DraftState::Present] {
                let decision = decide_card_open(CardOpenInput {
                    open_source: OpenSource::Automatic,
                    field_state,
                    draft_state,
                    card_kind: GuardCardKind::Approval,
                });
                if field_state != FieldState::Clear || draft_state == DraftState::Present {
                    assert_eq!(decision.open, OpenPolicy::DeferWithCount);
                    assert!(decision.announce_politely);
                } else {
                    assert_eq!(decision.open, OpenPolicy::OpenCardFocused);
                    assert!(!decision.announce_politely);
                }
            }
        }
    }

    #[test]
    fn press_binding_rejects_swaps_grace_presses_and_moves() {
        let card_a = CardFingerprint {
            id: "a".into(),
            revision: 1,
        };
        let card_b = CardFingerprint {
            id: "b".into(),
            revision: 2,
        };
        let settled = CardPressRecord {
            button_key: "approval-a-1-0".into(),
            card: card_a.clone(),
            age_at_down_ms: CARD_SETTLE_MS,
            settled_at_down: true,
        };
        assert!(press_permits_click(
            Some(&settled),
            "approval-a-1-0",
            &card_a,
            false
        ));
        assert!(!press_permits_click(None, "approval-a-1-0", &card_a, false));
        assert!(!press_permits_click(
            Some(&settled),
            "approval-b-2-0",
            &card_b,
            false
        ));
        assert!(!press_permits_click(
            Some(&settled),
            "approval-a-1-0",
            &card_b,
            false
        ));
        assert!(!press_permits_click(
            Some(&settled),
            "approval-a-1-0",
            &card_a,
            true
        ));
        let during_grace = CardPressRecord {
            age_at_down_ms: CARD_SETTLE_MS - 1,
            settled_at_down: false,
            ..settled
        };
        assert!(!press_permits_click(
            Some(&during_grace),
            "approval-a-1-0",
            &card_a,
            false
        ));
    }
}

#[cfg(kani)]
mod proofs {
    use super::*;

    fn any_route() -> ActionRoute {
        orbist_trace::skip!("Kani proof input generator");
        ActionRoute::ALL[usize::from(kani::any::<u8>() % 7)]
    }

    fn any_kind() -> GuardCardKind {
        orbist_trace::skip!("Kani proof input generator");
        GuardCardKind::ALL[usize::from(kani::any::<u8>() % 7)]
    }

    fn any_action_kind() -> CardActionKind {
        orbist_trace::skip!("Kani proof input generator");
        CardActionKind::ALL[usize::from(kani::any::<u8>() % 5)]
    }

    fn any_field() -> FieldState {
        orbist_trace::skip!("Kani proof input generator");
        FieldState::ALL[usize::from(kani::any::<u8>() % 3)]
    }

    fn any_action_input() -> CardActionInput {
        orbist_trace::skip!("Kani proof input generator");
        CardActionInput {
            route: any_route(),
            card_kind: any_kind(),
            action_kind: any_action_kind(),
            armed: if kani::any() {
                ArmState::Armed
            } else {
                ArmState::Unarmed
            },
            age_ms: kani::any(),
            repeat: if kani::any() {
                RepeatState::Held
            } else {
                RepeatState::Fresh
            },
            field_state: any_field(),
            command_state: if kani::any() {
                CommandState::Present
            } else {
                CommandState::Missing
            },
            location_state: if kani::any() {
                LocationState::Complete
            } else {
                LocationState::Missing
            },
            command_visibility: if kani::any() {
                CommandVisibility::AllVisible
            } else {
                CommandVisibility::Truncated
            },
            rememberable: if kani::any() {
                Rememberable::Yes
            } else {
                Rememberable::No
            },
        }
    }

    #[kani::proof]
    fn unarmed_card_never_allows_keyboard() {
        orbist_trace::skip!("Kani formal verification harness");
        let mut input = any_action_input();
        kani::assume(!input.route.is_click());
        input.armed = ArmState::Unarmed;
        assert_ne!(decide_card_action(input), CardActionDecision::Allow);
    }

    #[kani::proof]
    fn settling_card_never_allows_any_route() {
        orbist_trace::skip!("Kani formal verification harness");
        let input = any_action_input();
        kani::assume(input.age_ms < CARD_SETTLE_MS);
        assert_ne!(decide_card_action(input), CardActionDecision::Allow);
    }

    #[kani::proof]
    fn settling_after_arm_never_allows_any_route() {
        orbist_trace::skip!("Kani formal verification harness");
        let fp = CardFingerprint {
            id: String::new(),
            revision: 1,
        };
        let shown_at: u64 = kani::any();
        let armed_at: u64 = kani::any();
        let now: u64 = kani::any();
        kani::assume(armed_at >= shown_at && now >= armed_at);
        kani::assume(now.saturating_sub(armed_at) < CARD_SETTLE_MS);
        let mut state = CardGuardState::default();
        state.open_automatic(Some(fp.clone()), shown_at);
        state.arm_current(&fp, armed_at);
        let mut input = any_action_input();
        input.armed = state.arm_state(&fp);
        input.age_ms = state.age_ms(now);
        assert_ne!(decide_card_action(input), CardActionDecision::Allow);
    }

    #[kani::proof]
    fn held_repeat_never_allows_any_route() {
        orbist_trace::skip!("Kani formal verification harness");
        let mut input = any_action_input();
        input.repeat = RepeatState::Held;
        assert_ne!(decide_card_action(input), CardActionDecision::Allow);
    }

    #[kani::proof]
    fn composing_ime_never_allows_any_route() {
        orbist_trace::skip!("Kani formal verification harness");
        let mut input = any_action_input();
        input.field_state = FieldState::Composing;
        assert_ne!(decide_card_action(input), CardActionDecision::Allow);
    }

    #[kani::proof]
    fn focused_field_blocks_keyboard_entry() {
        orbist_trace::skip!("Kani formal verification harness");
        let mut input = any_action_input();
        input.field_state = FieldState::Focused;
        kani::assume(input.route.is_keyboard_entry());
        assert_ne!(decide_card_action(input), CardActionDecision::Allow);
    }

    #[kani::proof]
    fn missing_command_blocks_allow_actions() {
        orbist_trace::skip!("Kani formal verification harness");
        let mut input = any_action_input();
        input.card_kind = GuardCardKind::Approval;
        input.command_state = CommandState::Missing;
        kani::assume(matches!(
            input.action_kind,
            CardActionKind::AllowOnce | CardActionKind::AlwaysForProject
        ));
        assert_ne!(decide_card_action(input), CardActionDecision::Allow);
    }

    #[kani::proof]
    fn missing_location_blocks_allow_actions() {
        orbist_trace::skip!("Kani formal verification harness");
        let mut input = any_action_input();
        input.card_kind = GuardCardKind::Approval;
        input.location_state = LocationState::Missing;
        kani::assume(matches!(
            input.action_kind,
            CardActionKind::AllowOnce | CardActionKind::AlwaysForProject
        ));
        assert_ne!(decide_card_action(input), CardActionDecision::Allow);
    }

    #[kani::proof]
    fn truncated_command_blocks_allow_actions() {
        orbist_trace::skip!("Kani formal verification harness");
        let mut input = any_action_input();
        input.card_kind = GuardCardKind::Approval;
        input.command_visibility = CommandVisibility::Truncated;
        kani::assume(matches!(
            input.action_kind,
            CardActionKind::AllowOnce | CardActionKind::AlwaysForProject
        ));
        assert_ne!(decide_card_action(input), CardActionDecision::Allow);
    }

    #[kani::proof]
    fn not_rememberable_blocks_always_allow() {
        orbist_trace::skip!("Kani formal verification harness");
        let mut input = any_action_input();
        input.card_kind = GuardCardKind::Approval;
        input.rememberable = Rememberable::No;
        input.action_kind = CardActionKind::AlwaysForProject;
        assert_ne!(decide_card_action(input), CardActionDecision::Allow);
    }

    #[kani::proof]
    fn free_reply_never_approves_merges_deploys_or_consents() {
        orbist_trace::skip!("Kani formal verification harness");
        let mut input = any_action_input();
        input.action_kind = CardActionKind::FreeReply;
        kani::assume(matches!(
            input.card_kind,
            GuardCardKind::Approval
                | GuardCardKind::Merge
                | GuardCardKind::Deploy
                | GuardCardKind::DesktopConsent
        ));
        assert_ne!(decide_card_action(input), CardActionDecision::Allow);
    }

    #[kani::proof]
    fn automatic_open_defers_over_field_or_draft() {
        orbist_trace::skip!("Kani formal verification harness");
        let field_state = any_field();
        let draft_state = if kani::any() {
            DraftState::Present
        } else {
            DraftState::Empty
        };
        kani::assume(
            !matches!(field_state, FieldState::Clear) || matches!(draft_state, DraftState::Present),
        );
        let decision = decide_card_open(CardOpenInput {
            open_source: OpenSource::Automatic,
            field_state,
            draft_state,
            card_kind: any_kind(),
        });
        assert_eq!(decision.open, OpenPolicy::DeferWithCount);
        assert!(decision.announce_politely);
    }

    #[kani::proof]
    fn press_during_grace_or_after_move_never_permits_click() {
        orbist_trace::skip!("Kani formal verification harness");
        let card = CardFingerprint {
            id: String::new(),
            revision: kani::any(),
        };
        let age: u64 = kani::any();
        let settled: bool = kani::any();
        let moved: bool = kani::any();
        kani::assume(!settled || age < CARD_SETTLE_MS || moved);
        let press = CardPressRecord {
            button_key: String::new(),
            card: card.clone(),
            age_at_down_ms: age,
            settled_at_down: settled,
        };
        assert!(!press_permits_click(Some(&press), "", &card, moved));
    }

    #[kani::proof]
    fn press_on_different_card_revision_never_permits_click() {
        orbist_trace::skip!("Kani formal verification harness");
        let rev_a: u64 = kani::any();
        let rev_b: u64 = kani::any();
        kani::assume(rev_a != rev_b);
        let card_a = CardFingerprint {
            id: String::new(),
            revision: rev_a,
        };
        let card_b = CardFingerprint {
            id: String::new(),
            revision: rev_b,
        };
        let press = CardPressRecord {
            button_key: String::new(),
            card: card_a,
            age_at_down_ms: kani::any(),
            settled_at_down: kani::any(),
        };
        assert!(!press_permits_click(Some(&press), "", &card_b, false));
    }
}
