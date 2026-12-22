use orbist_fleet::{Durable, ReplicaError};
use serde::{Deserialize, Serialize};

use crate::journal;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoleBinding {
    pub driver: String,
    pub account: String,
    pub model: String,
}

pub fn bind_role(
    journal: &mut impl Durable,
    role: &str,
    binding: &RoleBinding,
) -> Result<(), ReplicaError> {
    journal.record(&[journal::put(format!("role/{role}"), binding)?])
}

pub fn role_binding(
    journal: &impl Durable,
    role: &str,
) -> Result<Option<RoleBinding>, ReplicaError> {
    journal::read(journal, &format!("role/{role}"))
}

pub fn set_use_on(
    journal: &mut impl Durable,
    account: &str,
    projects: &[&str],
) -> Result<(), ReplicaError> {
    journal.record(&[journal::put(format!("use-on/{account}"), &projects)?])
}

pub fn set_task_project(
    journal: &mut impl Durable,
    task: &str,
    project: &str,
) -> Result<(), ReplicaError> {
    journal.record(&[journal::put(format!("task-project/{task}"), &project)?])
}

pub fn in_scope(journal: &impl Durable, account: &str, task: &str) -> Result<bool, ReplicaError> {
    orbist_trace::skip!("Read only the project needed for restricted accounts");
    let allowed: Option<Vec<String>> = journal::read(journal, &format!("use-on/{account}"))?;
    let Some(allowed) = allowed else {
        return Ok(true);
    };
    let project: Option<String> = journal::read(journal, &format!("task-project/{task}"))?;
    Ok(allows_project(&allowed, project.as_ref()))
}

fn allows_project(allowed: &[String], project: Option<&String>) -> bool {
    orbist_trace::skip!("Check account scope without logging project names");
    project.is_some_and(|project| allowed.contains(project))
}

pub(crate) fn preview_project(
    journal: &impl Durable,
    account: &str,
    project: Option<&str>,
) -> Result<bool, ReplicaError> {
    orbist_trace::skip!("Read the same project restriction without creating a simulation task");
    let allowed: Option<Vec<String>> = journal::read(journal, &format!("use-on/{account}"))?;
    Ok(allowed.is_none_or(|list| project.is_some_and(|p| list.iter().any(|name| name == p))))
}

pub fn list_account_models(
    journal: &mut impl Durable,
    account: &str,
    models: &[&str],
) -> Result<(), ReplicaError> {
    journal.record(&[journal::put(format!("account-models/{account}"), &models)?])
}

pub fn account_models(
    journal: &impl Durable,
    account: &str,
) -> Result<Option<Vec<String>>, ReplicaError> {
    journal::read(journal, &format!("account-models/{account}"))
}

#[cfg(kani)]
mod proofs {
    #![allow(non_snake_case)]
    use super::*;

    #[kani::proof]
    #[kani::unwind(4)]
    fn allows_project__explicit_membership() {
        let first = kani::any();
        let second = kani::any();
        let known: bool = kani::any();
        let count = kani::any::<usize>();
        kani::assume(count <= 2);
        let projects = [
            String::from(if first { "a" } else { "b" }),
            String::from(if second { "a" } else { "c" }),
        ];
        let project = String::from("a");
        let allowed = allows_project(&projects[..count], known.then_some(&project));
        assert_eq!(
            allowed,
            known && ((count >= 1 && first) || (count == 2 && second))
        );
        kani::cover!(allowed && !first);
        kani::cover!(!allowed && known && count == 0);
    }
}
