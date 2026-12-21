use std::{collections::BTreeSet, ops::RangeInclusive};

use serde::{Deserialize, Serialize};

use crate::ProtocolError;

pub const HOME_MAJOR: u16 = 16;
pub const VIEW_FLOOR: u16 = 15;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub struct ProtocolVersion {
    pub major: u16,
    pub minor: u16,
}

impl ProtocolVersion {
    pub const CURRENT: Self = Self {
        major: HOME_MAJOR,
        minor: 0,
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub enum Role {
    Coordinator,
    Standby,
    Witness,
    Worker,
    Phone,
}

impl Role {
    #[must_use]
    pub fn access(self) -> Access {
        match self {
            Self::Phone => Access::View,
            Self::Coordinator | Self::Standby | Self::Witness | Self::Worker => Access::Work,
        }
    }

    #[must_use]
    pub fn runs_work(self) -> bool {
        matches!(self, Self::Coordinator | Self::Standby | Self::Worker)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub enum Access {
    Work,
    View,
}

impl Access {
    #[must_use]
    pub fn window(self) -> RangeInclusive<u16> {
        match self {
            Self::Work => HOME_MAJOR..=HOME_MAJOR,
            Self::View => VIEW_FLOOR..=HOME_MAJOR,
        }
    }

    pub fn admit(self, major: u16) -> Result<(), ProtocolError> {
        orbist_trace::skip!("Pure protocol major version window check");
        let window = self.window();
        if window.contains(&major) {
            Ok(())
        } else {
            Err(ProtocolError::MajorOutOfWindow {
                offered: major,
                floor: *window.start(),
                ceiling: *window.end(),
            })
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Advertisement {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<std::net::SocketAddr>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub route: Option<String>,
    pub version: ProtocolVersion,
    pub capabilities: BTreeSet<String>,
}

impl Advertisement {
    #[must_use]
    pub fn new(version: ProtocolVersion, capabilities: &[&str]) -> Self {
        orbist_trace::skip!("Creates an unbound protocol advertisement");
        let mut offered = BTreeSet::new();
        offered.extend(capabilities.iter().map(ToString::to_string));
        Self {
            address: None,
            route: None,
            version,
            capabilities: offered,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Negotiated {
    pub version: ProtocolVersion,
    pub capabilities: BTreeSet<String>,
}

impl Negotiated {
    #[must_use]
    pub fn allows(&self, capability: &str) -> bool {
        self.capabilities.contains(capability)
    }

    #[must_use]
    pub fn summary(&self, local: ProtocolVersion, remote_role: Role) -> String {
        orbist_trace::skip!("Pure summary formatting for negotiated protocol versions");
        let kind = match remote_role.access() {
            Access::View => "view",
            Access::Work => "worker",
        };
        format!(
            "accepted {kind} on protocol v{}.{} with home v{}.{}",
            self.version.major, self.version.minor, local.major, local.minor
        )
    }
}

pub fn negotiate(
    local: &Advertisement,
    remote: &Advertisement,
    remote_role: Role,
) -> Result<Negotiated, ProtocolError> {
    orbist_trace::skip!("Pure compatibility check before the session is accepted");
    remote_role.access().admit(remote.version.major)?;
    let mut capabilities = BTreeSet::new();
    for capability in &local.capabilities {
        if remote.capabilities.contains(capability) {
            capabilities.insert(capability.clone());
        }
    }
    Ok(Negotiated {
        version: local.version.min(remote.version),
        capabilities,
    })
}

#[cfg(kani)]
mod proofs {
    #![allow(non_snake_case)]

    use super::*;

    #[kani::proof]
    fn role_access__only_a_phone_can_use_view_compatibility() {
        let role: Role = kani::any();
        assert_eq!(role.access() == Access::View, role == Role::Phone);
    }

    #[kani::proof]
    fn role_runs_work__neither_witness_nor_phone_executes() {
        let role: Role = kani::any();
        assert_eq!(
            role.runs_work(),
            !matches!(role, Role::Witness | Role::Phone)
        );
        assert!(!role.runs_work() || role.access() == Access::Work);
    }

    #[kani::proof]
    fn access_window__published_major_versions() {
        let major: u16 = kani::any();
        assert_eq!(
            Access::View.window().contains(&major),
            matches!(major, 15 | 16)
        );
        assert_eq!(Access::Work.window().contains(&major), major == 16);
        assert_eq!(ProtocolVersion::CURRENT.major, 16);
    }

    #[kani::proof]
    fn access_admit__refusal_names_the_offer_and_exact_window() {
        let major = kani::any();
        let access: Access = kani::any();
        let admitted = access.admit(major);
        let floor = if access == Access::Work { 16 } else { 15 };
        if (floor..=16).contains(&major) {
            assert!(admitted.is_ok());
        } else {
            assert!(matches!(admitted, Err(ProtocolError::MajorOutOfWindow {
                offered, floor: min, ceiling: 16
            }) if offered == major && floor == min));
        }
        kani::cover!(major == 15 && admitted.is_err());
        kani::cover!(major == 15 && admitted.is_ok());
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn advertisement_new__unbound_with_the_offered_capability() {
        let version = kani::any();
        let offer = Advertisement::new(version, &["a"]);
        assert_eq!(offer.version, version);
        assert!(offer.address.is_none() && offer.route.is_none());
        assert!(offer.capabilities.contains("a"));
        assert_eq!(offer.capabilities.len(), 1);
        std::mem::forget(offer);
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn negotiated_allows__only_listed_capabilities() {
        let mut agreement = Negotiated {
            version: kani::any(),
            capabilities: BTreeSet::new(),
        };
        assert!(!agreement.allows("a"));
        agreement.capabilities.insert("a".to_owned());
        assert!(agreement.allows("a"));
        assert!(!agreement.allows("b"));
        std::mem::forget(agreement);
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn negotiate__remote_role_window_and_lowest_common_version() {
        let local = Advertisement::new(
            ProtocolVersion {
                major: 16,
                minor: kani::any(),
            },
            &[],
        );
        let remote = Advertisement::new(kani::any(), &[]);
        let role = kani::any();
        let result = super::negotiate(&local, &remote, role);
        let major = remote.version.major;
        if major == 16 || major == 15 && role == Role::Phone {
            let agreement = result.as_ref().unwrap();
            assert_eq!(agreement.version.major, major);
            assert_eq!(
                agreement.version.minor,
                if major == 15 {
                    remote.version.minor
                } else {
                    remote.version.minor.min(local.version.minor)
                }
            );
            assert!(agreement.capabilities.is_empty());
        } else {
            assert!(
                matches!(&result,Err(ProtocolError::MajorOutOfWindow { offered, .. }) if *offered == major)
            );
        }
        kani::cover!(major == 15 && result.is_ok());
        kani::cover!(role == Role::Witness && major == 15 && result.is_err());
        std::mem::forget((local, remote, result));
    }

    #[kani::proof]
    #[kani::unwind(2)]
    fn negotiate__one_sided_capabilities_are_never_enabled() {
        let local = Advertisement::new(ProtocolVersion::CURRENT, &["a"]);
        let shared = kani::any();
        let remote =
            Advertisement::new(ProtocolVersion::CURRENT, &[if shared { "a" } else { "b" }]);
        let result = super::negotiate(&local, &remote, Role::Worker);
        let agreement = result.as_ref().unwrap();
        assert_eq!(agreement.allows("a"), shared);
        assert!(!agreement.allows("b"));
        assert_eq!(agreement.capabilities.len(), usize::from(shared));
        std::mem::forget((result, local, remote));
    }
}
