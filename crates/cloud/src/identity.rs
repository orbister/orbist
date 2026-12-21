use crate::{Id, Reason, random};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Issuer {
    GitHub,
    Google,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Subject {
    pub issuer: Issuer,
    pub subject: String,
}

#[derive(Debug)]
pub struct Claims {
    pub issuer: Issuer,
    pub audience: String,
    pub subject: String,
    pub email: String,
    pub login: Option<String>,
    pub nonce: [u8; 32],
    pub expires: u64,
}

pub trait OidcClient {
    fn authenticate(&self, issuer: Issuer, nonce: &[u8; 32]) -> Result<Claims, Reason>;
    fn discover(&self, subject: &Subject) -> Result<Vec<Id>, Reason>;
    fn audience(&self, _: Issuer) -> Option<String> {
        None
    }
    fn available(&self, _: Issuer) -> bool {
        orbist_trace::skip!("Clients without provider configuration support both issuers");
        true
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct IdentityView {
    pub subject: Subject,
    pub display_name: String,
    pub locked: Vec<Id>,
}

#[derive(Clone, Copy)]
pub enum SignIn {
    Skip,
    Provider(Issuer),
}

#[derive(Default, Serialize, Deserialize)]
pub struct Profile {
    skipped: bool,
    signed_in: Option<Subject>,
}

fn visible_name(value: &str) -> bool {
    orbist_trace::skip!("Checks private identity text without recording the claim");
    !value.trim().is_empty() && value.len() <= 255 && !value.contains(char::is_control)
}

impl Profile {
    #[must_use]
    pub fn prompt(&self, required: bool) -> bool {
        self.signed_in.is_none() && (required || !self.skipped)
    }
    pub fn sign_in(
        &mut self,
        choice: SignIn,
        client: &dyn OidcClient,
        audience: &str,
        now: u64,
    ) -> Result<Option<IdentityView>, Reason> {
        orbist_trace::skip!("The service records sign-in without personal claims or credentials");
        let SignIn::Provider(issuer) = choice else {
            self.skipped = true;
            self.signed_in = None;
            return Ok(None);
        };
        let nonce = random();
        let claims = client.authenticate(issuer, &nonce)?;
        if claims.issuer != issuer
            || claims.nonce != nonce
            || audience.is_empty()
            || claims.audience != audience
            || claims.expires <= now
            || !visible_name(&claims.subject)
        {
            return Err(Reason::Denied);
        }
        let subject = Subject {
            issuer,
            subject: claims.subject,
        };
        let locked = client.discover(&subject)?;
        self.signed_in = Some(Subject {
            issuer,
            subject: subject.subject.clone(),
        });
        let display_name = match claims.login {
            Some(login) if visible_name(&login) => login,
            _ if visible_name(&claims.email) => claims.email,
            _ => subject.subject.clone(),
        };
        Ok(Some(IdentityView {
            subject,
            display_name,
            locked,
        }))
    }
}

#[cfg(kani)]
mod proofs {
    #![allow(non_snake_case, dead_code)]
    use super::*;
    use std::cell::Cell;

    fn nonce<const N: usize>() -> [u8; N] {
        [0; N]
    }

    fn ascii_name(value: &str) -> bool {
        assert!(value.len() <= 2 && value.is_ascii());
        let bytes = value.as_bytes();
        bytes.iter().any(|&b| b != b' ') && bytes.iter().all(|b| !b.is_ascii_control())
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn visible_name__ascii_claims() {
        let value = match kani::any::<u8>() % 5 {
            0 => "s",
            1 => " ",
            2 => "m",
            3 => "l",
            _ => "s\n",
        };
        assert_eq!(super::visible_name(value), ascii_name(value));
    }

    struct Client {
        fault: u8,
        expires: u64,
        discovered: Cell<bool>,
    }

    impl OidcClient for Client {
        fn authenticate(&self, issuer: Issuer, nonce: &[u8; 32]) -> Result<Claims, Reason> {
            assert_eq!(issuer, Issuer::GitHub);
            if self.fault == 1 {
                return Err(Reason::Unavailable);
            }
            let mut nonce = *nonce;
            if self.fault == 2 {
                nonce[31] ^= 1;
            }
            Ok(Claims {
                issuer: if self.fault == 3 {
                    Issuer::Google
                } else {
                    issuer
                },
                audience: if self.fault == 4 { "b" } else { "a" }.into(),
                subject: match self.fault {
                    5 => " ",
                    6 => "s\n",
                    _ => "s",
                }
                .into(),
                email: "m".into(),
                login: Some("l".into()),
                nonce,
                expires: self.expires,
            })
        }

        fn discover(&self, subject: &Subject) -> Result<Vec<Id>, Reason> {
            assert_eq!(subject.issuer, Issuer::GitHub);
            assert_eq!(subject.subject, "s");
            self.discovered.set(true);
            if self.fault == 7 {
                return Err(Reason::Unavailable);
            }
            Ok(vec![Id::default()])
        }
    }

    #[kani::proof]
    fn profile_prompt__skip_is_respected_unless_needed() {
        let skipped = kani::any();
        let signed = kani::any();
        let required = kani::any();
        let profile = Profile {
            skipped,
            signed_in: if signed {
                Some(Subject {
                    issuer: Issuer::Google,
                    subject: String::new(),
                })
            } else {
                None
            },
        };
        assert_eq!(profile.prompt(required), !signed && (!skipped || required));
    }

    #[kani::proof]
    #[kani::unwind(2)]
    #[kani::stub(crate::envelope::random, nonce)]
    fn profile_sign_in__skip_never_authenticates_or_discovers() {
        let mut profile = Profile::default();
        let client = Client {
            fault: 1,
            expires: 0,
            discovered: Cell::new(false),
        };
        assert_eq!(
            profile.sign_in(SignIn::Skip, &client, "a", kani::any()),
            Ok(None)
        );
        assert!(!profile.prompt(false));
        assert!(profile.prompt(true));
        assert!(!client.discovered.get());
    }

    fn rejecting(fault: u8) -> (Profile, Client, u64) {
        let client = Client {
            fault,
            expires: kani::any(),
            discovered: Cell::new(false),
        };
        (Profile::default(), client, kani::any())
    }

    fn rejected(profile: &Profile, client: &Client, now: u64) {
        assert!(!client.discovered.get());
        assert!(profile.signed_in.is_none());
        kani::cover!(now < client.expires);
    }

    #[kani::proof]
    #[kani::unwind(33)]
    #[kani::stub(crate::envelope::random, nonce)]
    #[kani::stub(super::visible_name, ascii_name)]
    fn profile_sign_in__authentication_unavailable_prevents_discovery() {
        let (mut profile, client, now) = rejecting(1);
        let result = profile.sign_in(SignIn::Provider(Issuer::GitHub), &client, "a", now);
        rejected(&profile, &client, now);
        assert_eq!(result, Err(Reason::Unavailable));
        std::mem::forget((profile, result));
    }

    #[kani::proof]
    #[kani::unwind(33)]
    #[kani::stub(crate::envelope::random, nonce)]
    #[kani::stub(super::visible_name, ascii_name)]
    fn profile_sign_in__nonce_mismatch_prevents_discovery() {
        let (mut profile, client, now) = rejecting(2);
        let result = profile.sign_in(SignIn::Provider(Issuer::GitHub), &client, "a", now);
        rejected(&profile, &client, now);
        assert_eq!(result, Err(Reason::Denied));
        std::mem::forget((profile, result));
    }

    #[kani::proof]
    #[kani::unwind(33)]
    #[kani::stub(crate::envelope::random, nonce)]
    #[kani::stub(super::visible_name, ascii_name)]
    fn profile_sign_in__issuer_mismatch_prevents_discovery() {
        let (mut profile, client, now) = rejecting(3);
        let result = profile.sign_in(SignIn::Provider(Issuer::GitHub), &client, "a", now);
        rejected(&profile, &client, now);
        assert_eq!(result, Err(Reason::Denied));
        std::mem::forget((profile, result));
    }

    #[kani::proof]
    #[kani::unwind(33)]
    #[kani::stub(crate::envelope::random, nonce)]
    #[kani::stub(super::visible_name, ascii_name)]
    fn profile_sign_in__audience_mismatch_prevents_discovery() {
        let (mut profile, client, now) = rejecting(4);
        let result = profile.sign_in(SignIn::Provider(Issuer::GitHub), &client, "a", now);
        rejected(&profile, &client, now);
        assert_eq!(result, Err(Reason::Denied));
        std::mem::forget((profile, result));
    }

    #[kani::proof]
    #[kani::unwind(33)]
    #[kani::stub(crate::envelope::random, nonce)]
    #[kani::stub(super::visible_name, ascii_name)]
    fn profile_sign_in__blank_subject_prevents_discovery() {
        let (mut profile, client, now) = rejecting(5);
        let result = profile.sign_in(SignIn::Provider(Issuer::GitHub), &client, "a", now);
        rejected(&profile, &client, now);
        assert_eq!(result, Err(Reason::Denied));
        std::mem::forget((profile, result));
    }

    #[kani::proof]
    #[kani::unwind(33)]
    #[kani::stub(crate::envelope::random, nonce)]
    #[kani::stub(super::visible_name, ascii_name)]
    fn profile_sign_in__control_character_subject_prevents_discovery() {
        let (mut profile, client, now) = rejecting(6);
        let result = profile.sign_in(SignIn::Provider(Issuer::GitHub), &client, "a", now);
        rejected(&profile, &client, now);
        assert_eq!(result, Err(Reason::Denied));
        std::mem::forget((profile, result));
    }

    #[kani::proof]
    #[kani::unwind(33)]
    #[kani::stub(crate::envelope::random, nonce)]
    #[kani::stub(super::visible_name, ascii_name)]
    fn profile_sign_in__discovery_failure_never_publishes_a_subject() {
        let mut profile = Profile::default();
        let now = kani::any();
        let client = Client {
            fault: 7,
            expires: kani::any(),
            discovered: Cell::new(false),
        };
        let result = profile.sign_in(SignIn::Provider(Issuer::GitHub), &client, "a", now);
        assert_eq!(client.discovered.get(), now < client.expires);
        assert!(result.is_err());
        assert!(profile.signed_in.is_none());
        kani::cover!(client.discovered.get() && result.is_err());
        std::mem::forget((profile, result));
    }

    #[kani::proof]
    #[kani::unwind(33)]
    #[kani::stub(crate::envelope::random, nonce)]
    #[kani::stub(super::visible_name, ascii_name)]
    fn profile_sign_in__only_unexpired_claims_publish_after_discovery() {
        let mut profile = Profile::default();
        let now = kani::any();
        let expires = kani::any();
        let client = Client {
            fault: 0,
            expires,
            discovered: Cell::new(false),
        };
        let result = profile.sign_in(SignIn::Provider(Issuer::GitHub), &client, "a", now);
        let discovered = now < expires;
        assert_eq!(client.discovered.get(), discovered);
        assert_eq!(profile.signed_in.is_some(), discovered);
        assert_eq!(result.is_ok(), profile.signed_in.is_some());
        if let Ok(Some(view)) = &result {
            assert_eq!(view.display_name, "l");
            assert_eq!(view.subject.subject, "s");
            assert_eq!(view.locked.len(), 1);
        } else {
            assert!(result.is_err());
        }
        kani::cover!(result.is_ok() && expires == u64::MAX);
        kani::cover!(now == expires && !discovered);
        std::mem::forget((profile, result));
    }
}
