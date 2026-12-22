pub mod witness;
use orbist_domain::recovery::{
    CommittedTopology, PromotionAuthorization, PromotionBlock, PromotionEvidence, admit_promotion,
};
use serde::{Deserialize, Serialize};

const COPIES_WITH_STANDBY: usize = 2;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rejection {
    NotLeader,
    AlreadyLeading,
    Unreplicated,
    Contested,
    Unconfirmed,
    Blocked(PromotionBlock),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Topology {
    pub data_voters: Vec<String>,
    pub witness: Option<String>,
}

impl Topology {
    fn voters(&self) -> usize {
        self.data_voters.len() + usize::from(self.witness.is_some())
    }

    fn holds_data(&self, node: &str) -> bool {
        self.data_voters.iter().any(|voter| voter == node)
    }

    fn votes(&self, node: &str) -> bool {
        self.holds_data(node) || self.witness.as_deref() == Some(node)
    }

    fn copies_needed(&self) -> usize {
        self.data_voters.len().min(COPIES_WITH_STANDBY)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct State {
    promised: u64,
    leader: String,
    leading: bool,
    commit: u64,
    contested: bool,
    current: bool,
    #[serde(default)]
    voted_for: Option<String>,
    watermark: (u64, u64),
    topology: Topology,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Payload<T> {
    Barrier,
    Data(T),
    Topology(Topology),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Entry<T> {
    pub generation: u64,
    pub index: u64,
    #[serde(default)]
    pub writer: String,
    pub payload: Payload<T>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Append<T> {
    pub generation: u64,
    pub leader: String,
    after: u64,
    after_generation: u64,
    #[serde(default)]
    after_writer: String,
    entries: Vec<Entry<T>>,
    commit: u64,
    committed: (u64, u64),
    witness: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Copied {
    Stale {
        promised: u64,
        #[serde(default)]
        leader: String,
    },
    Rival,
    Witnessed,
    Mismatch {
        commit: u64,
    },
    Through(u64),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct AppendReply {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) phone_route: Option<(String, Vec<std::net::SocketAddr>)>,
    node: String,
    generation: u64,
    outcome: Copied,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Watermark {
    pub leader: String,
    topology: Topology,
    generation: u64,
    committed: (u64, u64),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct VoteRequest {
    #[serde(default)]
    topology: Option<Topology>,
    pub candidate: String,
    generation: u64,
    position: (u64, u64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Ballot {
    Granted,
    Behind,
    Refused,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct VoteReply {
    node: String,
    generation: u64,
    pub ballot: Ballot,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct FenceReceipt {
    node: String,
    generation: u64,
    position: (u64, u64),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Fence {
    Receipt(FenceReceipt),
    VerifiedOff,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Takeover {
    Planned,
    Manual { confirmed: bool },
}

#[derive(Clone, Default, PartialEq, Eq, Hash)]
struct Peers(Vec<(String, u64)>);

impl Peers {
    fn search(&self, peer: &str) -> Result<usize, usize> {
        orbist_trace::skip!("Pure lookup in in-memory replication credit");
        self.0.binary_search_by(|(key, _)| key.as_str().cmp(peer))
    }

    fn get(&self, peer: &str) -> Option<&u64> {
        orbist_trace::skip!("Pure lookup in in-memory replication credit");
        self.search(peer).ok().map(|at| &self.0[at].1)
    }

    fn get_mut(&mut self, peer: &str) -> Option<&mut u64> {
        orbist_trace::skip!("In-memory replication credit access; callers record transitions");
        self.search(peer).ok().map(|at| &mut self.0[at].1)
    }

    fn insert(&mut self, peer: String, index: u64) -> Option<u64> {
        orbist_trace::skip!("In-memory replication credit update; callers record transitions");
        match self.search(&peer) {
            Ok(at) => Some(std::mem::replace(&mut self.0[at].1, index)),
            Err(at) => {
                self.0.insert(at, (peer, index));
                None
            }
        }
    }

    fn remove(&mut self, peer: &str) -> Option<u64> {
        orbist_trace::skip!("In-memory replication credit update; callers record transitions");
        self.search(peer).ok().map(|at| self.0.remove(at).1)
    }

    fn iter(&self) -> impl Iterator<Item = (&String, &u64)> {
        orbist_trace::skip!("Read-only iteration over in-memory replication credit");
        self.0.iter().map(|(peer, index)| (peer, index))
    }
}

impl std::fmt::Debug for Peers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        orbist_trace::skip!("Debug formatting of in-memory replication credit");
        f.debug_map().entries(self.iter()).finish()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
struct Volatile {
    redirect: Option<String>,
    campaign: Option<u64>,
    votes: Vec<String>,
    matched: Peers,
    next: Peers,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Node<T> {
    id: String,
    state: State,
    log: Vec<Entry<T>>,
    volatile: Volatile,
}

pub(crate) const APPEND_BATCH: usize = 64;

#[must_use]
pub fn admits_generation(seen: u64, offered: u64) -> bool {
    offered >= seen
}

fn length(index: u64) -> usize {
    usize::try_from(index).unwrap_or(usize::MAX)
}

fn receipt_terms(
    previous: u64,
    generation: u64,
    from_prior: bool,
    current: bool,
    position: (u64, u64),
    fenced_at: (u64, u64),
) -> (bool, bool) {
    orbist_trace::skip!("Pure comparison of a fence receipt with the local promise and position");
    (
        from_prior && generation > previous,
        current && position >= fenced_at,
    )
}

fn append_batch<T>(log: &[Entry<T>], after: u64) -> Option<&[Entry<T>]> {
    orbist_trace::skip!("Pure slice of the local log for one replication batch");
    let start = length(after);
    log.get(start..log.len().min(start.saturating_add(APPEND_BATCH)))
}

impl<T> Append<T> {
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

impl AppendReply {
    #[must_use]
    pub fn is_mismatch(&self) -> bool {
        matches!(self.outcome, Copied::Mismatch { .. })
    }
}

impl<T: Clone> Node<T> {
    #[must_use]
    pub fn new(id: &str, topology: Topology) -> Self {
        let leader = topology.data_voters.first().cloned().unwrap_or_default();
        let state = State {
            promised: 1,
            leading: leader == id,
            leader,
            commit: 0,
            contested: false,
            current: true,
            voted_for: None,
            watermark: (0, 0),
            topology,
        };
        Self::restore(id, state, Vec::new())
    }

    #[must_use]
    pub fn restore(id: &str, state: State, log: Vec<Entry<T>>) -> Self {
        Self {
            id: id.to_owned(),
            state,
            log,
            volatile: Volatile::default(),
        }
    }

    pub fn restart(&mut self) {
        self.volatile = Volatile::default();
    }

    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }

    #[must_use]
    pub fn state(&self) -> &State {
        &self.state
    }

    #[must_use]
    pub fn log(&self) -> &[Entry<T>] {
        &self.log
    }

    #[must_use]
    pub fn commit(&self) -> u64 {
        self.state.commit
    }

    #[must_use]
    pub fn leader(&self) -> &str {
        &self.state.leader
    }

    #[must_use]
    pub fn redirect(&self) -> &str {
        self.volatile
            .redirect
            .as_deref()
            .unwrap_or_else(|| self.leader())
    }

    #[must_use]
    pub fn contested(&self) -> bool {
        self.state.contested
    }

    #[must_use]
    pub fn generation(&self) -> u64 {
        self.state.promised
    }

    #[must_use]
    pub fn authority(&self) -> Option<u64> {
        self.state.leading.then_some(self.state.promised)
    }

    #[must_use]
    pub fn topology(&self) -> &Topology {
        self.log
            .iter()
            .rev()
            .find_map(|entry| match &entry.payload {
                Payload::Topology(topology)
                    if topology.witness.is_some() && entry.index > self.commit() =>
                {
                    None
                }
                Payload::Topology(topology) => Some(topology),
                Payload::Barrier | Payload::Data(_) => None,
            })
            .unwrap_or(&self.state.topology)
    }

    #[must_use]
    pub fn holds(&self, peer: &str) -> bool {
        let tip = self.position().1;
        self.volatile
            .matched
            .get(peer)
            .is_some_and(|held| *held >= tip)
    }

    #[must_use]
    pub fn matched(&self, peer: &str) -> u64 {
        orbist_trace::skip!("Read-only peer replication index for standby status");
        self.volatile.matched.get(peer).copied().unwrap_or(0)
    }

    #[must_use]
    pub fn behind(&self) -> u64 {
        orbist_trace::skip!("Read-only local replication lag for standby status");
        self.state.watermark.1.saturating_sub(self.position().1)
    }

    #[must_use]
    pub fn position(&self) -> (u64, u64) {
        self.log
            .last()
            .map_or((0, 0), |entry| (entry.generation, entry.index))
    }

    fn term_at(&self, index: u64) -> Option<(u64, &str)> {
        match index {
            0 => Some((0, "")),
            _ => self
                .log
                .get(length(index - 1))
                .map(|entry| (entry.generation, entry.writer.as_str())),
        }
    }

    fn check_writable(&self) -> Result<(), Rejection> {
        if !self.state.leading {
            Err(Rejection::NotLeader)
        } else if self.state.contested {
            Err(Rejection::Contested)
        } else {
            Ok(())
        }
    }

    fn push(&mut self, payload: Payload<T>) -> u64 {
        let index = self.position().1 + 1;
        self.log.push(Entry {
            generation: self.state.promised,
            index,
            writer: self.id.clone(),
            payload,
        });
        index
    }

    fn advance(&mut self) {
        if self.check_writable().is_err() {
            return;
        }
        let topology = self.topology();
        let own = usize::from(topology.holds_data(&self.id));
        let commit = self
            .log
            .iter()
            .rev()
            .take_while(|entry| entry.index > self.state.commit)
            .filter(|entry| entry.generation == self.state.promised)
            .find(|entry| {
                let others = self
                    .volatile
                    .matched
                    .iter()
                    .filter(|(node, held)| topology.holds_data(node) && **held >= entry.index)
                    .count();
                others + own >= topology.copies_needed()
            })
            .map(|entry| entry.index);
        if let Some(commit) = commit {
            self.state.commit = commit;
        }
    }

    pub fn propose(&mut self, data: T) -> Result<u64, Rejection> {
        self.check_writable()?;
        let index = self.push(Payload::Data(data));
        self.advance();
        Ok(index)
    }

    pub fn readmit(&mut self, node: &str) -> Result<u64, Rejection> {
        self.check_writable()?;
        let mut topology = self.topology().clone();
        if topology.holds_data(node) {
            return Ok(self.position().1);
        }
        if topology.witness.is_some() || node.is_empty() || topology.data_voters.len() >= 3 {
            return Err(Rejection::Blocked(PromotionBlock::InvalidTopology));
        }
        topology.data_voters.push(node.to_owned());
        self.volatile.matched.remove(node);
        let index = self.push(Payload::Topology(topology));
        self.advance();
        Ok(index)
    }

    fn pending_witness(&self) -> bool {
        self.log
            .iter()
            .rev()
            .take_while(|e| e.index > self.commit())
            .any(|entry| matches!(&entry.payload,Payload::Topology(t) if t.witness.is_some()))
    }

    pub fn appoint_witness(&mut self, node: &str) -> Result<u64, Rejection> {
        self.check_writable()?;
        orbist_trace::skip!("Local witness proposal, no external effects");
        let topology = self.topology();
        if node.is_empty()
            || self.pending_witness()
            || topology.data_voters.len() != COPIES_WITH_STANDBY
            || topology.holds_data(node)
        {
            return Err(Rejection::Blocked(PromotionBlock::InvalidTopology));
        }
        let mut topology = topology.clone();
        topology.witness = Some(node.to_owned());
        let index = self.push(Payload::Topology(topology));
        self.advance();
        Ok(index)
    }

    #[must_use]
    pub fn append_for(&self, peer: &str) -> Option<Append<T>> {
        orbist_trace::skip!(
            "Pure construction of a replication message; the replica loop records sends"
        );
        if !self.state.leading || peer == self.id || !self.topology().holds_data(peer) {
            return None;
        }
        let after = self
            .volatile
            .next
            .get(peer)
            .copied()
            .unwrap_or(self.state.commit);
        let (after_generation, after_writer) = self.term_at(after)?;
        Some(Append {
            generation: self.state.promised,
            leader: self.id.clone(),
            after,
            after_generation,
            after_writer: after_writer.to_owned(),
            entries: append_batch(&self.log, after)?.to_vec(),
            commit: self.state.commit,
            committed: (self.term_at(self.state.commit)?.0, self.state.commit),
            witness: self.topology().witness.clone(),
        })
    }

    pub fn on_append(&mut self, append: Append<T>) -> AppendReply {
        orbist_trace::skip!("Pure consensus transition, replica adds local phone route");
        let generation = append.generation;
        let outcome = self.receive(append);
        AppendReply {
            phone_route: None,
            node: self.id.clone(),
            generation,
            outcome,
        }
    }

    #[must_use]
    pub fn watermark_for(&self, peer: &str) -> Option<Watermark> {
        if !self.state.leading || self.topology().witness.as_deref() != Some(peer) {
            return None;
        }
        Some(Watermark {
            leader: self.id.clone(),
            topology: self.topology().clone(),
            generation: self.generation(),
            committed: (self.term_at(self.commit())?.0, self.commit()),
        })
    }

    pub fn observe_watermark(&mut self, mark: &Watermark) -> bool {
        if mark.topology.witness.as_deref() != Some(&self.id)
            || !mark.topology.holds_data(&mark.leader)
            || mark.generation < self.generation()
            || self.topology().holds_data(&self.id)
        {
            return false;
        }
        if mark.generation > self.generation() {
            self.state.voted_for = None;
        }
        self.state.promised = mark.generation;
        self.state.watermark = self.state.watermark.max(mark.committed);
        self.state.topology.clone_from(&mark.topology);
        true
    }

    fn receive(&mut self, append: Append<T>) -> Copied {
        if self.topology().witness.as_deref() == Some(&self.id) {
            return Copied::Witnessed;
        }
        if append.generation == self.state.promised
            && self.state.leading
            && append.leader != self.id
        {
            self.state.contested = true;
            return Copied::Rival;
        }
        if append.generation < self.state.promised {
            return Copied::Stale {
                leader: self.state.leader.clone(),
                promised: self.state.promised,
            };
        }
        self.state.promised = append.generation;
        self.volatile.redirect = None;
        self.state.leader = append.leader;
        self.state.leading = false;
        self.state.contested = false;
        if append.witness.as_deref() == Some(self.id.as_str()) {
            self.state.topology.witness = append.witness;
            self.state.watermark = self.state.watermark.max(append.committed);
            return Copied::Witnessed;
        }
        let expected = (append.after_generation, append.after_writer.as_str());
        if self.term_at(append.after) != Some(expected) {
            self.state.current = false;
            return Copied::Mismatch {
                commit: self.state.commit,
            };
        }
        let mut last = append.after;
        for entry in append.entries {
            last = entry.index;
            if self.term_at(entry.index) != Some((entry.generation, entry.writer.as_str())) {
                self.log.truncate(length(entry.index - 1));
                self.log.push(entry);
            }
        }
        self.state.current = last >= append.commit;
        self.state.commit = self.state.commit.max(append.commit.min(last));
        Copied::Through(last)
    }

    pub fn on_append_reply(&mut self, reply: &AppendReply) -> Result<(), Rejection> {
        orbist_trace::skip!("Local replication credit update, no external effects");
        if reply.generation != self.state.promised || !self.state.leading {
            return Ok(());
        }
        match reply.outcome {
            Copied::Rival => {
                self.state.contested = true;
                return Err(Rejection::Contested);
            }
            Copied::Stale {
                promised,
                ref leader,
            } => {
                if !leader.is_empty() {
                    self.volatile.redirect = Some(leader.clone());
                }
                self.state.promised = promised.max(self.state.promised);
                self.state.leading = false;
                return Err(Rejection::NotLeader);
            }
            Copied::Mismatch { commit } => {
                self.volatile.next.insert(reply.node.clone(), commit);
            }
            Copied::Through(last) => {
                let matched = if let Some(held) = self.volatile.matched.get_mut(&reply.node) {
                    *held = last.max(*held);
                    *held
                } else {
                    self.volatile.matched.insert(reply.node.clone(), last);
                    last
                };
                self.volatile.next.insert(reply.node.clone(), matched);
                self.advance();
            }
            Copied::Witnessed => {}
        }
        Ok(())
    }

    pub fn campaign(&mut self, floor: u64) -> Result<VoteRequest, Rejection> {
        orbist_trace::skip!("Local consensus transition with no external effects");
        if self.state.leading {
            return Err(Rejection::AlreadyLeading);
        }
        let topology = self.topology();
        if !topology.holds_data(&self.id) {
            return Err(Rejection::Blocked(PromotionBlock::IneligibleCandidate));
        }
        if self.pending_witness() {
            return Err(Rejection::Unreplicated);
        }
        match topology.voters() {
            0 | 1 => return Err(Rejection::Blocked(PromotionBlock::MajorityRequired)),
            2 => {
                return Err(Rejection::Blocked(
                    PromotionBlock::HandoffOrManualRecoveryRequired,
                ));
            }
            _ => {}
        }
        let generation = self
            .state
            .promised
            .max(floor)
            .checked_add(1)
            .ok_or(Rejection::Blocked(PromotionBlock::StaleEpoch))?;
        self.state.promised = generation;
        self.state.contested = false;
        self.volatile.campaign = Some(generation);
        self.volatile.votes.clear();
        self.volatile.votes.push(self.id.clone());
        Ok(VoteRequest {
            topology: Some(self.topology().clone()),
            candidate: self.id.clone(),
            generation,
            position: self.position(),
        })
    }

    pub fn on_vote(&mut self, request: &VoteRequest) -> VoteReply {
        let ballot = if self.pending_witness()
            || (self.topology().witness.is_some()
                && request.topology.as_ref() != Some(self.topology()))
            || !self.topology().holds_data(&request.candidate)
            || !self.topology().votes(&self.id)
            || request.generation < self.state.promised
        {
            Ballot::Refused
        } else if request.generation == self.state.promised
            && self.topology().witness.as_deref() == Some(&self.id)
            && self.state.voted_for.as_ref() == Some(&request.candidate)
        {
            Ballot::Granted
        } else if request.generation == self.state.promised {
            Ballot::Refused
        } else if request.position.1 < self.state.watermark.1
            || request.position < self.position().max(self.state.watermark)
        {
            Ballot::Behind
        } else {
            self.state.promised = request.generation;
            if self.topology().witness.as_deref() == Some(&self.id) {
                self.state.voted_for = Some(request.candidate.clone());
            }
            self.state.leading = false;
            self.state.contested = false;
            Ballot::Granted
        };
        VoteReply {
            node: self.id.clone(),
            generation: request.generation,
            ballot,
        }
    }

    pub(crate) fn verified_reply(&self, peer: &str, reply: &VoteReply) -> bool {
        peer == reply.node && self.topology().votes(peer) && reply.generation == self.generation()
    }

    pub fn on_vote_reply(&mut self, reply: &VoteReply) -> Result<bool, Rejection> {
        orbist_trace::skip!("Local consensus transition with no external effects");
        let open = self.volatile.campaign == Some(self.state.promised)
            && reply.generation == self.state.promised
            && !self.state.leading;
        if !open || reply.ballot != Ballot::Granted || !self.topology().votes(&reply.node) {
            return Ok(false);
        }
        if let Err(index) = self.volatile.votes.binary_search(&reply.node) {
            self.volatile.votes.insert(index, reply.node.clone());
        }
        if self.volatile.votes.len() * 2 <= self.topology().voters() {
            return Ok(false);
        }
        let ballot: Vec<&str> = self.volatile.votes.iter().map(String::as_str).collect();
        self.admit(
            reply.generation - 1,
            reply.generation,
            self.state.current,
            true,
            PromotionAuthorization::VerifiedVotes(&ballot),
        )?;
        self.lead(reply.generation);
        Ok(true)
    }

    pub fn fence(&mut self, generation: u64) -> Result<FenceReceipt, Rejection> {
        if generation <= self.state.promised {
            return Err(Rejection::Blocked(PromotionBlock::StaleEpoch));
        }
        self.state.promised = generation;
        self.state.leading = false;
        Ok(FenceReceipt {
            node: self.id.clone(),
            generation,
            position: self.position(),
        })
    }

    pub(crate) fn fence_standby(
        &mut self,
        generation: u64,
        successor: String,
        position: (u64, u64),
    ) -> Option<FenceReceipt> {
        orbist_trace::skip!("Replica step records durable changes of authority");
        if self.topology().witness.is_some()
            || self.topology().data_voters.len() != 2
            || successor == self.id
            || !self.topology().holds_data(&successor)
            || self.position() != position
            || self.check_writable().is_err()
        {
            return None;
        }
        let receipt = self.fence(generation).ok()?;
        self.state.leader = successor;
        self.volatile.redirect = None;
        Some(receipt)
    }

    pub fn take_over(
        &mut self,
        takeover: Takeover,
        fence: Option<&Fence>,
    ) -> Result<u64, Rejection> {
        orbist_trace::skip!("Local consensus transition with no external effects");
        match (takeover, fence) {
            (Takeover::Manual { confirmed: false }, _) => return Err(Rejection::Unconfirmed),
            (Takeover::Planned, Some(Fence::VerifiedOff) | None) => {
                return Err(Rejection::Blocked(PromotionBlock::PriorLeaderUnfenced));
            }
            _ => {}
        }
        let previous = self.state.promised;
        let prior = self.state.leader.clone();
        let (generation, fenced, current) = match fence {
            Some(Fence::Receipt(receipt)) => {
                let (fenced, current) = receipt_terms(
                    previous,
                    receipt.generation,
                    receipt.node == prior,
                    self.state.current,
                    self.position(),
                    receipt.position,
                );
                (receipt.generation, fenced, current)
            }
            Some(Fence::VerifiedOff) | None => (
                previous
                    .checked_add(1)
                    .ok_or(Rejection::Blocked(PromotionBlock::StaleEpoch))?,
                fence.is_some(),
                self.state.current,
            ),
        };
        let authorization = match takeover {
            Takeover::Planned => PromotionAuthorization::PlannedHandoff,
            Takeover::Manual { .. } => PromotionAuthorization::AuthorizedManualRecovery,
        };
        self.admit(previous, generation, current, fenced, authorization)?;
        self.state.promised = generation;
        if takeover != Takeover::Planned {
            let mut topology = self.topology().clone();
            topology.data_voters.retain(|voter| *voter != prior);
            topology.witness = None;
            self.push(Payload::Topology(topology));
        }
        self.lead(generation);
        Ok(generation)
    }

    pub fn release(&mut self, target: &str) -> Result<FenceReceipt, Rejection> {
        orbist_trace::skip!("Local consensus transition with no external effects");
        self.check_writable()?;
        if !self.topology().holds_data(target) {
            return Err(Rejection::Blocked(PromotionBlock::IneligibleCandidate));
        }
        let held = self.volatile.matched.get(target).copied().unwrap_or(0);
        if held < self.position().1 {
            return Err(Rejection::Unreplicated);
        }
        self.fence(
            self.state
                .promised
                .checked_add(1)
                .ok_or(Rejection::Blocked(PromotionBlock::StaleEpoch))?,
        )
    }

    pub fn accept_handoff(&mut self, receipt: &FenceReceipt) -> Result<u64, Rejection> {
        if self.topology().voters() <= COPIES_WITH_STANDBY {
            return self.take_over(Takeover::Planned, Some(&Fence::Receipt(receipt.clone())));
        }
        if receipt.node != self.state.leader {
            return Err(Rejection::Blocked(PromotionBlock::PriorLeaderUnfenced));
        }
        let votes = [receipt.node.clone(), self.id.clone()];
        let ballot: Vec<&str> = votes.iter().map(String::as_str).collect();
        self.admit(
            self.state.promised,
            receipt.generation,
            self.state.current && self.position() >= receipt.position,
            true,
            PromotionAuthorization::VerifiedVotes(&ballot),
        )?;
        self.lead(receipt.generation);
        Ok(receipt.generation)
    }

    pub fn observe_claim(&mut self, generation: u64, claimant: &str) {
        if claimant == self.id {
            return;
        }
        if generation > self.state.promised {
            self.state.promised = generation;
            self.state.leading = false;
        } else if generation == self.state.promised && self.state.leading {
            self.state.contested = true;
        }
    }

    pub fn choose_self(&mut self, loser: &Fence) -> Result<u64, Rejection> {
        orbist_trace::skip!("Local consensus transition with no external effects");
        if !self.state.contested {
            return Err(Rejection::Blocked(
                PromotionBlock::HandoffOrManualRecoveryRequired,
            ));
        }
        let generation = match loser {
            Fence::Receipt(receipt)
                if receipt.generation > self.state.promised && receipt.node != self.id =>
            {
                receipt.generation
            }
            Fence::Receipt(_) => {
                return Err(Rejection::Blocked(PromotionBlock::PriorLeaderUnfenced));
            }
            Fence::VerifiedOff => self
                .state
                .promised
                .checked_add(1)
                .ok_or(Rejection::Blocked(PromotionBlock::StaleEpoch))?,
        };
        self.lead(generation);
        Ok(generation)
    }

    fn admit(
        &self,
        previous: u64,
        generation: u64,
        current: bool,
        fenced: bool,
        authorization: PromotionAuthorization<'_>,
    ) -> Result<(), Rejection> {
        let topology = self.topology();
        let data: Vec<&str> = topology.data_voters.iter().map(String::as_str).collect();
        let committed = CommittedTopology {
            data_voters: &data,
            witness: topology.witness.as_deref(),
            leader: &self.state.leader,
            epoch: previous,
        };
        let evidence = PromotionEvidence {
            candidate: &self.id,
            epoch: generation,
            eligible: true,
            data_current: current,
            prior_leader_fenced: fenced,
            authorization,
        };
        admit_promotion(&committed, &evidence).map_err(Rejection::Blocked)
    }

    fn lead(&mut self, generation: u64) {
        self.state.promised = generation;
        self.state.leading = true;
        self.state.contested = false;
        self.state.leader.clone_from(&self.id);
        self.volatile = Volatile::default();
        self.push(Payload::Barrier);
        self.advance();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn log_of(len: u64, generation: u64) -> Vec<Entry<u8>> {
        (1..=len)
            .map(|index| Entry {
                generation,
                index,
                writer: "a".into(),
                payload: Payload::Data(u8::try_from(index % 256).unwrap()),
            })
            .collect()
    }

    #[test]
    fn peers_match_an_ordered_map_under_random_operations() {
        let names = ["", "a", "b", "c", "w", "ab", "b0"];
        let mut seed = 0x2545_f491_4f6c_dd1d_u64;
        for _ in 0..500 {
            let mut peers = Peers::default();
            let mut reference = std::collections::BTreeMap::new();
            for _ in 0..40 {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                let name = names[usize::try_from(seed % 7).unwrap()];
                let index = seed >> 40;
                match (seed >> 8) % 4 {
                    0 => assert_eq!(
                        peers.insert(name.into(), index),
                        reference.insert(name.to_owned(), index)
                    ),
                    1 => assert_eq!(peers.remove(name), reference.remove(name)),
                    2 => {
                        if let (Some(held), Some(expected)) =
                            (peers.get_mut(name), reference.get_mut(name))
                        {
                            *held = index.max(*held);
                            *expected = index.max(*expected);
                        }
                    }
                    _ => assert_eq!(peers.get(name), reference.get(name)),
                }
                assert!(peers.iter().eq(reference.iter()));
            }
            assert_eq!(format!("{peers:?}"), format!("{reference:?}"));
        }
    }

    #[test]
    fn append_batch_matches_the_unbounded_iterator_batch() {
        let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
        for _ in 0..2000 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let len = seed % 200;
            let log = log_of(len, seed % 3);
            for after in [
                0,
                seed % 210,
                len.saturating_sub(64),
                len,
                len + 1,
                u64::MAX,
            ] {
                let reference: Option<Vec<Entry<u8>>> = log
                    .get(length(after)..)
                    .map(|rest| rest.iter().take(APPEND_BATCH).cloned().collect());
                assert_eq!(append_batch(&log, after).map(<[_]>::to_vec), reference);
            }
        }
    }

    #[test]
    fn append_for_sends_at_most_one_batch_from_the_follower_position() {
        let mut node = pair("a");
        node.lead(1);
        for value in 0..150 {
            node.propose(value).unwrap();
        }
        let first = node.append_for("b").unwrap();
        assert_eq!(first.len(), APPEND_BATCH);
        assert_eq!(first.entries[0].index, 1);
        node.volatile.next.insert("b".into(), 100);
        let tail = node.append_for("b").unwrap();
        assert_eq!(tail.after, 100);
        assert_eq!(tail.len(), 51);
        assert_eq!(tail.entries[0].index, 101);
        node.volatile.next.insert("b".into(), 152);
        assert!(node.append_for("b").is_none());
    }

    fn pair(id: &str) -> Node<u8> {
        Node::new(
            id,
            Topology {
                data_voters: vec!["a".into(), "b".into()],
                witness: None,
            },
        )
    }

    #[test]
    fn witnessed_campaign_counts_each_voter_once() {
        for voter in ["a", "w"] {
            let mut standby = pair("b");
            standby.state.topology.witness = Some("w".into());
            let mut peer = Node::<u8>::new(voter, standby.topology().clone());
            let request = standby.campaign(u64::MAX - 1).unwrap();
            let mut reply = peer.on_vote(&request);
            reply.node = "b".into();
            assert!(!standby.on_vote_reply(&reply).unwrap());
            reply.node = voter.into();
            assert!(standby.on_vote_reply(&reply).unwrap());
            assert!(!standby.on_vote_reply(&reply).unwrap());
            assert_eq!(standby.authority(), Some(u64::MAX));
            assert_eq!(standby.position(), (u64::MAX, 1));
            assert!(peer.authority().is_none());
        }
    }

    #[test]
    fn witnessed_campaign_rejects_invalid_and_late_votes() {
        let mut standby = pair("b");
        standby.state.topology.witness = Some("w".into());
        let request = standby.campaign(1).unwrap();
        for (node, generation, ballot) in [
            ("w", 1, Ballot::Granted),
            ("w", u64::MAX, Ballot::Granted),
            ("w", request.generation, Ballot::Refused),
            ("x", request.generation, Ballot::Granted),
        ] {
            let reply = VoteReply {
                node: node.into(),
                generation,
                ballot,
            };
            assert!(!standby.on_vote_reply(&reply).unwrap());
            assert_eq!(standby.volatile.votes, ["b"]);
        }
        standby.restart();
        let reply = VoteReply {
            node: "w".into(),
            generation: request.generation,
            ballot: Ballot::Granted,
        };
        assert!(!standby.on_vote_reply(&reply).unwrap());
        assert!(standby.authority().is_none());
    }

    #[test]
    fn planned_and_replayed_fences_apply_the_receipt_terms() {
        for generation in [2, 3, 1_000, u64::MAX] {
            for value in [0, 7, u8::MAX] {
                let mut new = pair("b");
                new.log.push(Entry {
                    generation: 1,
                    index: 1,
                    writer: "a".into(),
                    payload: Payload::Data(value),
                });
                let receipt = FenceReceipt {
                    node: "a".into(),
                    generation,
                    position: (1, 1),
                };
                assert_eq!(new.accept_handoff(&receipt), Ok(generation));
                assert_eq!(new.authority(), Some(generation));
                assert_eq!(new.state.leader, "b");
                assert_eq!(new.log[0].payload, Payload::Data(value));
                assert_eq!(new.position(), (generation, 2));
                assert_eq!(new.log[1].payload, Payload::Barrier);
                assert_eq!(new.log[1].writer, "b");
                assert_eq!(new.commit(), 0);
                assert!(new.accept_handoff(&receipt).is_err());
                assert_eq!(new.position(), (generation, 2));
                assert_eq!(new.authority(), Some(generation));
            }
        }
    }

    #[test]
    fn delayed_reply_keeps_replication_credit_for_handoff() {
        let mut home = pair("a");
        let mut standby = pair("b");
        home.propose(1).unwrap();
        let delayed = standby.on_append(home.append_for("b").unwrap());
        home.propose(2).unwrap();
        let latest = standby.on_append(home.append_for("b").unwrap());
        home.on_append_reply(&latest).unwrap();
        home.on_append_reply(&delayed).unwrap();
        assert_eq!(home.commit(), 2);
        assert_eq!(home.matched("b"), 2);
        assert!(home.append_for("b").unwrap().is_empty());
        let receipt = home.release("b").unwrap();
        home.restart();
        assert!(home.authority().is_none());
        assert_eq!(standby.accept_handoff(&receipt), Ok(2));
        assert!(standby.accept_handoff(&receipt).is_err());
        assert_eq!(standby.position(), (2, 3));
    }

    #[test]
    fn take_over_rejects_exhausted_generation() {
        let mut node = pair("b");
        node.state.promised = u64::MAX;

        let state = node.state.clone();
        assert_eq!(
            node.take_over(
                Takeover::Manual { confirmed: true },
                Some(&Fence::VerifiedOff)
            ),
            Err(Rejection::Blocked(PromotionBlock::StaleEpoch))
        );
        assert_eq!(node.state, state);
        assert_eq!(node.log, []);
    }

    #[test]
    fn release_rejects_exhausted_generation() {
        let mut node = pair("a");
        node.state.promised = u64::MAX;

        let state = node.state.clone();
        assert_eq!(
            node.release("b"),
            Err(Rejection::Blocked(PromotionBlock::StaleEpoch))
        );
        assert_eq!(node.state, state);
        assert_eq!(node.log, []);
    }

    #[test]
    fn choose_self_rejects_exhausted_generation() {
        let mut node = pair("a");
        node.state.promised = u64::MAX;
        node.observe_claim(u64::MAX, "b");
        let state = node.state.clone();
        assert_eq!(
            node.choose_self(&Fence::VerifiedOff),
            Err(Rejection::Blocked(PromotionBlock::StaleEpoch))
        );
        assert_eq!(node.state, state);
        assert_eq!(node.log, []);
    }
}

#[cfg(kani)]
mod proofs {
    #![allow(non_snake_case)]

    use super::*;
    use std::mem::forget;

    fn pair(id: &str) -> Node<u8> {
        Node::new(
            id,
            Topology {
                data_voters: vec!["a".into(), "b".into()],
                witness: None,
            },
        )
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn node_take_over__exhausted_generation() {
        let mut node = pair("b");
        node.state.promised = u64::MAX;

        let state = node.state.clone();
        assert_eq!(
            node.take_over(
                Takeover::Manual { confirmed: true },
                Some(&Fence::VerifiedOff)
            ),
            Err(Rejection::Blocked(PromotionBlock::StaleEpoch))
        );
        assert_eq!(node.state, state);
        assert!(node.log.is_empty());
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn node_release__generation_boundary() {
        let mut node = pair("a");
        let generation: u64 = kani::any();
        node.state.promised = generation;
        let state = node.state.clone();
        let result = node.release("b");
        kani::cover!(generation == u64::MAX);
        if generation == u64::MAX {
            assert_eq!(result, Err(Rejection::Blocked(PromotionBlock::StaleEpoch)));
            assert_eq!(node.state, state);
        } else {
            let receipt = result.unwrap();
            assert_eq!(receipt.generation, generation + 1);
            assert_eq!(node.generation(), receipt.generation);
            assert_eq!(receipt.node, "a");
            assert!(node.authority().is_none());
        }
        assert!(node.log.is_empty());
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn node_choose_self__verified_off() {
        let mut node = pair("a");
        let generation: u64 = kani::any();
        node.state.promised = generation;
        node.observe_claim(generation, "b");
        let state = node.state.clone();
        let result = node.choose_self(&Fence::VerifiedOff);
        kani::cover!(generation == u64::MAX);
        if generation == u64::MAX {
            assert_eq!(result, Err(Rejection::Blocked(PromotionBlock::StaleEpoch)));
            assert_eq!(node.state, state);
            assert!(node.log.is_empty());
        } else {
            assert_eq!(result, Ok(generation + 1));
            assert_eq!(node.authority(), Some(generation + 1));
            assert_eq!(node.position(), (generation + 1, 1));
            assert!(node.check_writable().is_ok());
        }
    }

    fn data(index: u64, value: u8) -> Entry<u8> {
        Entry {
            generation: 1,
            index,
            writer: "a".into(),
            payload: Payload::Data(value),
        }
    }

    fn triple(id: &str) -> Node<u8> {
        Node::new(
            id,
            Topology {
                data_voters: vec!["a".into(), "b".into(), "c".into()],
                witness: None,
            },
        )
    }

    fn witnessed(id: &str) -> Node<u8> {
        let mut node = pair(id);
        node.state.topology.witness = Some("w".into());
        node
    }

    fn candidate(generation: u64) -> Node<u8> {
        let mut node = witnessed("b");
        node.state.promised = generation;
        node.volatile.campaign = Some(generation);
        node.volatile.votes = Vec::with_capacity(2);
        node.volatile.votes.push("b".into());
        node
    }

    fn witnessed_majority<T: Clone>(
        node: &Node<T>,
        previous: u64,
        generation: u64,
        current: bool,
        fenced: bool,
        authorization: PromotionAuthorization<'_>,
    ) -> Result<(), Rejection> {
        assert_eq!(node.topology().data_voters, ["a", "b"]);
        assert_eq!(node.topology().witness.as_deref(), Some("w"));
        assert_eq!(node.state.leader, "a");
        assert_eq!(node.id(), "b");
        assert_eq!(previous.checked_add(1), Some(generation));
        assert_eq!(node.volatile.campaign, Some(generation));
        assert!(current && fenced);
        let PromotionAuthorization::VerifiedVotes(votes) = authorization else {
            panic!("majority requires verified votes");
        };
        assert!(matches!(votes, ["a", "b"] | ["b", "w"]));
        Ok(())
    }

    fn no_promotion(
        _: &CommittedTopology<'_>,
        _: &PromotionEvidence<'_>,
    ) -> Result<(), PromotionBlock> {
        panic!("minority attempted promotion");
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn node_admit__witnessed_majority() {
        let node = witnessed("b");
        let generation: u64 = kani::any();
        kani::assume(generation > 1);
        let witness: bool = kani::any();
        let votes = if witness { ["b", "w"] } else { ["a", "b"] };
        let result = node.admit(
            generation - 1,
            generation,
            true,
            true,
            PromotionAuthorization::VerifiedVotes(&votes),
        );
        kani::cover!((generation == u64::MAX) & witness);
        kani::cover!((generation == u64::MAX) & !witness);
        assert_eq!(result, Ok(()));
        forget(node);
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn node_on_vote__witnessed_campaign() {
        let witness: bool = kani::any();
        let voter = if witness { "w" } else { "a" };
        let mut node = witnessed(voter);
        let generation: u64 = kani::any();
        kani::assume(generation > 1);
        let request = VoteRequest {
            topology: Some(node.topology().clone()),
            candidate: "b".into(),
            generation,
            position: (0, 0),
        };
        let reply = node.on_vote(&request);
        kani::cover!((generation == u64::MAX) & !witness);
        kani::cover!((generation == u64::MAX) & witness);
        assert_eq!(reply.node, voter);
        assert_eq!(reply.generation, generation);
        assert_eq!(reply.ballot, Ballot::Granted);
        assert!(node.authority().is_none());
    }

    #[kani::proof]
    #[kani::unwind(3)]
    #[kani::stub(super::Node::admit, witnessed_majority)]
    fn node_on_vote_reply__majority() {
        let generation: u64 = kani::any();
        kani::assume(generation > 1);
        let mut node = candidate(generation);
        let reply = VoteReply {
            node: "w".into(),
            generation,
            ballot: Ballot::Granted,
        };
        assert!(node.on_vote_reply(&reply).unwrap());
        kani::cover!(node.authority() == Some(u64::MAX));
        assert_eq!(node.authority(), Some(generation));
        assert_eq!(node.commit(), 0);
        assert_eq!(node.position(), (generation, 1));
        forget(node);
    }

    #[kani::proof]
    #[kani::unwind(3)]
    #[kani::stub(orbist_domain::recovery::admit_promotion, no_promotion)]
    fn node_on_vote_reply__minority() {
        let mut node = candidate(2);
        let mut reply = VoteReply {
            node: "x".into(),
            generation: 2,
            ballot: Ballot::Granted,
        };
        assert!(!node.on_vote_reply(&reply).unwrap());
        reply.node = "b".into();
        assert!(!node.on_vote_reply(&reply).unwrap());
        node.restart();
        reply.node = "w".into();
        reply.generation = kani::any();
        assert!(!node.on_vote_reply(&reply).unwrap());
        assert!(node.authority().is_none());
        forget(node);
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn node_advance__copy_progress_initial() {
        let mut node = witnessed("a");
        node.push(Payload::Data(kani::any()));
        node.push(Payload::Data(kani::any()));
        let first = if kani::any() { 1 } else { 2 };
        node.volatile.matched.insert("b".into(), first);
        node.advance();
        assert_eq!(node.commit(), first);
        assert_eq!(node.matched("b"), first);
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn node_on_append_reply__copy_progress() {
        let mut node = witnessed("a");
        node.log = vec![data(1, kani::any()), data(2, kani::any())];
        let first = 1;
        node.volatile.matched.insert("b".into(), first);
        node.state.commit = first;
        let second = if kani::any() { 1 } else { 2 };
        let reply = AppendReply {
            node: "b".into(),
            generation: 1,
            outcome: Copied::Through(second),
            phone_route: None,
        };
        node.on_append_reply(&reply).unwrap();
        assert_eq!(node.matched("b"), first.max(second));
        assert_eq!(node.commit(), first.max(second));
        forget(node);
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn node_on_append_reply__copy_progress_already_committed() {
        let mut node = witnessed("a");
        node.log = vec![data(1, kani::any()), data(2, kani::any())];
        let first = 2;
        node.volatile.matched.insert("b".into(), first);
        node.state.commit = first;
        let second = if kani::any() { 1 } else { 2 };
        let reply = AppendReply {
            node: "b".into(),
            generation: 1,
            outcome: Copied::Through(second),
            phone_route: None,
        };
        node.on_append_reply(&reply).unwrap();
        assert_eq!(node.matched("b"), first.max(second));
        assert_eq!(node.commit(), first.max(second));
        forget(node);
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn node_advance__witness_never_counts() {
        let mut node = witnessed("a");
        node.propose(kani::any()).unwrap();
        node.volatile.matched.insert("w".into(), kani::any());
        node.advance();
        assert_eq!(node.commit(), 0);
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn node_on_vote__durable_witness_ballot() {
        let mut node = witnessed("w");
        let generation: u64 = kani::any();
        kani::assume(generation > 1);
        let mut request = VoteRequest {
            topology: Some(node.topology().clone()),
            candidate: if kani::any() { "a" } else { "b" }.into(),
            generation,
            position: (1, 1),
        };
        assert_eq!(node.on_vote(&request).ballot, Ballot::Granted);
        let mut recovered = Node::<u8>::restore("w", node.state, vec![]);
        assert_eq!(recovered.on_vote(&request).ballot, Ballot::Granted);
        request.candidate = if request.candidate == "a" { "b" } else { "a" }.into();
        request.generation = kani::any();
        kani::cover!(generation == u64::MAX && request.generation == generation);
        kani::cover!(request.generation > generation);
        let ballot = recovered.on_vote(&request).ballot;
        assert_eq!(ballot == Ballot::Granted, request.generation > generation);
        assert_eq!(recovered.generation(), generation.max(request.generation));
        assert!(recovered.authority().is_none());
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn node_observe_watermark__behind_candidate() {
        let mut node = witnessed("w");
        let acknowledged: u64 = kani::any();
        let mark = Watermark {
            leader: "a".into(),
            topology: node.topology().clone(),
            generation: 3,
            committed: (2, acknowledged),
        };
        assert!(node.observe_watermark(&mark));
        let stale = Watermark {
            generation: kani::any(),
            committed: (2, 0),
            ..mark
        };
        assert_eq!(node.observe_watermark(&stale), stale.generation >= 3);
        assert_eq!(node.state.watermark, (2, acknowledged));
        let request = VoteRequest {
            topology: Some(node.topology().clone()),
            candidate: "b".into(),
            generation: 4,
            position: (kani::any(), kani::any()),
        };
        let ballot = node.on_vote(&request).ballot;
        kani::cover!(ballot == Ballot::Behind && request.position.0 > 2);
        kani::cover!(ballot == Ballot::Granted);
        if stale.generation >= 4 {
            assert_eq!(ballot, Ballot::Refused);
        } else if request.position.0 < 2 || request.position.1 < acknowledged {
            assert_eq!(ballot, Ballot::Behind);
        } else {
            assert_eq!(ballot, Ballot::Granted);
        }
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn node_on_vote__data_voter_steps_down() {
        let mut node = triple("a");
        node.push(Payload::Data(kani::any()));
        let mut request = VoteRequest {
            topology: Some(Topology {
                data_voters: vec!["a".into(), "b".into(), "c".into()],
                witness: None,
            }),
            candidate: "b".into(),
            generation: kani::any(),
            position: (1, kani::any()),
        };
        let granted = node.on_vote(&request).ballot == Ballot::Granted;
        assert_eq!(granted, request.generation > 1 && request.position.1 > 0);
        kani::cover!(granted);
        node.restart();
        assert_eq!(node.check_writable().is_err(), granted);
        request.candidate = "c".into();
        assert_ne!(node.on_vote(&request).ballot, Ballot::Granted);
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn node_campaign__ineligible() {
        let floor = kani::any();
        assert!(witnessed("w").campaign(floor).is_err());
        assert!(witnessed("x").campaign(floor).is_err());
        assert!(pair("b").campaign(floor).is_err());
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn node_campaign__floor() {
        let mut node = witnessed("b");
        let floor: u64 = kani::any();
        node.state.promised = kani::any();
        let before = node.generation();
        let result = node.campaign(floor);
        kani::cover!(result.is_ok() && floor > before);
        if before.max(floor) == u64::MAX {
            assert!(result.is_err());
            assert_eq!(node.generation(), before);
        } else {
            let request = result.unwrap();
            assert!(request.generation > floor && request.generation > before);
            assert_eq!(node.generation(), request.generation);
            assert_eq!(node.volatile.votes.len(), 1);
            assert_eq!(node.volatile.votes[0], "b");
            assert_eq!(node.volatile.campaign, Some(request.generation));
            assert_eq!(request.generation, before.max(floor) + 1);
            assert_eq!(request.candidate, "b");
            assert_eq!(request.position, (0, 0));
            assert_eq!(request.topology.as_ref(), Some(node.topology()));
        }
        assert!(node.authority().is_none());
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn node_observe_claim__restart_blocks_conflicts() {
        let mut node = pair("a");
        let seen = kani::any();
        node.state.promised = seen;
        let offered = kani::any();
        node.observe_claim(offered, "b");
        node.restart();
        assert_eq!(node.generation(), seen.max(offered));
        let result = node.propose(kani::any());
        if offered == seen {
            assert_eq!(result, Err(Rejection::Contested));
        } else if offered > seen {
            assert_eq!(result, Err(Rejection::NotLeader));
        } else {
            assert_eq!(result, Ok(1));
        }
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn node_fence_standby__matching_successor_tip() {
        let mut node = pair("a");
        node.propose(kani::any()).unwrap();
        let successor = if kani::any() { "b" } else { "x" };
        let position = (kani::any(), kani::any());
        let generation = kani::any();
        let receipt = node.fence_standby(generation, successor.into(), position);
        kani::cover!(receipt.is_some());
        assert_eq!(
            receipt.is_some(),
            successor == "b" && position == (1, 1) && generation > 1
        );
        if let Some(r) = receipt {
            assert_eq!(r.node, "a");
            assert_eq!(r.position, position);
            assert_eq!(r.generation, generation);
            node.restart();
            assert_eq!(node.redirect(), "b");
            assert_eq!(node.propose(0), Err(Rejection::NotLeader));
        } else {
            assert_eq!(node.authority(), Some(1));
        }
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn node_take_over__manual_recovery() {
        let mut node = pair("b");
        node.log.reserve(2);
        let confirmed = kani::any();
        let offline: bool = kani::any();
        node.state.current = kani::any();
        let current = node.state.current;
        let fence = offline.then_some(Fence::VerifiedOff);
        let result = node.take_over(Takeover::Manual { confirmed }, fence.as_ref());
        kani::cover!(result.is_ok());
        if confirmed && offline && current {
            assert_eq!(result, Ok(2));
            assert_eq!(node.authority(), Some(2));
            assert!(!node.topology().votes("a"));
            assert_eq!(node.commit(), node.position().1);
        } else {
            assert!(result.is_err());
            assert_eq!(node.generation(), 1);
            assert!(node.authority().is_none());
            assert!(node.log.is_empty());
        }
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn node_fence__planned_handoff() {
        let mut old = pair("a");
        old.push(Payload::Data(kani::any()));
        let generation: u64 = kani::any();
        kani::assume(generation > 1);
        let receipt = old.fence(generation).unwrap();
        old.restart();
        kani::cover!(generation == u64::MAX);
        assert_eq!(old.check_writable(), Err(Rejection::NotLeader));
        assert_eq!(receipt.node, "a");
        assert_eq!(receipt.generation, generation);
        assert_eq!(receipt.position, (1, 1));
    }

    #[kani::proof]
    fn receipt_terms__planned_fence_from_the_prior_leader() {
        let previous: u64 = kani::any();
        let generation: u64 = kani::any();
        let from_prior: bool = kani::any();
        let current: bool = kani::any();
        let position: (u64, u64) = kani::any();
        let fenced_at: (u64, u64) = kani::any();
        let (fenced, caught_up) = super::receipt_terms(
            previous, generation, from_prior, current, position, fenced_at,
        );
        assert_eq!(fenced, from_prior && generation > previous);
        let reached =
            position.0 > fenced_at.0 || position.0 == fenced_at.0 && position.1 >= fenced_at.1;
        assert_eq!(caught_up, current && reached);
        kani::cover!(fenced & caught_up & (generation == u64::MAX));
        kani::cover!(fenced & !caught_up & current);
    }

    #[kani::proof]
    fn receipt_terms__replayed_fence_never_fences() {
        let previous: u64 = kani::any();
        let generation: u64 = kani::any();
        kani::assume(generation <= previous);
        let position: (u64, u64) = kani::any();
        let (fenced, _) =
            super::receipt_terms(previous, generation, true, true, position, position);
        assert!(!fenced);
        kani::cover!(generation == previous && generation == u64::MAX);
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn node_accept_handoff__missing_entry() {
        let mut new = pair("b");
        let receipt = FenceReceipt {
            node: "a".into(),
            generation: kani::any(),
            position: (1, 1),
        };
        assert!(new.accept_handoff(&receipt).is_err());
        assert!(new.authority().is_none());
        assert!(new.log.is_empty());
        forget(new);
    }

    fn returning(generation: u64, after_generation: u64) -> (Node<u8>, Append<u8>, u8, u8) {
        let mut home = pair("a");
        let prefix = kani::any();
        home.propose(prefix).unwrap();
        home.state.commit = 1;
        home.propose(kani::any()).unwrap();
        home.restart();
        let value = kani::any();
        let append = Append {
            generation,
            leader: "b".into(),
            after: 1,
            after_generation,
            after_writer: "a".into(),
            entries: vec![Entry {
                generation,
                index: 2,
                writer: "b".into(),
                payload: Payload::Data(value),
            }],
            commit: kani::any(),
            committed: (1, 1),
            witness: None,
        };
        (home, append, prefix, value)
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn node_receive__returning_home() {
        let generation: u64 = kani::any();
        kani::assume(generation > 1);
        let (mut home, append, prefix, value) = returning(generation, 1);
        let commit = append.commit;
        let outcome = home.receive(append);
        kani::cover!(generation == u64::MAX && commit > 2);
        assert_eq!(home.log[0].payload, Payload::Data(prefix));
        assert_eq!(home.log.len(), 2);
        assert_eq!(outcome, Copied::Through(2));
        assert_eq!(home.log[1].payload, Payload::Data(value));
        assert_eq!(home.log[1].writer, "b");
        assert_eq!(home.commit(), commit.clamp(1, 2));
        assert_eq!(home.state.current, commit <= 2);
        home.restart();
        assert!(home.check_writable().is_err());
        assert_eq!(home.redirect(), "b");
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn node_receive__returning_home_rejected() {
        let generation: u64 = kani::any();
        let after_generation = kani::any();
        kani::assume(generation <= 1 || after_generation != 1);
        let (mut home, append, prefix, _) = returning(generation, after_generation);
        let outcome = home.receive(append);
        kani::cover!(generation > 1);
        kani::cover!(generation == 1);
        kani::cover!(generation == 0);
        assert_eq!(home.log[0].payload, Payload::Data(prefix));
        assert_eq!(home.log.len(), 2);
        assert_eq!(home.log[1].writer, "a");
        assert_eq!(home.commit(), 1);
        if generation > 1 {
            assert_eq!(outcome, Copied::Mismatch { commit: 1 });
            assert!(!home.state.current);
        } else if generation == 1 {
            assert_eq!(outcome, Copied::Rival);
            assert!(home.contested());
        } else {
            assert!(matches!(outcome, Copied::Stale { promised: 1, .. }));
        }
        home.restart();
        assert_eq!(home.check_writable().is_ok(), generation == 0);
        if generation > 1 {
            assert_eq!(home.redirect(), "b");
        }
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn append_batch__window_after_the_follower_index() {
        let log = [
            data(1, kani::any()),
            data(2, kani::any()),
            data(3, kani::any()),
        ];
        let len: usize = kani::any();
        kani::assume(len <= log.len());
        let log = &log[..len];
        let after: u64 = kani::any();
        let batch = super::append_batch(log, after);
        match batch {
            None => {
                kani::cover!(len == 3);
                assert!(after > len as u64);
            }
            Some(batch) => {
                kani::cover!(batch.is_empty());
                kani::cover!(batch.len() == 3);
                let start = usize::try_from(after).unwrap();
                assert!(start <= len);
                assert_eq!(batch.len(), len - start);
                assert!(std::ptr::eq(batch, &log[start..]));
            }
        }
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn node_append_for__witness_is_not_a_replica() {
        let mut node = witnessed("a");
        node.log = vec![data(1, kani::any())];
        let peer = if kani::any() { "w" } else { "x" };
        assert!(node.append_for(peer).is_none());
        assert_eq!(node.commit(), 0);
        forget(node);
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn node_append_for__data_sent_to_witness() {
        let mut node = witnessed("a");
        node.log = vec![data(1, kani::any())];
        let mut witness = witnessed("w");
        let mut append = node.append_for("b").unwrap();
        append.generation = kani::any();
        let reply = witness.on_append(append);
        assert_eq!(reply.outcome, Copied::Witnessed);
        assert!(witness.log.is_empty());
        assert_eq!(witness.commit(), 0);
        assert_eq!(node.commit(), 0);
        forget(witness);
        forget(node);
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn node_advance__current_term_barrier() {
        let mut node = pair("a");
        node.propose(kani::any()).unwrap();
        node.state.promised = 2;
        let matched = if kani::any() { 1 } else { 2 };
        node.push(Payload::Barrier);
        node.volatile.matched.insert("b".into(), matched);
        node.state.contested = kani::any();
        node.advance();
        assert_eq!(
            node.commit(),
            if !node.contested() && matched == 2 {
                2
            } else {
                0
            }
        );
        node.restart();
        node.advance();
        assert_eq!(
            node.commit(),
            if !node.contested() && matched == 2 {
                2
            } else {
                0
            }
        );
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn node_on_vote__competing_campaigns() {
        let mut home = triple("a");
        let mut b = triple("b");
        let floor: u64 = kani::any();
        kani::assume(floor < u64::MAX);
        let first = b.campaign(floor).unwrap();
        let second = VoteRequest {
            candidate: "c".into(),
            generation: first.generation,
            position: (0, 0),
            topology: Some(home.topology().clone()),
        };
        assert_eq!(b.on_vote(&second).ballot, Ballot::Refused);
        let first_vote = home.on_vote(&first);
        home.restart();
        let second_vote = home.on_vote(&second);
        kani::cover!(first_vote.ballot == Ballot::Granted && first.generation == u64::MAX);
        assert_eq!(first_vote.ballot, Ballot::Granted);
        assert_eq!(second_vote.ballot, Ballot::Refused);
        assert!(home.authority().is_none());
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn node_on_append_reply__stale() {
        let mut home = pair("a");
        let generation: u64 = kani::any();
        kani::assume(generation > 1);
        let reply = AppendReply {
            node: "b".into(),
            generation: kani::any(),
            outcome: Copied::Stale {
                promised: generation,
                leader: "b".into(),
            },
            phone_route: None,
        };
        let result = home.on_append_reply(&reply);
        kani::cover!(result == Err(Rejection::NotLeader));
        if reply.generation != 1 {
            assert!(result.is_ok());
            assert_eq!(home.authority(), Some(1));
            assert!(home.check_writable().is_ok());
        } else {
            assert_eq!(result, Err(Rejection::NotLeader));
            assert_eq!(home.generation(), generation);
            assert_eq!(home.redirect(), "b");
            home.restart();
            assert!(home.check_writable().is_err());
        }
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn node_on_append_reply__rival() {
        let mut home = pair("a");
        let reply = AppendReply {
            node: "b".into(),
            generation: kani::any(),
            outcome: Copied::Rival,
            phone_route: None,
        };
        let result = home.on_append_reply(&reply);
        home.restart();
        assert_eq!(result == Err(Rejection::Contested), reply.generation == 1);
        assert_eq!(home.check_writable().is_err(), reply.generation == 1);
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn node_appoint_witness__pending_membership() {
        let mut leader = pair("a");
        assert_eq!(leader.appoint_witness("w"), Ok(1));
        assert_eq!(leader.commit(), 0);
        assert!(leader.topology().witness.is_none());
        assert!(leader.appoint_witness("x").is_err());
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn node_appoint_witness__invalid_id() {
        let mut leader = pair("a");
        let id = match kani::any::<u8>() {
            0 => "",
            1 => "a",
            _ => "b",
        };
        assert!(leader.appoint_witness(id).is_err());
        assert!(leader.log.is_empty());
        assert!(leader.topology().witness.is_none());
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn node_campaign__pending_witness_after_restart() {
        let mut standby = pair("b");
        standby.log = vec![Entry {
            generation: 1,
            index: 1,
            writer: "a".into(),
            payload: Payload::Topology(Topology {
                data_voters: vec!["a".into(), "b".into()],
                witness: Some("w".into()),
            }),
        }];
        standby.restart();
        assert!(matches!(
            standby.campaign(kani::any()),
            Err(Rejection::Unreplicated)
        ));
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn node_advance__witness_activation() {
        let mut leader = pair("a");
        leader.appoint_witness("w").unwrap();
        let replicated: bool = kani::any();
        leader
            .volatile
            .matched
            .insert("b".into(), u64::from(replicated));
        leader.advance();
        assert_eq!(leader.commit(), u64::from(replicated));
        assert_eq!(
            leader.topology().witness.as_deref(),
            replicated.then_some("w")
        );
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn node_restart__discard_replication_credit() {
        let mut node = pair("a");
        let value = kani::any();
        node.propose(value).unwrap();
        node.volatile.matched.insert("b".into(), 1);
        node.volatile.next.insert("b".into(), 1);
        if kani::any() {
            node.advance();
        }
        let commit = node.commit();
        node.restart();
        assert!(!node.holds("b"));
        assert_eq!(node.position(), (1, 1));
        assert_eq!(node.log[0].payload, Payload::Data(value));
        node.advance();
        assert_eq!(node.commit(), commit);
        assert_eq!(node.release("b"), Err(Rejection::Unreplicated));
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn node_choose_self__fenced_rival() {
        let mut node = pair("a");
        node.observe_claim(1, "b");
        let own = kani::any();
        let generation = kani::any();
        let receipt = FenceReceipt {
            node: if own { "a" } else { "b" }.into(),
            generation,
            position: (0, 0),
        };
        let result = node.choose_self(&Fence::Receipt(receipt));
        kani::cover!(result.is_ok());
        if !own && generation > 1 {
            assert_eq!(result, Ok(generation));
            assert!(node.check_writable().is_ok());
            assert_eq!(node.position(), (generation, 1));
        } else {
            assert!(result.is_err());
            assert_eq!(node.check_writable(), Err(Rejection::Contested));
        }
    }

    #[kani::proof]
    #[kani::unwind(3)]
    #[kani::stub(super::Node::admit, witnessed_majority)]
    fn node_on_vote_reply__majority_data_voter() {
        let generation: u64 = kani::any();
        kani::assume(generation > 1);
        let mut node = candidate(generation);
        let reply = VoteReply {
            node: "a".into(),
            generation,
            ballot: Ballot::Granted,
        };
        assert!(node.on_vote_reply(&reply).unwrap());
        kani::cover!(node.authority() == Some(u64::MAX));
        assert_eq!(node.authority(), Some(generation));
        assert!(node.state.leading);
        assert_eq!(node.state.promised, generation);
        forget(node);
    }

    #[kani::proof]
    #[kani::unwind(3)]
    #[kani::stub(orbist_domain::recovery::admit_promotion, no_promotion)]
    fn node_on_vote_reply__replayed_grant_after_election() {
        let generation: u64 = kani::any();
        let mut node = candidate(generation);
        node.state.leading = true;
        let reply = VoteReply {
            node: if kani::any() { "a" } else { "w" }.into(),
            generation: kani::any(),
            ballot: Ballot::Granted,
        };
        kani::cover!(reply.generation == generation);
        assert!(!node.on_vote_reply(&reply).unwrap());
        assert!(node.state.leading);
        assert_eq!(node.state.promised, generation);
        assert_eq!(node.volatile.votes.len(), 1);
        forget(node);
    }

    #[kani::proof]
    #[kani::unwind(3)]
    #[kani::stub(orbist_domain::recovery::admit_promotion, no_promotion)]
    fn node_on_vote_reply__minority_wrong_epoch_or_denial() {
        let mut node = candidate(2);
        let mut reply = VoteReply {
            node: "w".into(),
            generation: 2,
            ballot: Ballot::Refused,
        };
        assert!(!node.on_vote_reply(&reply).unwrap());
        reply.generation = kani::any();
        kani::assume(reply.generation != 2);
        reply.ballot = Ballot::Granted;
        kani::cover!(reply.generation < 2);
        kani::cover!(reply.generation > 2);
        assert!(!node.on_vote_reply(&reply).unwrap());
        assert!(node.authority().is_none());
        forget(node);
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn node_on_append_reply__copy_progress_stale() {
        let mut node = witnessed("a");
        node.log = vec![data(1, kani::any())];
        let generation = kani::any();
        kani::assume(generation != 1);
        let reply = AppendReply {
            node: "b".into(),
            generation,
            outcome: Copied::Through(1),
            phone_route: None,
        };
        node.on_append_reply(&reply).unwrap();
        kani::cover!(generation == 0);
        assert_eq!(node.matched("b"), 0);
        assert_eq!(node.commit(), 0);
        forget(node);
    }
}
