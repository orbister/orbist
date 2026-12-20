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
        let same = reviewed.actor == current.actor
            && reviewed.command_revision == current.command_revision
            && reviewed.policy_revision == current.policy_revision;
        let result = Review::of(reviewed).approve(&current, lifetime);
        match &result {
            Ok(grant) => {
                assert!(same);
                assert_eq!(grant.operation, current);
                assert_eq!(grant.lifetime, lifetime);
            }
            Err(Outdated) => {
                assert!(!same);
            }
        }
        std::mem::forget(result);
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
        let same = granted.actor == asked.actor
            && granted.command_revision == asked.command_revision
            && granted.policy_revision == asked.policy_revision;
        let grant = Grant {
            operation: granted,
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
            assert_eq!(with == Permission::Allow, same);
            assert!(with != Permission::Deny);
        }
        kani::cover!(permission == Permission::Ask && same);
        kani::cover!(permission == Permission::Ask && !same);
    }

    fn context(changes: u8) -> Operation {
        let value = |bit: u8| if changes & bit == 0 { "a" } else { "b" }.to_owned();
        Operation {
            project: value(1),
            task: value(2),
            attempt: value(4),
            step: value(8),
            pin: value(16),
            action: value(32),
            data_version: value(64),
            config_revision: u64::from(changes & 128 != 0),
            ..make(false, 0, 0)
        }
    }

    #[kani::proof]
    #[kani::unwind(2)]
    fn review_approve__binds_context() {
        let changes = kani::any();
        let current = context(changes);
        let result = Review::of(context(0)).approve(&current, kani::any());
        assert_eq!(result.is_ok(), changes == 0);
        kani::cover!(result.is_ok());
        kani::cover!(result.is_err());
        std::mem::forget(result);
    }

    #[kani::proof]
    #[kani::unwind(2)]
    fn decide__binds_context() {
        let changes = kani::any();
        let current = context(changes);
        let grant = Grant {
            operation: context(0),
            lifetime: kani::any(),
        };
        let result = super::decide(Permission::Ask, Some(&grant), &current);
        assert_eq!(
            result,
            if changes == 0 {
                Permission::Allow
            } else {
                Permission::Ask
            }
        );
        kani::cover!(result == Permission::Allow);
        kani::cover!(result == Permission::Ask);
    }

    fn bound_operation(changes: u8, inputs: bool, secrets: bool) -> Operation {
        let value = |bit: u8| if changes & bit == 0 { "a" } else { "b" }.to_owned();
        let mut op = make(false, 0, 0);
        op.selection = value(1);
        op.scope = value(2);
        op.destination = value(4);
        if inputs {
            op.inputs.insert("i".to_owned(), value(8));
        }
        if secrets {
            op.secrets
                .insert("s".to_owned(), 1 + u64::from(changes & 16 != 0));
        }
        op
    }

    #[kani::proof]
    #[kani::unwind(2)]
    fn review_approve__binds_account_scope_destination_and_inputs() {
        let changes = kani::any::<u8>() & 0b01111;
        let current = bound_operation(changes, true, false);
        let result = Review::of(bound_operation(0, true, false)).approve(&current, kani::any());
        assert_eq!(result.is_ok(), changes == 0);
        kani::cover!(result.is_ok());
        kani::cover!(result.is_err());
        std::mem::forget(result);
        std::mem::forget(current);
    }

    #[kani::proof]
    #[kani::unwind(2)]
    fn review_approve__binds_account_scope_destination_and_secret_version() {
        let changes = kani::any::<u8>() & 0b10111;
        let current = bound_operation(changes, false, true);
        let result = Review::of(bound_operation(0, false, true)).approve(&current, kani::any());
        assert_eq!(result.is_ok(), changes == 0);
        kani::cover!(result.is_ok());
        kani::cover!(result.is_err());
        std::mem::forget(result);
        std::mem::forget(current);
    }

    #[kani::proof]
    #[kani::unwind(2)]
    fn decide__binds_account_scope_destination_inputs_and_secrets() {
        let changes = kani::any::<u8>() & 31;
        let current = bound_operation(changes, true, true);
        let grant = Grant {
            operation: bound_operation(0, true, true),
            lifetime: kani::any(),
        };
        let permission = kani::any();
        let result = super::decide(permission, Some(&grant), &current);
        if changes == 0 && permission == Permission::Ask {
            assert_eq!(result, Permission::Allow);
        } else {
            assert_eq!(result, permission);
        }
        kani::cover!(permission == Permission::Ask && result == Permission::Allow);
        kani::cover!(result == Permission::Ask);
        std::mem::forget(grant);
        std::mem::forget(current);
    }
}
