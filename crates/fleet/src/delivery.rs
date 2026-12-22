use orbist_protocol::AttemptState;

#[must_use]
pub fn on_offer(held: Option<&AttemptState>) -> Option<AttemptState> {
    held.is_none().then_some(AttemptState::Running)
}

#[must_use]
pub fn on_withdrawal(held: Option<&AttemptState>) -> Option<AttemptState> {
    matches!(
        held,
        None | Some(AttemptState::Pending | AttemptState::Running)
    )
    .then(|| AttemptState::Failed {
        reason: "withdrawn by home".to_owned(),
    })
}

#[cfg(kani)]
mod proofs {
    #![allow(non_snake_case)]
    use super::*;

    fn state() -> Option<AttemptState> {
        match kani::any::<u8>() % 5 {
            0 => None,
            1 => Some(AttemptState::Pending),
            2 => Some(AttemptState::Running),
            3 => Some(AttemptState::Completed {
                output: String::new(),
            }),
            _ => Some(AttemptState::Failed {
                reason: String::new(),
            }),
        }
    }

    #[kani::proof]
    fn on_offer__existing_attempts_are_never_launched_again() {
        let held = state();
        let update = super::on_offer(held.as_ref());
        assert_eq!(update.is_some(), held.is_none());
        if let Some(next) = &update {
            assert_eq!(*next, AttemptState::Running);
            assert!(super::on_offer(Some(next)).is_none());
        }
        kani::cover!(update.is_some());
        kani::cover!(held.as_ref().is_some_and(AttemptState::is_final));
    }

    #[kani::proof]
    #[kani::unwind(18)]
    fn on_withdrawal__preserve_final_results_and_fence_late_offers() {
        let held = state();
        let update = super::on_withdrawal(held.as_ref());
        assert_eq!(
            update.is_none(),
            held.as_ref().is_some_and(AttemptState::is_final)
        );
        if let Some(withdrawn) = &update {
            assert!(
                matches!(withdrawn,AttemptState::Failed{reason} if reason=="withdrawn by home")
            );
            assert!(super::on_offer(Some(withdrawn)).is_none());
        }
        kani::cover!(held.is_none() && update.is_some());
    }
}
