pub const UNUSED: &str = "not in use";

pub fn removal_allowed(current: Option<(bool, &str)>, expected: Option<&str>) -> bool {
    orbist_trace::skip!("Legacy clients can confirm only an unused reference");
    write_allowed(current, Some(expected.unwrap_or(UNUSED)), true)
}

pub fn write_allowed(current: Option<(bool, &str)>, confirmed: Option<&str>, stored: bool) -> bool {
    orbist_trace::skip!("Never trace the credential reference or its affected uses");
    match (current, confirmed) {
        (None, None) => !stored,
        (Some((false, usage)), Some(expected)) => usage == expected,
        _ => false,
    }
}

pub fn unauthorized_status(code: i64) -> bool {
    orbist_trace::skip!("Classifies only the numeric response code");
    matches!(code, 401 | 403)
}

#[cfg(kani)]
mod proofs {
    use super::*;

    #[kani::proof]
    #[kani::unwind(12)]
    fn write_allowed__credential_consent() {
        orbist_trace::skip!("Bounded proof over synthetic credential metadata");
        let existing: bool = kani::any();
        let protected: bool = kani::any();
        let stored: bool = kani::any();
        let confirmed: bool = kani::any();
        let changed: bool = kani::any();
        let unused: bool = kani::any();
        let usage = if unused { UNUSED } else { "a" };
        let current = existing.then_some((protected, usage));
        let expected = confirmed.then_some(if changed { "b" } else { usage });
        if write_allowed(current, expected, stored) {
            assert_eq!(existing, confirmed);
            assert!(if existing {
                !protected && !changed
            } else {
                !stored
            });
        }
    }

    #[kani::proof]
    #[kani::unwind(12)]
    fn removal_allowed__credential_consent() {
        let existing: bool = kani::any();
        let protected: bool = kani::any();
        let confirmed: bool = kani::any();
        let changed: bool = kani::any();
        let unused: bool = kani::any();
        let usage = if unused { UNUSED } else { "a" };
        let current = existing.then_some((protected, usage));
        let expected = confirmed.then_some(if changed { "b" } else { usage });
        assert_eq!(
            removal_allowed(current, expected),
            existing && !protected && if confirmed { !changed } else { unused }
        );
    }

    #[kani::proof]
    #[kani::unwind(12)]
    fn unauthorized_status__only_authentication_codes() {
        orbist_trace::skip!("Bounded proof over response codes");
        let code: u16 = kani::any();
        assert_eq!(
            unauthorized_status(i64::from(code)),
            code == 401 || code == 403
        );
    }
}
