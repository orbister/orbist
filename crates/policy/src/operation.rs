use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::Permission;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Operation {
    pub actor: String,
    pub project: String,
    pub task: String,
    pub attempt: String,
    pub step: String,
    pub pin: String,
    pub selection: String,
    pub action: String,
    pub command_revision: u64,
    pub inputs: BTreeMap<String, String>,
    pub data_version: String,
    pub scope: String,
    pub destination: String,
    pub policy_revision: u64,
    pub config_revision: u64,
    pub secrets: BTreeMap<String, u64>,
}

#[cfg_attr(kani, derive(kani::Arbitrary))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Lifetime {
    Once,
    Always,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Grant {
    operation: Operation,
    lifetime: Lifetime,
}

impl Grant {
    #[must_use]
    pub fn operation(&self) -> &Operation {
        &self.operation
    }

    #[must_use]
    pub fn lifetime(&self) -> Lifetime {
        self.lifetime
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Review {
    operation: Operation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Outdated;

impl Review {
    #[must_use]
    pub fn of(operation: Operation) -> Self {
        Self { operation }
    }

    pub fn approve(self, current: &Operation, lifetime: Lifetime) -> Result<Grant, Outdated> {
        if self.operation == *current {
            Ok(Grant {
                operation: self.operation,
                lifetime,
            })
        } else {
            Err(Outdated)
        }
    }
}

#[must_use]
pub fn decide(permission: Permission, grant: Option<&Grant>, operation: &Operation) -> Permission {
    match (permission, grant) {
        (Permission::Ask, Some(grant)) if grant.operation == *operation => Permission::Allow,
        _ => permission,
    }
}

#[cfg(kani)]
mod proofs {
    #![allow(non_snake_case)]

    use super::*;

    fn make(actor: bool, command_revision: u64, policy_revision: u64) -> Operation {
        Operation {
            actor: if actor {
                "x".to_string()
            } else {
                String::new()
            },
            project: String::new(),
            task: String::new(),
            attempt: String::new(),
            step: String::new(),
            pin: String::new(),
            selection: String::new(),
            action: String::new(),
            command_revision,
            inputs: BTreeMap::new(),
            data_version: String::new(),
            scope: String::new(),
            destination: String::new(),
            policy_revision,
            config_revision: 0,
            secrets: BTreeMap::new(),
        }
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn review_of__keeps_the_operation() {
        let op = make(kani::any(), kani::any(), kani::any());
        let review = Review::of(op.clone());
        assert_eq!(review.operation, op);
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn review_approve__grants_only_the_identical_operation() {
        let reviewed = make(kani::any(), kani::any(), kani::any());
        let current = make(kani::any(), kani::any(), kani::any());
        let lifetime: Lifetime = kani::any();
        let same = reviewed == current;
        let result = Review::of(reviewed.clone()).approve(&current, lifetime);
        match result {
            Ok(grant) => {
                assert!(same);
                assert_eq!(grant.operation, current);
                assert_eq!(grant.lifetime, lifetime);
            }
            Err(Outdated) => assert!(!same),
        }
        kani::cover!(!same);
        kani::cover!(same);
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn grant_operation__returns_the_approved_operation() {
        let op = make(kani::any(), kani::any(), kani::any());
        let lifetime: Lifetime = kani::any();
        let grant = Grant {
            operation: op.clone(),
            lifetime,
        };
        assert_eq!(*grant.operation(), op);
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn grant_lifetime__returns_the_approved_lifetime() {
        let lifetime: Lifetime = kani::any();
        let grant = Grant {
            operation: make(kani::any(), kani::any(), kani::any()),
            lifetime,
        };
        assert_eq!(grant.lifetime(), lifetime);
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn decide__grant_only_turns_ask_into_allow_for_identical_operation() {
        let granted = make(kani::any(), kani::any(), kani::any());
        let asked = make(kani::any(), kani::any(), kani::any());
        let permission: Permission = kani::any();
        let lifetime: Lifetime = kani::any();
        let grant = Grant {
            operation: granted.clone(),
            lifetime,
        };
        let with = super::decide(permission, Some(&grant), &asked);
        let without = super::decide(permission, None, &asked);
        assert_eq!(without, permission);
        if permission == Permission::Deny {
            assert_eq!(with, Permission::Deny);
        }
        if permission == Permission::Allow {
            assert_eq!(with, Permission::Allow);
        }
        if permission == Permission::Ask {
            assert_eq!(with == Permission::Allow, granted == asked);
            assert!(with != Permission::Deny);
        }
        kani::cover!(permission == Permission::Ask && granted == asked);
        kani::cover!(permission == Permission::Ask && granted != asked);
    }
}
