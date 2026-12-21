mod channels;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Access, HOME_MAJOR, ProtocolVersion};
pub use channels::{classify, known_push};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Id {
    Number(u64),
    Text(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum Frame {
    Invoke {
        id: Id,
        channel: String,
        args: Vec<Value>,
    },
    Push {
        seq: u64,
        channel: String,
        payload: Value,
    },
    Result {
        id: Id,
        #[serde(flatten)]
        response: Response,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Response {
    Success {
        ok: Flag<true>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        value: Option<Value>,
    },
    Failure {
        ok: Flag<false>,
        error: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Flag<const EXPECTED: bool>;

impl<const EXPECTED: bool> Serialize for Flag<EXPECTED> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bool(EXPECTED)
    }
}

impl<'de, const EXPECTED: bool> Deserialize<'de> for Flag<EXPECTED> {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        if bool::deserialize(deserializer)? == EXPECTED {
            Ok(Self)
        } else {
            Err(serde::de::Error::custom("unexpected result flag"))
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedSessions {
    pub stopped: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub enum Effect {
    Read,
    Change,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub enum Reach {
    Views,
    Work,
    Home,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Denial {
    #[error("unknown request")]
    Unknown,
    #[error("request effect or reach mismatch")]
    Scope,
    #[error("update the peer to make changes")]
    Peer,
    #[error("update the home to make changes")]
    Home,
}

pub fn authorize(
    peer: ProtocolVersion,
    origin: Reach,
    effect: Effect,
    channel: &str,
    args: &[Value],
) -> Result<Effect, Denial> {
    if classify(channel).ok_or(Denial::Unknown)? != (effect, origin) {
        return Err(Denial::Scope);
    }
    let access = match origin {
        Reach::Views => Access::View,
        Reach::Home | Reach::Work => Access::Work,
    };
    if effect == Effect::Read
        || access.window().contains(&peer.major)
        || (origin == Reach::Views && split_exception(channel, args))
    {
        return Ok(effect);
    }
    Err(if peer.major < HOME_MAJOR {
        Denial::Peer
    } else {
        Denial::Home
    })
}

fn split_exception(channel: &str, args: &[Value]) -> bool {
    match (channel, args) {
        ("inf:converse", [Value::String(text)]) => {
            !text.trim().is_empty() && text.encode_utf16().count() <= 20_000
        }
        ("inf:home-update:install" | "inf:home-update:later", []) => true,
        ("inf:home-update:install", [Value::Object(options)]) => {
            options.iter().all(|(key, value)| {
                matches!(key.as_str(), "now" | "allowPasswordFree") && value == true
            })
        }
        _ => false,
    }
}

pub struct HomeFeatures {
    major: u16,
    connection: bool,
    home_update: bool,
    messages_while_reading: bool,
}

impl HomeFeatures {
    #[must_use]
    pub fn new(major: u16, capabilities: &[&str], changes: &[&str]) -> Self {
        orbist_trace::skip!("Retains only the three advertised flags used for compatibility");
        Self {
            major,
            connection: capabilities.contains(&"connection"),
            home_update: changes.contains(&"home-update"),
            messages_while_reading: changes.contains(&"messages-while-reading"),
        }
    }

    #[must_use]
    pub fn can_update(&self) -> bool {
        orbist_trace::skip!("Pure check on the negotiated home features");
        self.connection && (self.major >= 17 || self.home_update)
    }

    #[must_use]
    pub fn hears_while_reading(&self, view_major: u16) -> bool {
        orbist_trace::skip!("Pure check on the negotiated push behavior");
        self.major >= 16 || self.major > view_major || self.messages_while_reading
    }
}

#[cfg(kani)]
mod proofs {
    #![allow(non_snake_case)]

    use super::*;

    #[kani::proof]
    #[kani::unwind(24)]
    fn authorize__work_mutation_requires_matching_reach_effect_and_major() {
        let peer: ProtocolVersion = kani::any();
        let reach: Reach = kani::any();
        let effect: Effect = kani::any();
        let decision = super::authorize(peer, reach, effect, "inf:work:action-gate", &[]);
        if reach != Reach::Work || effect != Effect::Change {
            assert_eq!(decision, Err(Denial::Scope));
        } else if peer.major == 16 {
            assert_eq!(decision, Ok(Effect::Change));
        } else {
            assert_eq!(
                decision,
                Err(if peer.major < 16 {
                    Denial::Peer
                } else {
                    Denial::Home
                })
            );
        }
        kani::cover!(decision.is_ok());
        kani::cover!(decision == Err(Denial::Peer) && peer.major == 15);
        kani::cover!(decision == Err(Denial::Home));
    }

    #[kani::proof]
    #[kani::unwind(24)]
    fn authorize__unknown_requests_refused_and_scoped_reads_survive_skew() {
        let peer = kani::any();
        let reach = kani::any();
        let effect = kani::any();
        assert_eq!(
            super::authorize(peer, reach, effect, "inf:unknown", &[]),
            Err(Denial::Unknown)
        );
        let read = super::authorize(peer, reach, effect, "inf:accounts:list", &[]);
        assert_eq!(
            read.is_ok(),
            reach == Reach::Views && effect == Effect::Read
        );
        kani::cover!(read.is_ok() && peer.major == u16::MAX);
    }

    #[kani::proof]
    #[kani::unwind(22)]
    fn authorize__view_changes_require_the_window_unless_explicitly_excepted() {
        let peer: ProtocolVersion = kani::any();
        let change = super::authorize(peer, Reach::Views, Effect::Change, "inf:accounts:add", &[]);
        assert_eq!(change.is_ok(), matches!(peer.major, 15 | 16));
        assert!(
            super::authorize(
                peer,
                Reach::Views,
                Effect::Change,
                "inf:home-update:later",
                &[]
            )
            .is_ok()
        );
        assert!(
            super::authorize(
                peer,
                Reach::Views,
                Effect::Read,
                "inf:home-update:later",
                &[]
            )
            .is_err()
        );
        kani::cover!(peer.major == 15 && change.is_ok());
        kani::cover!(peer.major == 14 && change.is_err());
    }

    #[kani::proof]
    #[kani::unwind(24)]
    fn split_exception__only_plain_messages_and_expected_update_shapes() {
        let blank = kani::any();
        let message = Value::String(if blank { " " } else { "x" }.to_owned());
        assert_eq!(
            super::split_exception("inf:converse", std::slice::from_ref(&message)),
            !blank
        );
        assert!(!super::split_exception("inf:converse", &[Value::Null]));
        assert!(!super::split_exception("inf:home-update:later", &[message]));
        assert!(super::split_exception("inf:home-update:install", &[]));
        assert!(!super::split_exception(
            "inf:home-update:install",
            &[Value::Bool(true)]
        ));
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn home_features_new__no_implicit_grants() {
        let major = kani::any();
        let home = HomeFeatures::new(major, &[], &[]);
        assert!(!home.connection && !home.home_update && !home.messages_while_reading);
        assert_eq!(home.major, major);
    }

    #[kani::proof]
    #[kani::unwind(13)]
    fn home_features_can_update__requires_connection_and_supported_change() {
        let major = kani::any();
        let connection = kani::any();
        let change = kani::any();
        let capabilities = [if connection { "connection" } else { "other" }];
        let changes = [if change { "home-update" } else { "other" }];
        let home = HomeFeatures::new(major, &capabilities, &changes);
        assert_eq!(home.can_update(), connection && (major >= 17 || change));
    }

    #[kani::proof]
    #[kani::unwind(24)]
    fn home_features_hears_while_reading__legacy_views_need_named_change_or_newer_home() {
        let home_major = kani::any();
        let view_major = kani::any();
        let change = kani::any();
        let changes = [if change {
            "messages-while-reading"
        } else {
            "home-update"
        }];
        let home = HomeFeatures::new(home_major, &[], &changes);
        assert_eq!(
            !home.hears_while_reading(view_major),
            home_major < 16 && home_major <= view_major && !change
        );
    }
}
