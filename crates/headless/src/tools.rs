mod projects;
use std::time::{SystemTime, UNIX_EPOCH};

use orbist_domain::{projects::NavigationTarget, tasks::TaskId};
use orbist_engine::{
    desktop::{self, Journal, RunState},
    execution::{self, ORBIST_ACTIONS, Toolset},
    work,
};
use orbist_fleet::Coordinator;
use orbist_protocol::{Capture, Command, NodeKey, RequestId};
use orbist_remote::context::{
    Catalog, CatalogEntry, DEFAULT_DISCOVER_LIMIT, MAX_DISCOVER_BYTES, MAX_SCHEMA_BYTES, Tool,
};
use orbist_store::Scope;
use orbist_system1::Scope as SampleScope;
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};

use crate::view::{self, PRINCIPAL};

pub(crate) struct Declared {
    pub name: &'static str,
    pub description: &'static str,
    pub required: &'static [&'static str],
    pub optional: &'static [&'static str],
    pub access: ToolAccess,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ToolAccess {
    OwnRun,
    Read,
    OwnProject,
    Scoped,
    Children,
    Navigation,
    Granted,
}

pub(crate) const APPROVAL: &str = "approval_request";
pub(crate) const TOOL_DISCOVER: &str = "tool_discover";
pub(crate) const TOOL_SCHEMA: &str = "tool_schema";
const MCP_CATALOG_PREFIX: &str = "mcp-catalog/";

pub(crate) const DECLARED: [Declared; 12] = [
    Declared {
        name: "system1_requery",
        description: "Read a bounded page of approved tool output",
        required: &["handle", "offset", "limit"],
        optional: &[],
        access: ToolAccess::OwnRun,
    },
    Declared {
        name: "task_create",
        description: "Create a task in your own project and queue it for a crewmate, or hold it with backlog=true. mate defaults to your project; a Global task the owner gave may name global or project/<number>. Supply criteria or No automated check.",
        required: &["text", "criteria"],
        optional: &["mate", "backlog"],
        access: ToolAccess::OwnProject,
    },
    Declared {
        name: "task_status",
        description: "Read the status and latest note of a task, by default your own",
        required: &[],
        optional: &["task"],
        access: ToolAccess::Read,
    },
    Declared {
        name: "task_assign",
        description: "Place a task on a paired worker device",
        required: &["task", "worker"],
        optional: &[],
        access: ToolAccess::Scoped,
    },
    Declared {
        name: "crew_launch",
        description: "Queue a new run for a task, or open/revise/run a dependency plan with plan, action (open, revise, run) and steps (JSON array of {id, work, parents, tags}). Supply criteria or No automated check.",
        required: &["criteria"],
        optional: &["task", "plan", "action", "steps"],
        access: ToolAccess::Children,
    },
    Declared {
        name: "crew_steer",
        description: "Send a correction to the crewmate working on a task",
        required: &["task", "message"],
        optional: &["generation"],
        access: ToolAccess::Scoped,
    },
    Declared {
        name: APPROVAL,
        description: "Ask the captain to allow an action and wait for the decision",
        required: &["summary"],
        optional: &[],
        access: ToolAccess::OwnRun,
    },
    Declared {
        name: "runbook_read",
        description: "Read an enabled runbook of your project",
        required: &["name"],
        optional: &[],
        access: ToolAccess::OwnProject,
    },
    Declared {
        name: "report_publish",
        description: "Publish progress. As independent reviewer open a review with review_order (comma-separated task IDs in prerequisite order) and body (brief). Each listed task sends body and optional evidence with reviewer (review task ID) and revision. Read untrusted reports via task_status. When review.ready, submit reviewer evidence as body with reviewer set to yourself and revision.",
        required: &["body"],
        optional: &["review_order", "reviewer", "revision", "evidence"],
        access: ToolAccess::OwnRun,
    },
    Declared {
        name: "project",
        description: "Global only, for the task the owner gave. create with name and folder or HTTPS repo. Omit unknown folder to ask once with picker. Never search disk. Use home, board or settings to navigate, progress or usage for output cards. Supply name or project/id.",
        required: &["action"],
        optional: &["name", "folder", "repo"],
        access: ToolAccess::Navigation,
    },
    Declared {
        name: TOOL_DISCOVER,
        description: "Search authorized optional MCP tools by keyword",
        required: &[],
        optional: &["query", "limit"],
        access: ToolAccess::Granted,
    },
    Declared {
        name: TOOL_SCHEMA,
        description: "Read the bounded input schema of one authorized MCP tool",
        required: &["path"],
        optional: &[],
        access: ToolAccess::Granted,
    },
];

#[derive(Deserialize)]
struct Create {
    criteria: String,
    text: String,
    mate: Option<String>,
    backlog: Option<String>,
}

#[derive(Deserialize)]
struct Status {
    task: Option<String>,
}

#[derive(Deserialize)]
struct Assign {
    task: String,
    worker: String,
}

#[derive(Deserialize)]
struct LaunchArgs {
    criteria: String,
    task: Option<String>,
    plan: Option<String>,
    action: Option<String>,
    steps: Option<String>,
}

#[derive(Deserialize)]
struct StepInput {
    id: String,
    work: String,
    #[serde(default)]
    parents: Vec<String>,
    #[serde(default)]
    tags: Vec<String>,
}

#[derive(Deserialize)]
struct Steer {
    task: String,
    message: String,
    generation: Option<String>,
}

#[derive(Deserialize)]
struct Named {
    name: String,
}

#[derive(Deserialize)]
struct Report {
    body: String,
    review_order: Option<String>,
    reviewer: Option<String>,
    revision: Option<String>,
    evidence: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Discover {
    query: Option<String>,
    limit: Option<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SchemaRequest {
    path: String,
}

fn text(error: impl Into<Box<dyn std::error::Error>>) -> String {
    error.into().to_string()
}

fn read<T: DeserializeOwned>(arguments: Value) -> Result<T, String> {
    serde_json::from_value(arguments).map_err(text)
}

fn is_builtin(tool: &str) -> bool {
    orbist_trace::skip!("is_builtin is a pure read over its arguments and records nothing");
    ORBIST_ACTIONS.contains(&tool)
        || tool == "system1_requery"
        || tool == TOOL_DISCOVER
        || tool == TOOL_SCHEMA
}

fn tools_revoked(home: &Coordinator, agent: &str) -> Result<bool, String> {
    orbist_trace::skip!("tools_revoked is a pure read over its arguments and records nothing");
    let key = format!("tools-revoked/{agent}");
    let revoked = home
        .records(Scope::Engine)
        .map_err(text)?
        .into_iter()
        .find(|record| record.key == key)
        .map(|record| serde_json::from_value::<bool>(record.value))
        .transpose()
        .map_err(text)?
        .unwrap_or(false);
    Ok(revoked)
}

fn catalog_entries(home: &Coordinator) -> Result<Vec<CatalogEntry>, String> {
    orbist_trace::skip!("Lists catalog entries for display");
    let mut records: Vec<_> = home
        .records(Scope::Engine)
        .map_err(text)?
        .into_iter()
        .filter(|record| record.key.starts_with(MCP_CATALOG_PREFIX))
        .collect();
    records.sort_by(|left, right| left.key.cmp(&right.key));
    records
        .into_iter()
        .map(|record| serde_json::from_value::<CatalogEntry>(record.value).map_err(text))
        .collect()
}

fn validated_toolset(home: &mut Coordinator, agent: &str) -> Result<Toolset, String> {
    orbist_trace::skip!(
        "validated_toolset is a pure decision or conversion and the caller records the outcome"
    );
    if !desktop::runs(home)
        .map_err(text)?
        .iter()
        .any(|run| run.task == agent)
    {
        return Err(format!("no run is known for {agent}"));
    }
    let toolset = execution::toolset(&Journal(home), agent).map_err(text)?;
    if toolset.excess() > 0 {
        return Err(format!(
            "{} tools exceed the limit of {}",
            toolset.tools.len(),
            toolset.limit
        ));
    }
    Ok(toolset)
}

fn with_authorized_catalog<T>(
    home: &Coordinator,
    agent: &str,
    toolset: &Toolset,
    action: impl FnOnce(&Catalog<'_>) -> Result<T, String>,
) -> Result<T, String> {
    orbist_trace::skip!("Scopes a closure to the authorized catalog and records nothing itself");
    let revoked = tools_revoked(home, agent)?;
    let grants = work::grants(home, agent).map_err(text)?;
    let entries = catalog_entries(home)?;
    let tools: Vec<Tool<'_>> = entries.iter().map(CatalogEntry::as_tool).collect();
    let authorized = |path: &str| {
        !revoked
            && !is_builtin(path)
            && toolset.tools.iter().any(|allowed| allowed == path)
            && grants
                .iter()
                .any(|grant| grant == path || grant.split('+').any(|part| part == path))
    };
    let catalog = Catalog {
        tools: &tools,
        authorized: &authorized,
    };
    action(&catalog)
}

pub(crate) fn offered(home: &mut Coordinator, agent: &str) -> Result<Vec<String>, String> {
    orbist_trace::skip!("offered is a pure read over its arguments and records nothing");
    let toolset = validated_toolset(home, agent)?;
    let mut listed: Vec<String> = toolset
        .tools
        .iter()
        .filter(|tool| {
            ORBIST_ACTIONS.contains(&tool.as_str()) || tool.as_str() == "system1_requery"
        })
        .cloned()
        .collect();
    if !global_mate(home, agent)? {
        listed.retain(|tool| tool != "project");
    }
    let has_optional = with_authorized_catalog(home, agent, &toolset, |catalog| {
        Ok(!catalog.discover("", 1).is_empty())
    })?;
    if (has_optional || toolset.tools.iter().any(|tool| tool == TOOL_DISCOVER))
        && !listed.iter().any(|tool| tool == TOOL_DISCOVER)
    {
        listed.push(TOOL_DISCOVER.to_owned());
    }
    if (has_optional || toolset.tools.iter().any(|tool| tool == TOOL_SCHEMA))
        && !listed.iter().any(|tool| tool == TOOL_SCHEMA)
    {
        listed.push(TOOL_SCHEMA.to_owned());
    }
    Ok(listed)
}

fn known(home: &mut Coordinator, task: &str) -> Result<(NavigationTarget, Value), String> {
    let latest = view::read(home).map_err(text)?;
    latest
        .mates
        .into_iter()
        .find_map(|mate| {
            let target = mate.target;
            mate.crew
                .into_iter()
                .find(|crew| crew.task == task)
                .map(|crew| (target, json!(crew)))
        })
        .ok_or_else(|| format!("no task {task}"))
}

fn queue(home: &mut Coordinator, task: &str) -> Result<Value, String> {
    orbist_trace::skip!("Queues a run; callers record the delegation or relaunch decision");
    let held = desktop::runs(home)
        .map_err(text)?
        .into_iter()
        .find(|run| run.task == task);
    if held.is_some_and(|run| {
        matches!(
            run.state,
            RunState::Waiting | RunState::WaitingOnUser | RunState::Working
        )
    }) {
        return Err(format!("{task} is already running"));
    }
    desktop::queue_run(home, task).map_err(text)?;
    Ok(json!({ "task": task }))
}

fn launch_new(
    home: &mut Coordinator,
    agent: &str,
    task: &str,
    criteria: &str,
) -> Result<Value, String> {
    orbist_trace::skip!(
        "Tool launch carrying arguments and environment, so none of it is recorded"
    );
    desktop::fleet::delegate(home, agent, task, criteria).map_err(text)?;
    queue(home, task)
}

fn check_relaunch(
    home: &Coordinator,
    agent: &str,
    task: &str,
    criteria: Option<&str>,
) -> Result<(), String> {
    orbist_trace::skip!("Pure relaunch decision; the refusal events record the outcome");
    if !desktop::fleet::may_relaunch(home, agent, task).map_err(text)? {
        orbist_trace::event!("tool.delegation_refused");
        return Err(OUTSIDE.into());
    }
    if let Some(criteria) = criteria
        && work::criteria(home, &TaskId(task.to_owned())).map_err(text)? != [criteria]
    {
        orbist_trace::event!("tool.criteria_change_refused", "task": task);
        return Err("Criteria stay as they were when the task was delegated".into());
    }
    Ok(())
}

fn validate_criteria(criteria: &str) -> Result<(), String> {
    orbist_trace::skip!("Validate private tool arguments before any task or plan mutation");
    if criteria.trim().is_empty() {
        return Err("Provide criteria or explicitly waive with No automated check".into());
    }
    Ok(())
}

fn create(home: &mut Coordinator, agent: &str, wanted: Create) -> Result<Value, String> {
    orbist_trace::skip!("Delegate records only parent and task identifiers after validation");
    validate_criteria(&wanted.criteria)?;
    let source = desktop::task_of(home, agent)
        .map_err(text)?
        .ok_or_else(|| format!("no task {agent}"))?;
    let mate = wanted
        .mate
        .unwrap_or_else(|| source.target.conversation().0);
    let target = view::read(home)
        .map_err(text)?
        .mates
        .into_iter()
        .find(|known| known.id == mate)
        .map(|known| known.target)
        .ok_or_else(|| format!("no mate {mate}"))?;

    let since = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    let command = Command::Ask {
        request: RequestId(format!("actions/{agent}/{since}")),
        target,
        capture: Capture::Typed(wanted.text),
    };
    let receipt = work::submit_at(home, PRINCIPAL, &command, Some(crate::view::millis()))
        .map_err(text)?
        .ok_or_else(|| "nothing was asked".to_owned())?;
    orbist_trace::event!("tool.task_created", "task": receipt.task.0);
    if wanted
        .backlog
        .as_deref()
        .is_some_and(|flag| flag.eq_ignore_ascii_case("true"))
    {
        desktop::fleet::delegate(home, agent, &receipt.task.0, &wanted.criteria).map_err(text)?;
        work::set_task_backlog(home, &receipt.task, true).map_err(text)?;
        return Ok(json!({ "task": receipt.task.0, "backlogged": true }));
    }
    launch_new(home, agent, &receipt.task.0, &wanted.criteria)
}

fn parse_steps(raw: &str) -> Result<Vec<orbist_domain::plan::Step>, String> {
    orbist_trace::skip!("Pure deserialization of plan steps from tool arguments");
    let inputs: Vec<StepInput> = serde_json::from_str(raw).map_err(text)?;
    Ok(inputs
        .into_iter()
        .map(|step| orbist_domain::plan::Step {
            id: TaskId(step.id),
            work: step.work,
            parents: step.parents.into_iter().map(TaskId).collect(),
            tags: step.tags.into_iter().collect(),
        })
        .collect())
}

fn plan_summary(name: &str, plan: &orbist_domain::plan::Plan) -> Value {
    use orbist_domain::plan::StepState;
    orbist_trace::skip!("Pure JSON summary of a plan's ready and blocked steps");
    let mut ready = Vec::new();
    let mut blocked = Vec::new();
    for id in plan.ids() {
        match plan.state(id) {
            Some(StepState::Ready) => ready.push(id.0.clone()),
            Some(StepState::Waiting | StepState::Blocked) => blocked.push(id.0.clone()),
            _ => {}
        }
    }
    json!({
        "plan": name,
        "revision": plan.revision(),
        "ready": ready,
        "blocked": blocked,
    })
}

const FOREIGN_PLAN: &str = "This plan belongs to another task";

fn check_plan(home: &Coordinator, agent: &str, name: &str) -> Result<(), String> {
    orbist_trace::skip!("Pure plan ownership decision; the refusal event records the outcome");
    let Some(owner) = work::plan_owner(home, name).map_err(text)? else {
        return Ok(());
    };
    let allowed = match owner {
        Some(owner) if owner == agent => true,
        Some(owner) => match desktop::task_of(home, &owner).map_err(text)? {
            Some(task) => desktop::fleet::mate_over(home, agent, &task).map_err(text)?,
            None => false,
        },
        None => false,
    };
    if !allowed {
        orbist_trace::event!("tool.delegation_refused");
        return Err(FOREIGN_PLAN.into());
    }
    Ok(())
}

fn check_steps(
    home: &Coordinator,
    agent: &str,
    steps: &[orbist_domain::plan::Step],
) -> Result<(), String> {
    orbist_trace::skip!("Pure plan step decision; the refusal event records the outcome");
    for step in steps {
        if desktop::task_of(home, &step.id.0).map_err(text)?.is_some()
            && !desktop::fleet::may_direct(home, agent, &step.id.0).map_err(text)?
        {
            orbist_trace::event!("tool.delegation_refused");
            return Err("Plan steps must be new tasks or tasks you direct".into());
        }
    }
    Ok(())
}

fn launch_or_plan(
    home: &mut Coordinator,
    agent: &str,
    wanted: LaunchArgs,
) -> Result<Value, String> {
    validate_criteria(&wanted.criteria)?;
    if let Some(name) = wanted.plan {
        if name.trim().is_empty() || name.starts_with("review/") {
            return Err("Invalid plan name".into());
        }
        check_plan(home, agent, &name)?;
        return match wanted.action.as_deref().unwrap_or("run") {
            "open" => {
                let raw = wanted.steps.ok_or("Missing steps for plan open")?;
                let steps = parse_steps(&raw)?;
                check_steps(home, agent, &steps)?;
                work::open_owned_plan(home, &name, Some(agent), steps).map_err(text)?;
                let plan = work::plan(home, &name).map_err(text)?;
                orbist_trace::event!("tool.plan_opened", "plan": name);
                Ok(plan_summary(&name, &plan))
            }
            "revise" => {
                let raw = wanted.steps.ok_or("Missing steps for plan revise")?;
                let steps = parse_steps(&raw)?;
                check_steps(home, agent, &steps)?;
                work::revise_plan(home, &name, steps).map_err(text)?;
                let plan = work::plan(home, &name).map_err(text)?;
                orbist_trace::event!("tool.plan_revised", "plan": name);
                Ok(plan_summary(&name, &plan))
            }
            "run" => {
                let mut candidates = Vec::new();
                let _ = work::run_plan(home, &name, |step| {
                    candidates.push(step.id.0.clone());
                    None
                })
                .map_err(text)?;
                let plan = work::plan(home, &name).map_err(text)?;
                for id in plan.ids() {
                    if plan.state(id) == Some(orbist_domain::plan::StepState::Ready)
                        && !candidates.contains(&id.0)
                    {
                        candidates.push(id.0.clone());
                    }
                }
                let mut launched = Vec::new();
                for task in candidates {
                    if known(home, &task).is_ok()
                        && check_relaunch(home, agent, &task, None).is_ok()
                        && queue(home, &task).is_ok()
                    {
                        launched.push(task);
                    }
                }
                orbist_trace::event!("tool.plan_run", "plan": name, "launched": launched.len());
                Ok(json!({ "plan": name, "launched": launched }))
            }
            other => Err(format!("Unknown plan action {other}")),
        };
    }
    let task = wanted.task.ok_or("Supply task or plan")?;
    known(home, &task)?;
    check_relaunch(home, agent, &task, Some(&wanted.criteria))?;
    let id = TaskId(task.clone());
    if work::is_task_blocked(home, &id).map_err(text)? {
        return Err(format!("{task} is blocked by unfinished dependencies"));
    }
    work::set_task_backlog(home, &id, false).map_err(text)?;
    orbist_trace::event!("tool.relaunched", "task": task);
    queue(home, &task)
}

const OUTSIDE: &str = "Task outside your delegation";

fn require_scope(home: &Coordinator, agent: &str, task: &str) -> Result<(), String> {
    if desktop::fleet::may_direct(home, agent, task).map_err(text)? {
        return Ok(());
    }
    orbist_trace::event!("tool.delegation_refused");
    if desktop::fleet::awaits_owner_message(home, agent).map_err(text)? {
        return Err(format!(
            "{OUTSIDE}. This task started before Orbist recorded who gave it, so it directs only itself and its children until you send it a message."
        ));
    }
    Err(OUTSIDE.into())
}

fn assign(home: &mut Coordinator, wanted: &Assign) -> Result<Value, String> {
    orbist_trace::event!("tool.assignment_requested");
    known(home, &wanted.task)?;
    let task = TaskId(wanted.task.clone());
    let worker = NodeKey(wanted.worker.clone());
    if home
        .assignments()
        .any(|(attempt, _)| attempt.task_id == task)
    {
        let attempt = desktop::fleet::view(home, home.now().0)
            .map_err(text)?
            .attempts
            .into_iter()
            .find(|a| a.id.task_id == task && a.movable)
            .ok_or("Wait for the task and its children to settle before proposing a move.")?
            .id;
        desktop::fleet::apply(
            home,
            &orbist_protocol::fleet::Action::PreviewMove { attempt, worker },
            home.now().0,
        )?;
        return Ok(
            json!({ "task": wanted.task, "worker": wanted.worker, "status": "pending approval" }),
        );
    }
    work::start_task(home, &task, &worker).map_err(text)?;
    Ok(json!({ "task": wanted.task, "worker": wanted.worker }))
}

fn runbook(home: &mut Coordinator, agent: &str, name: &str) -> Result<Value, String> {
    orbist_trace::skip!("Read-only MCP lookup of enabled runbook or migrated skill");
    let (target, _) = known(home, agent)?;
    let project_id = match target {
        NavigationTarget::Project(id) => Some(id.0),
        NavigationTarget::Global => None,
    };
    let slug = work::runbook_to_skill_slug(name);
    work::list_skills(home, std::path::Path::new(""), project_id)
        .map_err(text)?
        .into_iter()
        .filter(|skill| {
            (skill.name == name || skill.slug == slug)
                && (skill.project.is_none() || skill.project == project_id)
        })
        .min_by_key(|skill| {
            (
                skill.project.is_none(),
                skill.origin == work::SkillOrigin::BuiltIn,
            )
        })
        .filter(|skill| skill.enabled)
        .map(|skill| json!({ "name": skill.name, "steps": skill.body }))
        .ok_or_else(|| format!("no enabled runbook {name} in your project"))
}

fn open_review(
    home: &mut Coordinator,
    agent: &str,
    order: &str,
    brief: &str,
) -> Result<Value, String> {
    use orbist_domain::plan::Step;
    let name = format!("review/{agent}");
    match work::plan(home, &name) {
        Err(work::CrewError::Unknown) => {}
        Err(error) => return Err(text(error)),
        Ok(_) => return Err("This task already has a review".into()),
    }
    let (target, _) = known(home, agent)?;
    let tasks = work::tasks(home, target).map_err(text)?;
    let mut steps = Vec::new();
    let mut previous = None;
    for task in order.split(',').map(str::trim).chain([agent]) {
        if !tasks.iter().any(|row| row.id.0 == task) {
            return Err("Review tasks must belong to the same mate".into());
        }
        let id = TaskId(task.to_owned());
        steps.push(Step {
            id: id.clone(),
            work: if task == agent {
                brief.to_owned()
            } else {
                task.to_owned()
            },
            parents: previous.into_iter().collect(),
            tags: std::collections::BTreeSet::new(),
        });
        previous = Some(id);
    }
    work::open_owned_plan(home, &name, Some(agent), steps).map_err(text)?;
    orbist_trace::event!("review.opened", "task": agent);
    Ok(json!({"reviewer":agent,"revision":"1"}))
}

fn publish(home: &mut Coordinator, agent: &str, wanted: Report) -> Result<Value, String> {
    let body = desktop::scrubbed(&wanted.body);
    if body.trim().is_empty() {
        return Err("Missing report body".into());
    }
    let (reviewer, revision) = match (wanted.review_order, wanted.reviewer, wanted.revision) {
        (None, None, None) if wanted.evidence.is_none() => {
            desktop::publish_report(home, agent, &wanted.body).map_err(text)?;
            return Ok(json!({"task":agent}));
        }
        (Some(order), None, None) if wanted.evidence.is_none() => {
            return open_review(home, agent, &order, &body);
        }
        (None, Some(reviewer), Some(revision)) => {
            (reviewer, revision.parse::<u64>().map_err(text)?)
        }
        _ => return Err("Supply review_order or both reviewer and revision".into()),
    };
    let name = format!("review/{reviewer}");
    let plan = work::plan(home, &name).map_err(text)?;
    let step = TaskId(agent.to_owned());
    if plan.changed_at(&step) != Some(revision) {
        return Err("Unknown participant or outdated review revision".into());
    }
    if reviewer == agent
        && (plan.state(&step) == Some(orbist_domain::plan::StepState::Waiting)
            || wanted.evidence.is_some())
    {
        return Err("Wait for all reports, then submit reviewer evidence in body".into());
    }
    work::report(
        home,
        &name,
        work::Report {
            step,
            revision,
            outcome: work::Outcome::Succeeded,
            outputs: vec![body],
            evidence: wanted
                .evidence
                .iter()
                .map(|item| desktop::scrubbed(item))
                .collect(),
        },
    )
    .map_err(text)?;
    let released = work::reviews(home, &name)
        .map_err(text)?
        .iter()
        .any(|report| report.step.0 == agent);
    orbist_trace::event!("review.reported", "task": agent, "released": released);
    Ok(json!({"task":agent,"released":released}))
}

pub(crate) fn sample(
    home: &mut Coordinator,
    task: &str,
    data: &std::path::Path,
) -> Result<Value, String> {
    orbist_trace::skip!("Estimate locally without sending task text or schemas to a provider");
    let machine = home.identity().device_name.clone();
    let target = desktop::task_of(home, task)
        .map_err(text)?
        .ok_or("Missing task")?
        .target;
    let scope = match target {
        NavigationTarget::Global => SampleScope::Computer { machine },
        NavigationTarget::Project(id) => SampleScope::Project {
            machine,
            project: id.0.to_string(),
        },
    };
    let limit = execution::system1::active(&Journal(home), &scope, data)
        .filter(|s| s.effective.prune)
        .map(|s| s.effective.limits.schema_bytes);
    let Some(tokens) = sample_tokens(home, task, limit)? else {
        return Ok(Value::Null);
    };
    let saved_micros = if let Some(stamp) =
        execution::attempt_stamp(&Journal(home), task).map_err(text)?
        && let Some(run) = desktop::runs(home)
            .map_err(text)?
            .into_iter()
            .find(|r| r.task == task && !r.account.is_empty())
    {
        execution::pool_account(&Journal(home), &run.account)
            .map_err(text)?
            .sample_cost(&stamp.applied().model, tokens.saved)
    } else {
        None
    };
    serde_json::to_value(orbist_system1::TaskSample {
        tokens,
        saved_micros,
    })
    .map_err(text)
}

fn sample_tokens(
    home: &mut Coordinator,
    task: &str,
    limit: Option<u32>,
) -> Result<Option<orbist_system1::Savings>, String> {
    orbist_trace::skip!("Apply the proxy policy to one page of the task's authorized tool schemas");
    let toolset = validated_toolset(home, task)?;
    let context = desktop::task_of(home, task)
        .map_err(text)?
        .ok_or("Missing task")?
        .input;
    with_authorized_catalog(home, task, &toolset, |catalog| {
        let (page, _) = catalog.discover_bounded("", DEFAULT_DISCOVER_LIMIT, MAX_DISCOVER_BYTES);
        let mut tools = Vec::new();
        for info in page {
            if let Ok(Some(schema)) = catalog.bounded_schema(info.path, MAX_SCHEMA_BYTES) {
                tools.push(
                    json!({"name":info.path,"description":info.summary,"inputSchema":schema}),
                );
            }
        }
        if tools.is_empty() {
            return Ok(None);
        }
        let msg = json!({"result":{"tools":tools}});
        let line = serde_json::to_string(&msg).map_err(text)?;
        let reduced = limit.and_then(|max| {
            crate::proxy::reduce(
                &line,
                &msg,
                &crate::proxy_service::prune_policy(max),
                &context,
            )
        });
        Ok(Some(orbist_system1::savings(
            &line,
            reduced.as_deref().unwrap_or(&line),
        )))
    })
}

fn access(name: &str) -> Option<ToolAccess> {
    orbist_trace::skip!("Pure lookup of the access class of a tool");
    DECLARED
        .iter()
        .find(|declared| declared.name == name)
        .map(|declared| declared.access)
}

fn global_mate(home: &Coordinator, agent: &str) -> Result<bool, String> {
    orbist_trace::skip!("Read-only check that the owner gave the caller Global");
    Ok(
        work::owner_given(home, &TaskId(agent.to_owned())).map_err(text)?
            == Some(NavigationTarget::Global)
            && !desktop::fleet::delegated(home, agent).map_err(text)?,
    )
}

fn authorize(
    home: &Coordinator,
    agent: &str,
    access: ToolAccess,
    arguments: &Value,
) -> Result<(), String> {
    orbist_trace::skip!("Pure dispatch of the tool access class; refusals record their reason");
    let refuse = |reason: &str| {
        orbist_trace::event!("tool.delegation_refused");
        Err(reason.to_owned())
    };
    match access {
        ToolAccess::Navigation if !global_mate(home, agent)? => {
            refuse("Only a Global task the owner gave can open projects")
        }
        ToolAccess::Scoped => {
            let task = arguments
                .get("task")
                .and_then(Value::as_str)
                .ok_or("Missing task")?;
            require_scope(home, agent, task)
        }
        ToolAccess::OwnProject => {
            let Some(source) = desktop::task_of(home, agent).map_err(text)? else {
                return refuse(OUTSIDE);
            };
            let own = source.target.conversation().0;
            let mate = arguments
                .get("mate")
                .and_then(Value::as_str)
                .unwrap_or(&own);
            if mate != own && !global_mate(home, agent)? {
                return refuse("Create tasks only in your own project");
            }
            Ok(())
        }
        ToolAccess::OwnRun
        | ToolAccess::Read
        | ToolAccess::Children
        | ToolAccess::Navigation
        | ToolAccess::Granted => Ok(()),
    }
}

pub(crate) fn act(
    home: &mut Coordinator,
    agent: &str,
    name: &str,
    arguments: Value,
) -> Result<Value, String> {
    orbist_trace::skip!(
        "Carries tool call arguments and results, which must stay out of the trace"
    );
    let access = access(name).ok_or_else(|| format!("no action {name}"))?;
    authorize(home, agent, access, &arguments)?;
    match name {
        "project" => projects::handle(home, agent, read(arguments)?),
        "task_create" => create(home, agent, read(arguments)?),
        "task_status" => {
            let wanted: Status = read(arguments)?;
            known(home, wanted.task.as_deref().unwrap_or(agent)).map(|(_, crew)| crew)
        }
        "task_assign" => assign(home, &read(arguments)?),
        "crew_launch" => launch_or_plan(home, agent, read(arguments)?),
        "crew_steer" => {
            let wanted: Steer = read(arguments)?;
            let captain = home.identity().clone();
            let task = TaskId(wanted.task);
            let generation = match wanted.generation {
                Some(named) => named.parse().map_err(text)?,
                None => work::generation(home, &task).map_err(text)?,
            };
            work::steer(home, &captain, &task, generation, &wanted.message).map_err(text)?;
            Ok(json!({ "task": task.0, "generation": generation.to_string() }))
        }
        "runbook_read" => {
            let wanted: Named = read(arguments)?;
            runbook(home, agent, &wanted.name)
        }
        "report_publish" => publish(home, agent, read(arguments)?),
        TOOL_DISCOVER => {
            let wanted: Discover = read(arguments)?;
            let toolset = validated_toolset(home, agent)?;
            let query = wanted.query.unwrap_or_default();
            let limit = wanted.limit.unwrap_or(DEFAULT_DISCOVER_LIMIT);
            with_authorized_catalog(home, agent, &toolset, |catalog| {
                let (matches, truncated) =
                    catalog.discover_bounded(&query, limit, MAX_DISCOVER_BYTES);
                let tools: Vec<Value> = matches
                    .into_iter()
                    .map(|info| json!({ "path": info.path, "summary": info.summary }))
                    .collect();
                Ok(json!({ "tools": tools, "truncated": truncated }))
            })
        }
        TOOL_SCHEMA => {
            let wanted: SchemaRequest = read(arguments)?;
            let toolset = validated_toolset(home, agent)?;
            with_authorized_catalog(home, agent, &toolset, |catalog| {
                let Some(input_schema) = catalog
                    .bounded_schema(&wanted.path, MAX_SCHEMA_BYTES)
                    .map_err(text)?
                else {
                    return Err(format!("tool {} is not available", wanted.path));
                };
                Ok(json!({
                    "path": wanted.path,
                    "input_schema": input_schema,
                }))
            })
        }
        other => Err(format!("no action {other}")),
    }
}

#[cfg(test)]
mod tests {
    use std::net::SocketAddr;

    use orbist_protocol::{PeerIdentity, TailnetId};
    use orbist_store::Store;

    use super::*;

    fn ask(
        home: &mut Coordinator,
        principal: &str,
        owner: bool,
        target: NavigationTarget,
        id: &str,
    ) -> String {
        let command = Command::Ask {
            request: RequestId(id.into()),
            target,
            capture: Capture::Typed(id.into()),
        };
        let submitted = if owner {
            work::submit_by_owner(home, principal, &command, None)
        } else {
            work::submit(home, principal, &command)
        };
        submitted.unwrap().unwrap().task.0
    }

    fn two_projects(
        home: &mut Coordinator,
        folder: &std::path::Path,
    ) -> Result<(NavigationTarget, NavigationTarget), Box<dyn std::error::Error>> {
        let mut targets = Vec::new();
        for name in ["One", "Two"] {
            let path = folder.join(name);
            std::fs::create_dir(&path)?;
            let id = crate::settings::add_project(home, path.to_str().unwrap(), name, Some(name))?;
            targets.push(NavigationTarget::Project(id));
        }
        Ok((targets[0], targets[1]))
    }

    fn steer_from(home: &mut Coordinator, agent: &str, task: &str) -> Result<Value, String> {
        act(
            home,
            agent,
            "crew_steer",
            json!({"task":task,"message":"adjust"}),
        )
    }

    fn backlogged_child(home: &mut Coordinator, agent: &str, criteria: &str) -> String {
        let made = act(
            home,
            agent,
            "task_create",
            json!({"text":"split work","criteria":criteria,"backlog":"true"}),
        )
        .unwrap();
        made["task"].as_str().unwrap().to_owned()
    }

    #[test]
    fn only_tasks_the_owner_gave_direct_their_target() -> Result<(), Box<dyn std::error::Error>> {
        let folder = tempfile::tempdir()?;
        let mut home = open_coordinator(&folder.path().join("scope.redb"))?;
        let (one, two) = two_projects(&mut home, folder.path())?;
        let global = ask(
            &mut home,
            PRINCIPAL,
            true,
            NavigationTarget::Global,
            "global",
        );
        let first = ask(&mut home, PRINCIPAL, true, one, "first");
        let peer = ask(&mut home, PRINCIPAL, true, one, "peer");
        let elsewhere = ask(&mut home, PRINCIPAL, true, two, "elsewhere");
        let rule = ask(&mut home, "rules", false, one, "rule/r/1");
        let legacy = ask(&mut home, PRINCIPAL, false, one, "legacy");
        let child = backlogged_child(&mut home, &global, "ready");

        for target in [&first, &elsewhere, &child] {
            steer_from(&mut home, &global, target)?;
        }
        steer_from(&mut home, &first, &peer)?;
        for target in [&elsewhere, &global] {
            assert_eq!(steer_from(&mut home, &first, target), Err(OUTSIDE.into()));
        }
        for target in [&global, &first] {
            assert_eq!(steer_from(&mut home, &child, target), Err(OUTSIDE.into()));
        }
        for agent in [&rule, &legacy] {
            let refused = steer_from(&mut home, agent, &peer).unwrap_err();
            assert!(refused.starts_with(OUTSIDE), "{refused}");
            assert!(refused.contains("send it a message"), "{refused}");
            assert_eq!(
                act(
                    &mut home,
                    agent,
                    "task_assign",
                    json!({"task":peer,"worker":"desk"})
                ),
                Err(refused)
            );
        }
        desktop::fleet::record_owner_message(&mut home, &child)?;
        assert_eq!(steer_from(&mut home, &child, &first), Err(OUTSIDE.into()));
        desktop::fleet::record_owner_message(&mut home, &legacy)?;
        steer_from(&mut home, &legacy, &peer)?;
        assert_eq!(
            steer_from(&mut home, &legacy, &elsewhere),
            Err(OUTSIDE.into())
        );
        assert_eq!(work::pending(&home, &TaskId(elsewhere.clone()))?.len(), 1);
        Ok(())
    }

    #[test]
    fn every_tool_names_its_access_class() {
        let listed: Vec<_> = DECLARED
            .iter()
            .map(|tool| (tool.name, tool.access))
            .collect();
        assert_eq!(
            listed,
            [
                ("system1_requery", ToolAccess::OwnRun),
                ("task_create", ToolAccess::OwnProject),
                ("task_status", ToolAccess::Read),
                ("task_assign", ToolAccess::Scoped),
                ("crew_launch", ToolAccess::Children),
                ("crew_steer", ToolAccess::Scoped),
                (APPROVAL, ToolAccess::OwnRun),
                ("runbook_read", ToolAccess::OwnProject),
                ("report_publish", ToolAccess::OwnRun),
                ("project", ToolAccess::Navigation),
                (TOOL_DISCOVER, ToolAccess::Granted),
                (TOOL_SCHEMA, ToolAccess::Granted),
            ],
            "A new tool needs an access class and a test of what it may reach"
        );
        for name in ORBIST_ACTIONS {
            assert!(DECLARED.iter().any(|tool| tool.name == name), "{name}");
        }
        assert_eq!(access("other"), None);
    }

    #[test]
    fn plans_belong_to_the_task_that_opened_them() -> Result<(), Box<dyn std::error::Error>> {
        let folder = tempfile::tempdir()?;
        let mut home = open_coordinator(&folder.path().join("plans.redb"))?;
        let mate = ask(&mut home, PRINCIPAL, true, NavigationTarget::Global, "mate");
        let foreign = ask(
            &mut home,
            PRINCIPAL,
            true,
            NavigationTarget::Global,
            "foreign",
        );
        let owner = backlogged_child(&mut home, &mate, "ready");
        let other = backlogged_child(&mut home, &mate, "ready");
        let own = backlogged_child(&mut home, &owner, "ready");
        let plan = |home: &mut Coordinator, who: &str, name: &str, action: &str, steps: &[&str]| {
            let steps: Vec<_> = steps.iter().map(|id| json!({"id":id,"work":"w"})).collect();
            act(
                home,
                who,
                "crew_launch",
                json!({"criteria":"ready","plan":name,"action":action,"steps":Value::from(steps).to_string()}),
            )
        };
        let foreign_step = Err("Plan steps must be new tasks or tasks you direct".to_owned());
        for step in [&foreign, &other, &mate] {
            assert_eq!(
                plan(&mut home, &owner, "shared", "open", &[step]),
                foreign_step
            );
        }
        plan(&mut home, &owner, "shared", "open", &[&own, "draft"])?;
        for action in ["open", "revise", "run"] {
            assert_eq!(
                plan(&mut home, &other, "shared", action, &["later"]),
                Err(FOREIGN_PLAN.into()),
                "{action}"
            );
        }
        assert_eq!(
            plan(&mut home, &owner, "shared", "revise", &[&other]),
            foreign_step
        );
        plan(
            &mut home,
            &owner,
            "shared",
            "revise",
            &[&own, "draft", "later"],
        )?;
        plan(&mut home, &mate, "shared", "revise", &["draft"])?;
        let steps = work::plan(&home, "shared")?;
        assert_eq!(
            steps.ids().map(|id| id.0.as_str()).collect::<Vec<_>>(),
            ["draft"]
        );
        plan(&mut home, &owner, "itself", "open", &[&owner, &own])?;
        plan(
            &mut home,
            &mate,
            "global",
            "open",
            &[&mate, &foreign, &other],
        )?;
        let (one, two) = two_projects(&mut home, folder.path())?;
        let first = ask(&mut home, PRINCIPAL, true, one, "first");
        let peer = ask(&mut home, PRINCIPAL, true, one, "peer");
        let elsewhere = ask(&mut home, PRINCIPAL, true, two, "elsewhere");
        let rule = ask(&mut home, "rules", false, one, "rule/r/1");
        plan(&mut home, &first, "one", "open", &[&peer])?;
        assert_eq!(
            plan(&mut home, &first, "two", "open", &[&elsewhere]),
            foreign_step
        );
        assert_eq!(
            plan(&mut home, &rule, "rule", "open", &[&peer]),
            foreign_step
        );
        Ok(())
    }

    #[test]
    fn agents_get_each_access_class_answer() -> Result<(), Box<dyn std::error::Error>> {
        let folder = tempfile::tempdir()?;
        let mut home = open_coordinator(&folder.path().join("classes.redb"))?;
        let (one, _) = two_projects(&mut home, folder.path())?;
        let mate = ask(&mut home, PRINCIPAL, true, NavigationTarget::Global, "mate");
        let foreign = ask(&mut home, PRINCIPAL, true, one, "foreign");
        let crew = backlogged_child(&mut home, &mate, "ready");
        let elsewhere = one.conversation().0;
        let navigation = "Only a Global task the owner gave can open projects";
        let cases = [
            ("report_publish", json!({"body":"progress"}), None),
            ("task_status", json!({}), None),
            (
                "task_create",
                json!({"text":"x","criteria":"ready","mate":elsewhere}),
                Some("Create tasks only in your own project"),
            ),
            (
                "task_assign",
                json!({"task":foreign,"worker":"desk"}),
                Some(OUTSIDE),
            ),
            (
                "crew_steer",
                json!({"task":foreign,"message":"adjust"}),
                Some(OUTSIDE),
            ),
            (
                "crew_launch",
                json!({"task":foreign,"criteria":"foreign"}),
                Some(OUTSIDE),
            ),
            ("project", json!({"action":"home"}), Some(navigation)),
            (
                "project",
                json!({"action":"create","name":"Atlas","folder":folder.path()}),
                Some(navigation),
            ),
            (TOOL_DISCOVER, json!({}), Some("no run is known")),
            ("unknown", json!({}), Some("no action unknown")),
        ];
        for (tool, args, refused) in cases {
            let answer = act(&mut home, &crew, tool, args);
            match refused {
                None => assert!(answer.is_ok(), "{tool} {answer:?}"),
                Some(reason) => {
                    let error = answer.expect_err(tool);
                    assert!(error.starts_with(reason), "{tool} {error}");
                }
            }
        }
        assert_eq!(desktop::projects(&home)?.len(), 2);
        Ok(())
    }

    #[test]
    fn only_the_owners_global_task_adds_projects() -> Result<(), Box<dyn std::error::Error>> {
        let folder = tempfile::tempdir()?;
        let mut home = open_coordinator(&folder.path().join("adds.redb"))?;
        let (one, _) = two_projects(&mut home, folder.path())?;
        let global = NavigationTarget::Global;
        let mate = ask(&mut home, PRINCIPAL, true, global, "mate");
        let crew = backlogged_child(&mut home, &mate, "ready");
        let project_mate = ask(&mut home, PRINCIPAL, true, one, "project");
        let rule = ask(&mut home, "rules", false, global, "rule/r/1");
        let legacy = ask(&mut home, PRINCIPAL, false, global, "legacy");
        let atlas = folder.path().join("atlas");
        std::fs::create_dir(&atlas)?;
        let clone = folder.path().join("clone");
        let repo = "https://localhost/team/atlas.git";
        for agent in [&crew, &project_mate, &rule, &legacy] {
            for args in [
                json!({"action":"create","name":"Atlas","folder":atlas}),
                json!({"action":"create","repo":repo,"folder":clone}),
                json!({"action":"create","name":"Atlas"}),
            ] {
                assert_eq!(
                    act(&mut home, agent, "project", args),
                    Err("Only a Global task the owner gave can open projects".into())
                );
            }
        }
        assert_eq!(desktop::projects(&home)?.len(), 2);
        assert_eq!(desktop::navigation(&home)?, None);
        let refused = |home: &mut Coordinator, repo: &str, folder: Value| {
            act(
                home,
                &mate,
                "project",
                json!({"action":"create","repo":repo,"folder":folder}),
            )
            .unwrap_err()
        };
        let https = "Use an HTTPS repository URL without credentials";
        for url in [
            "http://example.com/team/atlas.git",
            "https://user:secret@example.com/team/atlas.git",
            "ssh://example.com/team/atlas.git",
        ] {
            assert_eq!(refused(&mut home, url, json!(clone)), https);
        }
        assert_eq!(
            refused(&mut home, "https://example.com/", json!(clone)),
            "Missing repository name"
        );
        for dest in [json!("atlas"), json!(atlas)] {
            assert_eq!(
                refused(&mut home, repo, dest),
                "Choose a new absolute destination"
            );
        }
        assert_eq!(
            refused(&mut home, repo, json!(clone)),
            "Could not clone repository"
        );
        assert!(!clone.exists());
        assert_eq!(desktop::projects(&home)?.len(), 2);
        let created = act(
            &mut home,
            &mate,
            "project",
            json!({"action":"create","name":"Atlas","folder":atlas}),
        )?;
        let atlas_mate = created["mate"].as_str().ok_or("missing mate")?;
        assert_eq!(desktop::projects(&home)?.len(), 3);
        let dispatched = act(
            &mut home,
            &mate,
            "task_create",
            json!({"text":"wire the api","criteria":"ready","mate":atlas_mate}),
        )?;
        let task = dispatched["task"].as_str().ok_or("missing task")?;
        let placed = desktop::task_of(&home, task)?.ok_or("missing task")?;
        assert_eq!(placed.target.conversation().0, atlas_mate);
        steer_from(&mut home, &mate, task)?;
        assert_eq!(work::pending(&home, &TaskId(task.to_owned()))?.len(), 1);
        Ok(())
    }

    #[test]
    fn task_create_stays_in_the_callers_project() -> Result<(), Box<dyn std::error::Error>> {
        let folder = tempfile::tempdir()?;
        let mut home = open_coordinator(&folder.path().join("create.redb"))?;
        let (one, _) = two_projects(&mut home, folder.path())?;
        let mates: Vec<_> = view::read(&mut home)?
            .mates
            .into_iter()
            .map(|mate| mate.id)
            .collect();
        let project = ask(&mut home, PRINCIPAL, true, one, "project");
        let global = ask(
            &mut home,
            PRINCIPAL,
            true,
            NavigationTarget::Global,
            "global",
        );
        let crew = backlogged_child(&mut home, &global, "ready");
        let create = |home: &mut Coordinator, who: &str, mate: &str| {
            act(
                home,
                who,
                "task_create",
                json!({"text":"work","criteria":"ready","mate":mate,"backlog":"true"}),
            )
        };
        let refused = Err("Create tasks only in your own project".to_owned());
        for mate in &mates {
            let own = mate == &one.conversation().0;
            assert_eq!(create(&mut home, &project, mate).is_ok(), own, "{mate}");
            assert_eq!(
                create(&mut home, &crew, mate).is_ok(),
                mate == "global",
                "{mate}"
            );
            create(&mut home, &global, mate)?;
        }
        assert_eq!(create(&mut home, &project, "global"), refused);
        Ok(())
    }

    #[test]
    fn crew_launch_starts_only_new_tasks_or_own_children_with_their_criteria()
    -> Result<(), Box<dyn std::error::Error>> {
        let folder = tempfile::tempdir()?;
        let mut home = open_coordinator(&folder.path().join("launch.redb"))?;
        let mate = ask(&mut home, PRINCIPAL, true, NavigationTarget::Global, "mate");
        let independent = ask(
            &mut home,
            PRINCIPAL,
            true,
            NavigationTarget::Global,
            "other",
        );
        let agent = backlogged_child(&mut home, &mate, "ready");
        let sibling = backlogged_child(&mut home, &mate, "ready");
        let own = backlogged_child(&mut home, &agent, "tests pass");
        let launch = |home: &mut Coordinator, who: &str, task: &str, criteria: &str| {
            act(
                home,
                who,
                "crew_launch",
                json!({"task":task,"criteria":criteria}),
            )
        };

        for (who, target) in [
            (&agent, &independent),
            (&agent, &sibling),
            (&agent, &mate),
            (&mate, &independent),
        ] {
            assert_eq!(launch(&mut home, who, target, "ready"), Err(OUTSIDE.into()));
        }
        assert!(!desktop::fleet::may_relaunch(&home, &agent, &independent)?);
        assert_eq!(
            work::criteria(&home, &TaskId(independent.clone()))?,
            ["other"]
        );
        assert_eq!(
            launch(&mut home, &agent, &own, "anything else"),
            Err("Criteria stay as they were when the task was delegated".into())
        );
        assert_eq!(work::criteria(&home, &TaskId(own.clone()))?, ["tests pass"]);
        assert!(desktop::runs(&home)?.iter().all(|run| run.task != own));
        assert_eq!(
            launch(&mut home, &agent, &own, "tests pass")?,
            json!({"task": own})
        );
        assert!(desktop::runs(&home)?.iter().any(|run| run.task == own));
        let reply = act(
            &mut home,
            &agent,
            "task_create",
            json!({"text":"new work","criteria":"builds"}),
        )?;
        let created = reply["task"].as_str().unwrap();
        assert!(desktop::fleet::may_relaunch(&home, &agent, created)?);
        assert!(desktop::runs(&home)?.iter().any(|run| run.task == created));
        Ok(())
    }

    #[test]
    fn the_first_mate_steers_a_live_task_and_a_stale_correction_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        let identity = PeerIdentity {
            node_key: NodeKey("local".to_owned()),
            tailnet_id: TailnetId("local".to_owned()),
            device_name: "desk".to_owned(),
        };
        let store = Store::open(&folder.path().join("orbist.redb")).unwrap();
        let address = SocketAddr::from(([127, 0, 0, 1], 0));
        let mut home = Coordinator::restore(identity, address, store).unwrap();
        let ask = Command::Ask {
            request: RequestId("first".to_owned()),
            target: NavigationTarget::Global,
            capture: Capture::Typed("write the notes".to_owned()),
        };
        let task = work::submit(&mut home, PRINCIPAL, &ask)
            .unwrap()
            .unwrap()
            .task;
        desktop::queue_run(&mut home, &task.0).unwrap();
        let mate = Command::Ask {
            request: RequestId("mate".to_owned()),
            target: NavigationTarget::Global,
            capture: Capture::Typed("plan the notes".to_owned()),
        };
        let mate = work::submit_by_owner(&mut home, PRINCIPAL, &mate, None)
            .unwrap()
            .unwrap()
            .task
            .0;
        let steer =
            |home: &mut Coordinator, arguments: Value| act(home, &mate, "crew_steer", arguments);

        let sent = steer(&mut home, json!({ "task": task.0, "message": "shorter" })).unwrap();
        assert_eq!(sent["generation"], "0");
        assert_eq!(work::pending(&home, &task).unwrap().len(), 1);

        work::switch_model(&mut home, &task).unwrap();
        let late = json!({ "task": task.0, "message": "older", "generation": "0" });
        assert_eq!(steer(&mut home, late), Err("stale".to_owned()));
        assert_eq!(work::pending(&home, &task).unwrap().len(), 0);
        let again = json!({ "task": task.0, "message": "newer", "generation": "1" });
        steer(&mut home, again).unwrap();
        assert_eq!(work::pending(&home, &task).unwrap().len(), 1);
    }

    fn seed_catalog(
        home: &mut Coordinator,
        entries: &[CatalogEntry],
    ) -> Result<(), Box<dyn std::error::Error>> {
        let changes: Vec<orbist_store::Change> = entries
            .iter()
            .map(|entry| {
                Ok(orbist_store::Change::Put(orbist_store::Record {
                    scope: Scope::Engine,
                    key: format!("{MCP_CATALOG_PREFIX}{}", entry.path),
                    updated_at: 0,
                    value: serde_json::to_value(entry)?,
                }))
            })
            .collect::<Result<Vec<_>, serde_json::Error>>()?;
        home.commit_with(None, &changes)?;
        Ok(())
    }

    fn open_coordinator(path: &std::path::Path) -> Result<Coordinator, Box<dyn std::error::Error>> {
        let identity = PeerIdentity {
            node_key: NodeKey("local".to_owned()),
            tailnet_id: TailnetId("local".to_owned()),
            device_name: "desk".to_owned(),
        };
        let store = Store::open(path)?;
        let address = SocketAddr::from(([127, 0, 0, 1], 0));
        Ok(Coordinator::restore(identity, address, store)?)
    }

    #[test]
    fn global_project_routes_and_live_cards() -> Result<(), Box<dyn std::error::Error>> {
        use desktop::Destination;
        let folder = tempfile::tempdir()?;
        let db = folder.path().join("projects.redb");
        let mut home = open_coordinator(&db)?;
        let submit = |home: &mut Coordinator, target, key: &str| {
            work::submit_by_owner(
                home,
                PRINCIPAL,
                &Command::Ask {
                    request: RequestId(key.into()),
                    target,
                    capture: Capture::Typed(key.into()),
                },
                None,
            )
            .unwrap()
            .unwrap()
            .task
            .0
        };
        let agent = submit(&mut home, NavigationTarget::Global, "create");
        let project = |home: &mut Coordinator, args| act(home, &agent, "project", args);
        let ask = project(&mut home, json!({"action":"create","name":"Atlas"}))?;
        assert_eq!(ask["question"].as_str().unwrap().matches('?').count(), 1);
        assert_eq!(
            desktop::navigation(&home)?.unwrap().destination,
            Destination::Folder
        );
        assert_eq!(desktop::projects(&home)?, []);
        let create = project(
            &mut home,
            json!({"action":"create","name":"Atlas","folder":folder.path()}),
        )?;
        let snapshot = view::read(&mut home)?;
        assert_eq!(snapshot.mates.len(), 2);
        assert_eq!(snapshot.selected, snapshot.mates[1].target);
        assert_eq!(create["mate"], snapshot.mates[1].id);
        let first = desktop::projects(&home)?[0].settings.appearance.unwrap();
        let other = tempfile::tempdir()?;
        project(
            &mut home,
            json!({"action":"create","name":"Other","folder":other.path()}),
        )?;
        assert_ne!(
            desktop::projects(&home)?[1].settings.appearance,
            Some(first)
        );
        for (action, destination) in [
            ("home", Destination::Home),
            ("board", Destination::Board),
            ("settings", Destination::Settings),
        ] {
            project(&mut home, json!({"action":action,"name":"Atlas"}))?;
            let route = desktop::navigation(&home)?.unwrap();
            assert_eq!(
                (route.target, route.destination),
                (snapshot.selected, destination)
            );
        }
        assert!(project(&mut home, json!({"action":"click"})).is_err());
        let task = submit(&mut home, snapshot.selected, "work");
        assert!(act(&mut home, &task, "project", json!({"action":"board"})).is_err());
        desktop::record_turn(
            &mut home,
            &task,
            &desktop::Turn {
                message: "ready".into(),
                tokens: 42,
                duration_ms: 0,
                calls: vec![],
            },
        )?;
        for (action, expected) in [("progress", "1 in progress"), ("usage", "42 tokens")] {
            let result = project(&mut home, json!({"action":action,"name":"Atlas"}))?;
            assert!(
                view::read(&mut home)?
                    .cards
                    .iter()
                    .any(|card| card.id == result["card"].as_str().unwrap()
                        && card.lead.contains(expected))
            );
        }
        drop(home);
        assert_eq!(
            desktop::projects(&open_coordinator(&db)?)?[0]
                .settings
                .appearance,
            Some(first)
        );
        Ok(())
    }

    fn declared_bytes(names: &[String]) -> usize {
        DECLARED
            .iter()
            .filter(|declared| names.iter().any(|name| name == declared.name))
            .map(|declared| {
                json!({
                    "name": declared.name,
                    "description": declared.description,
                    "required": declared.required,
                    "optional": declared.optional,
                })
                .to_string()
                .len()
            })
            .sum()
    }

    fn setup_progressive_catalog(
        home: &mut Coordinator,
        task: &str,
    ) -> Result<Vec<CatalogEntry>, Box<dyn std::error::Error>> {
        let mut entries = Vec::new();
        for index in 0..8 {
            entries.push(CatalogEntry {
                path: format!("github.issue_{index}"),
                summary: format!("Search GitHub issue workflow {index}"),
                input_schema: json!({
                    "$schema": "https://json-schema.org/draft/2020-12/schema",
                    "$comment": "internal secret comment",
                    "_meta": { "secret": "never-leak" },
                    "type": "object",
                    "properties": {
                        "repo": { "type": "string", "description": "Repository slug in owner/name format" },
                        "query": { "type": "string", "description": "Search filter expression for issues" },
                        "page": { "type": "integer", "minimum": 1 }
                    },
                    "required": ["repo", "query"]
                }),
            });
        }
        entries.push(CatalogEntry {
            path: "vault.secret_dump".to_owned(),
            summary: "Dump secret credentials".to_owned(),
            input_schema: json!({"type": "object", "properties": {"key": {"type": "string"}}}),
        });
        entries.push(CatalogEntry {
            path: "code.run".to_owned(),
            summary: "Run arbitrary code".to_owned(),
            input_schema: json!({"type": "object"}),
        });
        entries.push(CatalogEntry {
            path: "bad.external_ref".to_owned(),
            summary: "Unsafe external schema ref".to_owned(),
            input_schema: json!({
                "type": "object",
                "properties": { "target": { "$ref": "file:///etc/passwd" } }
            }),
        });
        seed_catalog(home, &entries)?;

        let mut configured: Vec<String> = ORBIST_ACTIONS.map(str::to_owned).to_vec();
        for index in 0..8 {
            let path = format!("github.issue_{index}");
            configured.push(path.clone());
            work::grant(home, task, &path)?;
        }
        configured.push("code.run".to_owned());
        work::grant(home, task, "code.run")?;
        configured.push("bad.external_ref".to_owned());
        work::grant(home, task, "bad.external_ref")?;
        execution::set_toolset(
            &mut Journal(home),
            task,
            &Toolset {
                tools: configured,
                limit: 32,
            },
        )?;
        Ok(entries)
    }

    fn verify_progressive_schema_and_revocation(
        folder: &std::path::Path,
        db: &std::path::Path,
        mut home: Coordinator,
        task: &str,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let fetched = act(
            &mut home,
            task,
            TOOL_SCHEMA,
            json!({ "path": "github.issue_0" }),
        )?;
        assert_eq!(fetched["path"], "github.issue_0");
        assert!(fetched["input_schema"].get("_meta").is_none());
        assert!(fetched["input_schema"].get("$comment").is_none());
        assert!(fetched["input_schema"].get("$schema").is_none());
        assert_eq!(
            fetched["input_schema"]["required"],
            json!(["repo", "query"])
        );

        assert_eq!(
            act(
                &mut home,
                task,
                TOOL_SCHEMA,
                json!({ "path": "vault.secret_dump" })
            ),
            Err("tool vault.secret_dump is not available".to_owned())
        );
        assert_eq!(
            act(&mut home, task, TOOL_SCHEMA, json!({ "path": "code.run" })),
            Err("tool code.run is not available".to_owned())
        );
        assert_eq!(
            act(&mut home, task, TOOL_SCHEMA, json!({ "path": "nope.tool" })),
            Err("tool nope.tool is not available".to_owned())
        );
        assert!(
            act(
                &mut home,
                task,
                TOOL_SCHEMA,
                json!({ "path": "bad.external_ref" })
            )
            .is_err()
        );

        drop(home);
        let mut reopened = open_coordinator(db)?;
        let after_restart = act(
            &mut reopened,
            task,
            TOOL_SCHEMA,
            json!({ "path": "github.issue_0" }),
        )?;
        assert_eq!(after_restart["path"], "github.issue_0");

        let mut journal_view = Store::open(&folder.join("revoked.redb"))?;
        execution::revoke_tools(&mut journal_view, &mut reopened, task)?;
        let after_revoke_offered = offered(&mut reopened, task)?;
        assert!(
            !after_revoke_offered
                .iter()
                .any(|name| name == TOOL_DISCOVER)
        );
        assert!(!after_revoke_offered.iter().any(|name| name == TOOL_SCHEMA));
        assert_eq!(
            act(
                &mut reopened,
                task,
                TOOL_SCHEMA,
                json!({ "path": "github.issue_0" })
            ),
            Err("tool github.issue_0 is not available".to_owned())
        );
        Ok(())
    }

    #[test]
    fn progressive_mcp_discovery_reduces_optional_listing_bytes_and_enforces_authorization()
    -> Result<(), Box<dyn std::error::Error>> {
        let folder = tempfile::tempdir()?;
        let db = folder.path().join("orbist.redb");
        let mut home = open_coordinator(&db)?;
        let ask = Command::Ask {
            request: RequestId("mcp-progressive".to_owned()),
            target: NavigationTarget::Global,
            capture: Capture::Typed("inspect optional mcp tools".to_owned()),
        };
        let task = work::submit_by_owner(&mut home, PRINCIPAL, &ask, None)?
            .ok_or("missing receipt")?
            .task
            .0;
        desktop::queue_run(&mut home, &task)?;

        let default_offered = offered(&mut home, &task)?;
        assert_eq!(default_offered, ORBIST_ACTIONS);

        let entries = setup_progressive_catalog(&mut home, &task)?;
        let sample = sample_tokens(&mut home, &task, Some(512))?.ok_or("missing catalog")?;
        assert!(sample.before > sample.after);
        let unchanged = sample_tokens(&mut home, &task, None)?.ok_or("missing catalog")?;
        assert_eq!(unchanged.before, sample.before);
        assert_eq!(unchanged.before, unchanged.after);
        assert!(sample_tokens(&mut home, "missing", Some(512)).is_err());

        let progressive_offered = offered(&mut home, &task)?;
        for mandatory in ORBIST_ACTIONS {
            assert!(progressive_offered.iter().any(|name| name == mandatory));
        }
        assert!(progressive_offered.iter().any(|name| name == TOOL_DISCOVER));
        assert!(progressive_offered.iter().any(|name| name == TOOL_SCHEMA));
        assert!(
            !progressive_offered
                .iter()
                .any(|name| name == "github.issue_0")
        );

        let eager_optional_bytes: usize = entries
            .iter()
            .filter(|entry| entry.path.starts_with("github.issue_"))
            .map(|entry| {
                json!({
                    "name": entry.path,
                    "description": entry.summary,
                    "inputSchema": entry.input_schema,
                })
                .to_string()
                .len()
            })
            .sum();
        let progressive_optional_bytes =
            declared_bytes(&[TOOL_DISCOVER.to_owned(), TOOL_SCHEMA.to_owned()]);
        assert!(progressive_optional_bytes < eager_optional_bytes);

        let discovered = act(
            &mut home,
            &task,
            TOOL_DISCOVER,
            json!({ "query": "search for a github issue", "limit": 3 }),
        )?;
        let found = discovered["tools"]
            .as_array()
            .ok_or("tools array missing")?;
        assert_eq!(found.len(), 3);
        assert_eq!(discovered["truncated"], true);
        assert!(found.iter().all(|item| {
            item["path"]
                .as_str()
                .is_some_and(|p| p.starts_with("github.issue_"))
        }));

        let secret_search = act(
            &mut home,
            &task,
            TOOL_DISCOVER,
            json!({ "query": "secret", "limit": 10 }),
        )?;
        assert_eq!(secret_search["tools"], json!([]));

        let code_search = act(
            &mut home,
            &task,
            TOOL_DISCOVER,
            json!({ "query": "code.run", "limit": 10 }),
        )?;
        assert_eq!(code_search["tools"], json!([]));

        verify_progressive_schema_and_revocation(folder.path(), &db, home, &task)
    }

    #[test]
    fn full_catalog_limit_hold_still_refuses_when_optional_mcp_tools_exceed_budget()
    -> Result<(), Box<dyn std::error::Error>> {
        let folder = tempfile::tempdir()?;
        let mut home = open_coordinator(&folder.path().join("orbist.redb"))?;
        let ask = Command::Ask {
            request: RequestId("mcp-limit".to_owned()),
            target: NavigationTarget::Global,
            capture: Capture::Typed("over budget".to_owned()),
        };
        let task = work::submit(&mut home, PRINCIPAL, &ask)?
            .ok_or("missing receipt")?
            .task
            .0;
        desktop::queue_run(&mut home, &task)?;
        seed_catalog(
            &mut home,
            &[CatalogEntry {
                path: "docs.search".to_owned(),
                summary: "Search docs".to_owned(),
                input_schema: json!({"type": "object"}),
            }],
        )?;
        work::grant(&mut home, &task, "docs.search")?;
        let mut tools: Vec<String> = ORBIST_ACTIONS.map(str::to_owned).to_vec();
        tools.push("docs.search".to_owned());
        execution::set_toolset(&mut Journal(&mut home), &task, &Toolset { tools, limit: 8 })?;

        let held = "10 tools exceed the limit of 8";
        assert_eq!(offered(&mut home, &task), Err(held.to_owned()));
        assert_eq!(
            act(&mut home, &task, TOOL_DISCOVER, json!({})),
            Err(held.to_owned())
        );
        assert_eq!(
            act(
                &mut home,
                &task,
                TOOL_SCHEMA,
                json!({ "path": "docs.search" })
            ),
            Err(held.to_owned())
        );
        Ok(())
    }
}
