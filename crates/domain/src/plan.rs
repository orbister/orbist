use std::collections::{BTreeMap, BTreeSet};

use petgraph::{algo::is_cyclic_directed, graphmap::DiGraphMap};
use serde::{Deserialize, Serialize};

use crate::tasks::TaskId;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    pub id: TaskId,
    pub work: String,
    pub parents: BTreeSet<TaskId>,
    pub tags: BTreeSet<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepState {
    Waiting,
    Ready,
    Succeeded,
    Failed,
    Blocked,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlanError {
    Cycle,
    MissingParent(TaskId),
    Duplicate(TaskId),
    NotReady(TaskId),
    RevisionExhausted,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Node {
    step: Step,
    state: StepState,
    changed_at: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    revision: u64,
    nodes: BTreeMap<TaskId, Node>,
}

fn can_release(state: StepState, mut parents: impl Iterator<Item = Option<StepState>>) -> bool {
    orbist_trace::skip!("Readiness is evaluated for each waiting step before dispatch");
    state == StepState::Waiting && parents.all(|s| s == Some(StepState::Succeeded))
}

fn should_block(state: StepState, mut parents: impl Iterator<Item = Option<StepState>>) -> bool {
    orbist_trace::skip!("Dependency check during propagation of a failed step");
    state != StepState::Blocked
        && parents.any(|s| matches!(s, Some(StepState::Failed | StepState::Blocked)))
}

impl Node {
    fn same_inputs(&self, other: &Self) -> bool {
        orbist_trace::skip!("Comparison of private step text and parent identifiers");
        self.step.work == other.step.work && self.step.parents == other.step.parents
    }

    fn invalidate(&mut self, revision: u64) {
        orbist_trace::skip!("Intermediate state before the engine commits the revised plan");
        self.state = StepState::Waiting;
        self.changed_at = revision;
    }
}

impl Plan {
    pub fn new(steps: impl IntoIterator<Item = Step>) -> Result<Self, PlanError> {
        Ok(Self {
            revision: 1,
            nodes: checked(steps)?,
        })
    }

    #[must_use]
    pub fn revision(&self) -> u64 {
        self.revision
    }

    #[must_use]
    pub fn state(&self, id: &TaskId) -> Option<StepState> {
        self.nodes.get(id).map(|node| node.state)
    }

    #[must_use]
    pub fn tags(&self, id: &TaskId) -> Option<&BTreeSet<String>> {
        self.nodes.get(id).map(|node| &node.step.tags)
    }

    #[must_use]
    pub fn changed_at(&self, id: &TaskId) -> Option<u64> {
        self.nodes.get(id).map(|node| node.changed_at)
    }

    #[must_use]
    pub fn step(&self, id: &TaskId) -> Option<&Step> {
        self.nodes.get(id).map(|node| &node.step)
    }

    pub fn ids(&self) -> impl Iterator<Item = &TaskId> {
        self.nodes.keys()
    }

    pub fn release(&mut self) -> Vec<TaskId> {
        orbist_trace::skip!("Only the caller can commit readiness and dispatch work");
        let ready: Vec<TaskId> = self
            .nodes
            .iter()
            .filter(|(_, node)| {
                can_release(
                    node.state,
                    node.step.parents.iter().map(|parent| self.state(parent)),
                )
            })
            .map(|(id, _)| id.clone())
            .collect();
        for id in &ready {
            self.set(id, StepState::Ready);
        }
        ready
    }

    pub fn succeed(&mut self, id: &TaskId) -> Result<Vec<TaskId>, PlanError> {
        self.settle(id, StepState::Succeeded)?;
        Ok(self.release())
    }

    pub fn fail(&mut self, id: &TaskId) -> Result<(), PlanError> {
        self.settle(id, StepState::Failed)?;
        self.block_descendants();
        Ok(())
    }

    pub fn revise(
        &mut self,
        steps: impl IntoIterator<Item = Step>,
    ) -> Result<Vec<TaskId>, PlanError> {
        orbist_trace::skip!("The engine records plan.revised after saving the crew");
        let mut nodes = checked(steps)?;
        for (id, node) in &mut nodes {
            if let Some(old) = self.nodes.get(id) {
                node.step.tags.extend(old.step.tags.iter().cloned());
                if old.same_inputs(node) && old.state != StepState::Blocked {
                    node.state = old.state;
                    node.changed_at = old.changed_at;
                }
            }
        }
        self.revision = self
            .revision
            .checked_add(1)
            .ok_or(PlanError::RevisionExhausted)?;
        invalidate_descendants(&self.nodes, &mut nodes, self.revision);
        self.nodes = nodes;
        self.block_descendants();
        Ok(self.release())
    }

    fn settle(&mut self, id: &TaskId, outcome: StepState) -> Result<(), PlanError> {
        if self.state(id) != Some(StepState::Ready) {
            return Err(PlanError::NotReady(id.clone()));
        }
        self.set(id, outcome);
        Ok(())
    }

    fn set(&mut self, id: &TaskId, state: StepState) {
        if let Some(node) = self.nodes.get_mut(id) {
            node.state = state;
        }
    }

    fn block_descendants(&mut self) {
        orbist_trace::skip!("Propagates one failure before the crew state is saved");
        loop {
            let blocked: Vec<TaskId> = self
                .nodes
                .iter()
                .filter(|(_, node)| {
                    should_block(
                        node.state,
                        node.step.parents.iter().map(|parent| self.state(parent)),
                    )
                })
                .map(|(id, _)| id.clone())
                .collect();
            if blocked.is_empty() {
                return;
            }
            for id in &blocked {
                self.set(id, StepState::Blocked);
            }
        }
    }
}

fn invalidate_descendants(
    old: &BTreeMap<TaskId, Node>,
    new: &mut BTreeMap<TaskId, Node>,
    revision: u64,
) {
    orbist_trace::skip!("Recomputes dependent step revisions before plan.revised");
    let mut stale: BTreeSet<TaskId> = new
        .iter()
        .filter(|(id, node)| old.get(*id).is_none_or(|before| !before.same_inputs(node)))
        .map(|(id, _)| id.clone())
        .collect();
    loop {
        let children: Vec<TaskId> = new
            .iter()
            .filter(|(id, node)| {
                !stale.contains(*id)
                    && node
                        .step
                        .parents
                        .iter()
                        .any(|parent| stale.contains(parent))
            })
            .map(|(id, _)| id.clone())
            .collect();
        if children.is_empty() {
            break;
        }
        stale.extend(children);
    }
    for (id, node) in new {
        if stale.contains(id) {
            node.invalidate(revision);
        } else if let Some(before) = old.get(id) {
            node.changed_at = before.changed_at;
        }
    }
}

fn checked(steps: impl IntoIterator<Item = Step>) -> Result<BTreeMap<TaskId, Node>, PlanError> {
    orbist_trace::skip!("Dependency validation precedes the engine's plan commit");
    let mut nodes = BTreeMap::new();
    let mut has_edges = false;
    for step in steps {
        has_edges |= !step.parents.is_empty();
        let id = step.id.clone();
        let node = Node {
            step,
            state: StepState::Waiting,
            changed_at: 1,
        };
        if nodes.insert(id.clone(), node).is_some() {
            return Err(PlanError::Duplicate(id));
        }
    }
    if !has_edges {
        return Ok(nodes);
    }
    let mut graph = DiGraphMap::<&str, ()>::new();
    for (id, node) in &nodes {
        graph.add_node(id.0.as_str());
        for parent in &node.step.parents {
            if !nodes.contains_key(parent) {
                return Err(PlanError::MissingParent(parent.clone()));
            }
            graph.add_edge(parent.0.as_str(), id.0.as_str(), ());
        }
    }
    if is_cyclic_directed(&graph) {
        return Err(PlanError::Cycle);
    }
    Ok(nodes)
}

#[cfg(kani)]
mod proofs {
    #![allow(non_snake_case)]

    use super::*;
    use StepState::*;

    fn id(s: &str) -> TaskId {
        TaskId(s.into())
    }

    fn step(s: &str) -> Step {
        Step {
            id: id(s),
            work: String::new(),
            parents: BTreeSet::new(),
            tags: BTreeSet::new(),
        }
    }

    fn node(step: Step, state: StepState) -> Node {
        Node {
            step,
            state,
            changed_at: 1,
        }
    }

    fn single(state: StepState) -> Plan {
        let a = step("a");
        let mut nodes = BTreeMap::new();
        nodes.insert(id("a"), node(a, state));
        Plan {
            revision: kani::any(),
            nodes,
        }
    }

    fn state() -> StepState {
        match kani::any::<u8>() {
            0 => Waiting,
            1 => Ready,
            2 => Succeeded,
            3 => Failed,
            _ => Blocked,
        }
    }

    #[kani::proof]
    #[kani::unwind(2)]
    fn plan_revision() {
        let p = single(Waiting);
        assert_eq!(p.revision(), p.revision);
        std::mem::forget(p);
    }

    #[kani::proof]
    #[kani::unwind(2)]
    fn plan_state() {
        let s = state();
        let p = single(s);
        assert_eq!(p.state(&id("a")), Some(s));
        assert_eq!(p.state(&id("b")), None);
        std::mem::forget(p);
    }

    #[kani::proof]
    #[kani::unwind(2)]
    fn plan_changed_at() {
        let p = single(Ready);
        assert_eq!(p.changed_at(&id("a")), Some(1));
        assert_eq!(p.changed_at(&id("b")), None);
        std::mem::forget(p);
    }

    #[kani::proof]
    #[kani::unwind(2)]
    fn plan_step() {
        let p = single(Waiting);
        assert_eq!(p.step(&id("a")).unwrap().id, id("a"));
        assert!(p.step(&id("b")).is_none());
        std::mem::forget(p);
    }

    #[kani::proof]
    #[kani::unwind(2)]
    fn plan_tags() {
        let mut a = step("a");
        a.tags.insert("t".into());
        let mut nodes = BTreeMap::new();
        nodes.insert(id("a"), node(a, Waiting));
        let p = Plan { revision: 1, nodes };
        assert!(p.tags(&id("a")).unwrap().contains("t"));
        assert!(p.tags(&id("b")).is_none());
        std::mem::forget(p);
    }

    #[kani::proof]
    #[kani::unwind(2)]
    fn plan_ids() {
        let p = single(Ready);
        {
            let mut ids = p.ids();
            assert_eq!(ids.next(), Some(&id("a")));
            assert!(ids.next().is_none());
        }
        std::mem::forget(p);
    }

    #[kani::proof]
    #[kani::unwind(2)]
    fn plan_set() {
        let mut p = single(Waiting);
        let s = state();
        p.set(&id("b"), s);
        assert_eq!(p.state(&id("b")), None);
        assert_eq!(p.state(&id("a")), Some(Waiting));
        p.set(&id("a"), s);
        assert_eq!(p.state(&id("a")), Some(s));
        std::mem::forget(p);
    }

    #[kani::proof]
    #[kani::unwind(2)]
    fn plan_settle() {
        let before = state();
        let mut p = single(before);
        let outcome = if kani::any() { Succeeded } else { Failed };
        let result = p.settle(&id("a"), outcome);
        if before == Ready {
            assert!(result.is_ok());
            assert_eq!(p.state(&id("a")), Some(outcome));
        } else {
            assert_eq!(result, Err(PlanError::NotReady(id("a"))));
            assert_eq!(p.state(&id("a")), Some(before));
        }
        std::mem::forget(p);
    }

    fn parent() -> Option<StepState> {
        if kani::any() { Some(state()) } else { None }
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn can_release() {
        let current = state();
        let parents = [parent(), parent()];
        let ready = super::can_release(current, parents.into_iter());
        assert_eq!(ready, current == Waiting && parents == [Some(Succeeded); 2]);
        assert!(!super::can_release(Ready, parents.into_iter()));
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn should_block() {
        let current = state();
        let parents = [parent(), parent()];
        let block = super::should_block(current, parents.into_iter());
        let failed = parents.contains(&Some(Failed)) || parents.contains(&Some(Blocked));
        assert_eq!(block, current != Blocked && failed);
        assert!(!super::should_block(Blocked, parents.into_iter()));
    }

    fn empty() -> Plan {
        Plan {
            revision: kani::any(),
            nodes: BTreeMap::new(),
        }
    }

    #[kani::proof]
    #[kani::unwind(2)]
    fn checked__single_root() {
        let nodes = super::checked(std::iter::once(step("a"))).unwrap();
        assert_eq!(nodes.len(), 1);
        let root = nodes.get(&id("a")).unwrap();
        assert_eq!(root.step.id, id("a"));
        assert_eq!(root.state, Waiting);
        assert_eq!(root.changed_at, 1);
        std::mem::forget(nodes);
    }

    #[kani::proof]
    #[kani::unwind(2)]
    fn plan_new__one_initial_revision() {
        let name = if kani::any() { "a" } else { "b" };
        let p = Plan::new(std::iter::once(step(name))).unwrap();
        assert_eq!(p.revision(), 1);
        assert_eq!(p.changed_at(&id(name)), Some(1));
        assert_eq!(p.state(&id(name)), Some(Waiting));
        assert_eq!(p.nodes.len(), 1);
        std::mem::forget(p);
    }

    #[kani::proof]
    #[kani::unwind(2)]
    fn plan_revise__advance_once_or_preserve_the_last_revision() {
        let mut p = empty();
        let before = p.revision();
        let result = p.revise([]);
        if before == u64::MAX {
            assert_eq!(result, Err(PlanError::RevisionExhausted));
            assert_eq!(p.revision(), before);
        } else {
            assert!(result.unwrap().is_empty());
            assert_eq!(p.revision(), before + 1);
        }
        assert!(p.nodes.is_empty());
        kani::cover!(before == u64::MAX);
        kani::cover!(before == u64::MAX - 1);
        std::mem::forget(p);
    }

    #[kani::proof]
    #[kani::unwind(2)]
    fn plan_fail() {
        let mut p = empty();
        assert_eq!(p.fail(&id("a")), Err(PlanError::NotReady(id("a"))));
        assert!(p.nodes.is_empty());
        std::mem::forget(p);
    }

    #[kani::proof]
    #[kani::unwind(2)]
    fn plan_succeed() {
        let mut p = empty();
        assert_eq!(p.succeed(&id("a")), Err(PlanError::NotReady(id("a"))));
        assert!(p.nodes.is_empty());
        std::mem::forget(p);
    }

    #[kani::proof]
    #[kani::unwind(2)]
    fn plan_release() {
        let mut p = empty();
        assert!(p.release().is_empty());
        assert!(p.nodes.is_empty());
        std::mem::forget(p);
    }

    #[kani::proof]
    #[kani::unwind(2)]
    fn plan_block_descendants() {
        let mut p = empty();
        let revision = p.revision();
        p.block_descendants();
        assert_eq!(p.revision(), revision);
        assert!(p.nodes.is_empty());
        std::mem::forget(p);
    }
    #[kani::proof]
    #[kani::unwind(2)]
    fn invalidate_descendants() {
        let old = single(Succeeded);
        let mut new = BTreeMap::new();
        super::invalidate_descendants(&old.nodes, &mut new, 2);
        assert!(new.is_empty());
        std::mem::forget(old);
        std::mem::forget(new);
    }

    #[kani::proof]
    #[kani::unwind(2)]
    fn node_same_inputs() {
        let mut old = node(step("a"), Succeeded);
        old.step.tags.insert("t".into());
        let mut new = node(step("a"), Waiting);
        let work_changed = kani::any();
        let parent_added = kani::any();
        if work_changed {
            new.step.work = "x".into();
        }
        if parent_added {
            new.step.parents.insert(id("b"));
        }
        assert_eq!(old.same_inputs(&new), !work_changed && !parent_added);
        std::mem::forget(old);
        std::mem::forget(new);
    }

    #[kani::proof]
    #[kani::unwind(2)]
    fn node_invalidate() {
        let mut n = node(step("a"), state());
        let revision = kani::any();
        n.invalidate(revision);
        assert_eq!(n.state, Waiting);
        assert_eq!(n.changed_at, revision);
        assert_eq!(n.step.id, id("a"));
        std::mem::forget(n);
    }
}
