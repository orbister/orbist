use orbist_domain::{projects::ProjectId, tasks::TaskId};
use orbist_fleet::{Coordinator, ReplicaError};
use orbist_protocol::{CardKind, CardView, PinnedNoteView};

use super::{Journal, Run, RunState};
use crate::{
    execution::{self, AgentError, Consent, Upgrade},
    journal, work,
};

fn recovery_cards(
    home: &mut Coordinator,
    task: &TaskId,
    run: Option<&Run>,
    add: &mut impl FnMut(CardKind, &str, String),
) -> Result<(), ReplicaError> {
    orbist_trace::skip!("Read-only projection of held operations and restore results");
    if let Some(reason) = run
        .filter(|r| r.state == RunState::Working && r.detail.starts_with("Approaching run limit"))
        .map(|r| r.detail.clone())
        .or(crate::journal::get(
            home,
            &format!("limit-notice/{}", task.0),
        )?)
    {
        add(CardKind::Attention, "run-limit", reason);
    }
    if let Some(result) = super::restore::notice(home, &task.0)? {
        match result {
            super::restore::Restore::CheckoutBusy { at, runs } => add(
                CardKind::Attention,
                &format!("rewind/{at}"),
                format!(
                    "Checkout busy. In use by {}. Rewind the conversation only? Files will stay unchanged.",
                    runs.join(", ")
                ),
            ),
            super::restore::Restore::Copy(path) => add(
                CardKind::Evidence,
                "recovered",
                format!("Checkpoint restored separately to {path}"),
            ),
        }
    }
    let journal = Journal(home);
    for (id, action) in execution::pending_effects(&journal, &task.0)? {
        add(
            CardKind::Attention,
            &format!("effect/{id}"),
            format!(
                "Uncertain outcome for {}. Work is held. Reconcile to check the result without repeating the action.",
                super::scrubbed(&action)
            ),
        );
    }
    Ok(())
}

const PINNED_NOTES: &str = "desktop/pinned_note/";

pub fn pinned_notes(home: &Coordinator) -> Result<Vec<PinnedNoteView>, ReplicaError> {
    orbist_trace::skip!("Read-only listing of pinned output notes on refresh");
    journal::list(home, PINNED_NOTES)
}

pub fn pin_note(home: &mut Coordinator, note: &PinnedNoteView) -> Result<(), ReplicaError> {
    orbist_trace::event!("note.pinned", "id": note.id, "task": note.task);
    let mut note = note.clone();
    if note.pr.is_none() {
        note.pr = execution::forge::live::release(home, &TaskId(note.task.clone()))?
            .map(|release| release.pr)
            .filter(|pr| !pr.is_empty());
    }
    if note.files.is_empty()
        && let Some(run) = super::host::run_of(home, &note.task)?
        && let Some(checkpoint) = super::checkpoints::latest(home, &run)?
        && checkpoint.base.is_some()
    {
        note.files.extend(checkpoint.files.into_keys());
        note.files.extend(checkpoint.deleted);
    }
    let change = journal::put(format!("{PINNED_NOTES}{}", note.id), &note)?;
    super::records::commit(home, &[change])
}

pub fn unpin_note(home: &mut Coordinator, id: &str) -> Result<(), ReplicaError> {
    orbist_trace::event!("note.unpinned", "id": id);
    let change = journal::delete(format!("{PINNED_NOTES}{id}"));
    super::records::commit(home, &[change])
}

fn hold_cards(
    journal: &Journal<'_>,
    task: &TaskId,
    run: Option<&Run>,
    add: &mut impl FnMut(CardKind, &str, String),
) -> Result<(), ReplicaError> {
    orbist_trace::skip!("Project current consent, quota and delegation holds on refresh");
    let reason = execution::held_reason(journal, &task.0)?;
    if reason.as_deref() == Some("spent") {
        add(
            CardKind::Attention,
            "allowance",
            "Allowance spent. Review account usage.".into(),
        );
    } else if let Some(reason) = reason
        && [
            Consent::Withheld,
            Consent::Denied,
            Consent::Timeout,
            Consent::Unavailable,
        ]
        .iter()
        .any(|c| c.to_string() == reason)
    {
        add(
            CardKind::Consent,
            "consent",
            format!("Operation held. Consent {reason}."),
        );
    }
    let review = execution::forge::live::release(journal.0, task)?;
    let review_hold = review
        .as_ref()
        .filter(|release| !release.pending && super::host::budget_detail(&release.hold));
    if let Some(detail) = review_hold.map(|release| &release.hold).or_else(|| {
        run.filter(|r| {
            r.detail.starts_with("Parent unavailable")
                || r.detail.starts_with("Allowance ")
                || (r.state == RunState::Waiting && super::host::budget_detail(&r.detail))
        })
        .map(|r| &r.detail)
    }) {
        if detail.starts_with("Budget ")
            && let Some(budget) = execution::limits::budget(journal, &task.0)?
            && budget.remaining() == 0
        {
            let spent = if let Some(receipt) = budget.receipt {
                format!("unknown-{}-{receipt}", budget.unknown)
            } else {
                budget.spent.ok_or(ReplicaError::Contested)?.to_string()
            };
            let key = format!("budget/{}/{spent}/{}", budget.limit, budget.task);
            add(
                CardKind::Attention,
                &key,
                if budget.unknown > 0 {
                    format!(
                        "{} · Budget usage unknown. The cost of {} turns is unknown. Raising the limit alone does not accept them.",
                        budget.task, budget.unknown
                    )
                } else {
                    format!("{} · {detail}", budget.task)
                },
            );
        } else {
            add(CardKind::Attention, "held", detail.clone());
        }
    }
    Ok(())
}

fn pool_card(journal: &Journal<'_>, task: &TaskId) -> Result<Option<CardView>, ReplicaError> {
    orbist_trace::skip!("Read the offered account ID separately from its editable label");
    let Some(held) = execution::assignment(journal, &task.0)?.filter(|a| a.held) else {
        return Ok(None);
    };
    let offered = execution::switch_offer(&held);
    let mut reason = "pool_hold";
    let pool_switch = if let Some(id) = offered
        && !execution::in_scope(journal, id, &task.0)?
    {
        reason = "project_scope";
        None
    } else if let Some(id) = offered
        && execution::available(journal, id, &held.pool, super::host::now())?
    {
        let label = execution::pool_account(journal, id)?
            .metrics
            .remove("label")
            .unwrap_or_else(|| id.to_owned());
        Some(orbist_protocol::local::PoolSwitch {
            account: id.to_owned(),
            label,
        })
    } else {
        None
    };
    let lead = "Account pool on hold.".to_owned();
    Ok(Some(CardView {
        id: format!("pool/{}", task.0),
        task: task.0.clone(),
        kind: CardKind::Attention,
        update: lead.clone(),
        lead,
        reason_code: Some(reason.into()),
        pool_switch,
        risk: None,
        command: None,
    }))
}

pub fn task_cards(
    home: &mut Coordinator,
    task: &TaskId,
    run: Option<&Run>,
) -> Result<Vec<CardView>, ReplicaError> {
    orbist_trace::skip!(
        "Read-only projection of existing holds and delivery records on every refresh"
    );
    let mut cards = Vec::new();
    let mut add = |kind, key: &str, lead: String| {
        cards.push(CardView {
            reason_code: match lead.as_str() {
                super::host::ACCOUNT_HOLD => Some("account_limit".into()),
                super::host::PROJECT_HOLD => Some("project_limit".into()),
                reason if reason.starts_with("Budget reserved") => Some("reserved".into()),
                _ => None,
            },
            pool_switch: None,
            id: format!("{key}/{}", task.0),
            task: task.0.clone(),
            kind,
            update: lead.clone(),
            lead,
            risk: None,
            command: None,
        });
    };

    recovery_cards(home, task, run, &mut add)?;
    let journal = Journal(home);
    hold_cards(&journal, task, run, &mut add)?;
    if let Some(run) = run.filter(|run| run.state == RunState::Failed) {
        if let Some(attempt) = execution::tracked_attempt(&journal, &task.0)?
            && !attempt.finished
            && attempt.recovery_state == orbist_domain::recovery::RecoveryState::Interrupted
            && attempt.consecutive_recoveries >= orbist_domain::recovery::MAX_AUTO_RECOVERIES
        {
            let point = super::checkpoints::latest(home, run)?
                .and_then(|last| i64::try_from(last.captured_at).ok())
                .and_then(|ms| jiff::Timestamp::from_millisecond(ms).ok())
                .map_or_else(
                    || "No confirmed checkpoint.".into(),
                    |at| format!("Review checkpoint {at}."),
                );
            add(
                CardKind::Attention,
                "checkpoint",
                format!(
                    "Interrupted after {} automatic recoveries. {point} Retry to continue.",
                    attempt.consecutive_recoveries
                ),
            );
        } else if run.detail == AgentError::NoLogin.to_string() {
            add(
                CardKind::Attention,
                "login",
                "Sign in to an available account.".into(),
            );
        } else if run.detail == "Account exhausted. No eligible sibling." {
            add(CardKind::Attention, "exhausted", run.detail.clone());
        }
    }
    if let Some(reason) = work::command_record(home, task)?.notice {
        add(CardKind::Attention, "command-limit", reason);
    }
    if let Ok(head) = work::mergeable(home, task) {
        add(CardKind::Merge, "merge", format!("Ready to merge {head}"));
    }
    if let Some(review) = work::review_view(home, task)?
        && let Some(evidence) = review.evidence
    {
        add(
            CardKind::Merge,
            "review",
            format!(
                "Independent review · {} · revision {}\n{}\n{}",
                task.0, review.revision, review.brief, evidence
            ),
        );
    }
    let checks = work::evidence(home, task)?;
    if checks.len() > work::criteria(home, task)?.len() {
        add(CardKind::Evidence, "evidence", checks.join("\n"));
    }
    cards.extend(pool_card(&Journal(home), task)?);
    if let Some(delivery) = execution::forge::live::release(home, task)? {
        cards.push(delivery.card());
    }
    Ok(cards)
}

pub fn project_cards(
    home: &Coordinator,
    project: ProjectId,
) -> Result<Vec<CardView>, ReplicaError> {
    orbist_trace::skip!("Read-only projection of stored project drift cards");
    let mut cards = Vec::new();
    for drift in work::drifts(home, project)? {
        let cited = drift
            .readings
            .iter()
            .map(|reading| format!("{}={}", reading.location, reading.value))
            .collect::<Vec<_>>()
            .join(" ");
        cards.push(CardView {
            reason_code: None,
            pool_switch: None,
            id: format!("drift/{}/{}", project.0, drift.setting),
            task: format!("project/{}", project.0),
            kind: CardKind::Drift,
            lead: format!("Spec drift in {}: {}", drift.setting, cited),
            update: cited,
            risk: None,
            command: None,
        });
    }
    Ok(cards)
}

#[must_use]
pub fn upgrade_card(upgrade: &Upgrade) -> CardView {
    orbist_trace::skip!("Pure projection of the installed release notice");
    CardView {
        reason_code: None,
        pool_switch: None,
        id: format!("upgrade/{}", upgrade.version),
        task: "global".into(),
        kind: CardKind::WhatsNew,
        update: upgrade.version.clone(),
        lead: std::iter::once(format!("What’s New in {}", upgrade.version))
            .chain(upgrade.highlights.iter().map(|change| change.title.clone()))
            .chain(std::iter::once(upgrade.notes_url.clone()))
            .collect::<Vec<_>>()
            .join("\n"),
        risk: None,
        command: None,
    }
}
