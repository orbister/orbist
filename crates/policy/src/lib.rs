mod operation;

pub use operation::{Grant, Lifetime, Operation, Outdated, Review, decide};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Capability<'a> {
    Tool(&'a str),
    Skill(&'a str),
    Mcp(&'a str),
}

#[cfg_attr(kani, derive(kani::Arbitrary))]
#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    Eq,
    Ord,
    PartialEq,
    PartialOrd,
    serde::Serialize,
    serde::Deserialize,
)]
pub enum Permission {
    Allow,
    #[default]
    Ask,
    Deny,
}

#[cfg_attr(kani, derive(kani::Arbitrary))]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExecutionTrust {
    Local,
    TrustedRemote,
    UntrustedRemote,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Rule<'a> {
    pub capability: Capability<'a>,
    pub permission: Permission,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Policy<'a> {
    pub machine: &'a [Rule<'a>],
    pub project: &'a [Rule<'a>],
    pub agent: &'a [Rule<'a>],
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Ceilings<'a> {
    pub managed: &'a [Rule<'a>],
    pub platform: &'a [Rule<'a>],
    pub harness: &'a [Rule<'a>],
}

impl Ceilings<'_> {
    #[must_use]
    pub fn limit(&self, capability: Capability<'_>) -> Permission {
        [self.managed, self.platform, self.harness]
            .into_iter()
            .flatten()
            .filter(|rule| rule.capability == capability)
            .map(|rule| rule.permission)
            .max()
            .unwrap_or(Permission::Allow)
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Preferences {
    pub task: Option<Permission>,
    pub project: Option<Permission>,
    pub device: Option<Permission>,
}

impl Preferences {
    #[must_use]
    pub fn within(&self, limits: impl IntoIterator<Item = Permission>) -> Permission {
        let chosen = self
            .task
            .or(self.project)
            .or(self.device)
            .unwrap_or_default();
        limits.into_iter().fold(chosen, Permission::max)
    }
}

impl Policy<'_> {
    #[must_use]
    pub fn resolve_within(
        &self,
        capability: Capability<'_>,
        trust: ExecutionTrust,
        ceilings: &Ceilings<'_>,
    ) -> Permission {
        self.resolve(capability, trust)
            .max(ceilings.limit(capability))
    }

    #[must_use]
    pub fn resolve(&self, capability: Capability<'_>, trust: ExecutionTrust) -> Permission {
        let trust_limit = match trust {
            ExecutionTrust::Local | ExecutionTrust::TrustedRemote => Permission::Allow,
            ExecutionTrust::UntrustedRemote => Permission::Ask,
        };

        [self.machine, self.project, self.agent]
            .into_iter()
            .map(|rules| {
                rules
                    .iter()
                    .filter(|rule| rule.capability == capability)
                    .map(|rule| rule.permission)
                    .max()
                    .unwrap_or(Permission::Ask)
            })
            .fold(trust_limit, Permission::max)
    }
}

#[cfg(test)]
mod tests {
    use super::{Capability, ExecutionTrust, Permission, Policy, Rule};
    use ExecutionTrust::{Local, TrustedRemote, UntrustedRemote};
    use Permission::{Allow, Ask, Deny};

    #[test]
    fn precedence_matrix() {
        let capability = Capability::Tool("shell");
        let settings = [None, Some(Allow), Some(Ask), Some(Deny)];
        let rules = |permission: Option<Permission>| {
            permission.map(|permission| Rule {
                capability,
                permission,
            })
        };

        for machine in settings {
            for project in settings {
                for agent in settings {
                    let decisions = [machine, project, agent];
                    let [machine_rule, project_rule, agent_rule] = decisions.map(rules);
                    let policy = Policy {
                        machine: machine_rule.as_slice(),
                        project: project_rule.as_slice(),
                        agent: agent_rule.as_slice(),
                    };

                    for trust in [Local, TrustedRemote, UntrustedRemote] {
                        let expected = if decisions.contains(&Some(Deny)) {
                            Deny
                        } else if decisions == [Some(Allow); 3] && trust != UntrustedRemote {
                            Allow
                        } else {
                            Ask
                        };
                        assert_eq!(
                            policy.resolve(capability, trust),
                            expected,
                            "{decisions:?} on {trust:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn matches_kind_and_name_exactly() {
        let rules = [
            Rule {
                capability: Capability::Tool("search"),
                permission: Allow,
            },
            Rule {
                capability: Capability::Skill("search"),
                permission: Ask,
            },
            Rule {
                capability: Capability::Mcp("search"),
                permission: Deny,
            },
        ];
        let policy = Policy {
            machine: &rules,
            project: &rules,
            agent: &rules,
        };

        assert_eq!(policy.resolve(Capability::Tool("search"), Local), Allow);
        assert_eq!(policy.resolve(Capability::Skill("search"), Local), Ask);
        assert_eq!(policy.resolve(Capability::Mcp("search"), Local), Deny);
        assert_eq!(policy.resolve(Capability::Tool("Search"), Local), Ask);
    }

    #[test]
    fn duplicate_rules_cannot_weaken_a_scope() {
        let capability = Capability::Skill("review");
        let rules = [Deny, Allow].map(|permission| Rule {
            capability,
            permission,
        });
        let policy = Policy {
            machine: &rules[1..],
            project: &rules,
            agent: &rules[1..],
        };

        assert_eq!(policy.resolve(capability, Local), Deny);
    }
}

#[cfg(kani)]
mod proofs {
    #![allow(non_snake_case)]

    use super::*;

    fn cap_of(i: u8) -> Capability<'static> {
        match i % 3 {
            0 => Capability::Tool("a"),
            1 => Capability::Skill("a"),
            _ => Capability::Tool("b"),
        }
    }

    fn rule_pair(c0: u8, p0: Permission, c1: u8, p1: Permission) -> [Rule<'static>; 2] {
        [
            Rule {
                capability: cap_of(c0),
                permission: p0,
            },
            Rule {
                capability: cap_of(c1),
                permission: p1,
            },
        ]
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn ceilings_limit__deny_at_any_level_wins() {
        let cap = cap_of(kani::any());
        let a = rule_pair(kani::any(), kani::any(), kani::any(), kani::any());
        let b = rule_pair(kani::any(), kani::any(), kani::any(), kani::any());
        let c = rule_pair(kani::any(), kani::any(), kani::any(), kani::any());
        let ceilings = Ceilings {
            managed: &a,
            platform: &b,
            harness: &c,
        };
        let level: usize = kani::any();
        let idx: usize = kani::any();
        kani::assume(level < 3 && idx < 2);
        let all = [&a, &b, &c];
        let rule = all[level][idx];
        kani::assume(rule.capability == cap && rule.permission == Permission::Deny);
        kani::cover!(true);
        assert_eq!(ceilings.limit(cap), Permission::Deny);
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn ceilings_limit__never_below_a_matching_rule() {
        let cap = cap_of(kani::any());
        let a = rule_pair(kani::any(), kani::any(), kani::any(), kani::any());
        let b = rule_pair(kani::any(), kani::any(), kani::any(), kani::any());
        let c = rule_pair(kani::any(), kani::any(), kani::any(), kani::any());
        let ceilings = Ceilings {
            managed: &a,
            platform: &b,
            harness: &c,
        };
        let limit = ceilings.limit(cap);
        for rules in [&a, &b, &c] {
            for rule in rules {
                if rule.capability == cap {
                    assert!(limit >= rule.permission);
                }
            }
        }
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn ceilings_limit__no_matching_rule_is_allow() {
        let a = rule_pair(1, kani::any(), 1, kani::any());
        let b = rule_pair(2, kani::any(), 2, kani::any());
        let ceilings = Ceilings {
            managed: &a,
            platform: &b,
            harness: &[],
        };
        assert_eq!(ceilings.limit(Capability::Tool("a")), Permission::Allow);
        assert_eq!(
            Ceilings::default().limit(cap_of(kani::any())),
            Permission::Allow
        );
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn preferences_within__limits_are_never_loosened() {
        let prefs = Preferences {
            task: kani::any(),
            project: kani::any(),
            device: kani::any(),
        };
        let l0: Permission = kani::any();
        let l1: Permission = kani::any();
        let result = prefs.within([l0, l1]);
        assert!(result >= l0);
        assert!(result >= l1);
        assert!(prefs.within([]) <= result);
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn preferences_within__task_beats_project_beats_device() {
        let task: Permission = kani::any();
        let project: Permission = kani::any();
        let device: Permission = kani::any();
        let all = Preferences {
            task: Some(task),
            project: Some(project),
            device: Some(device),
        };
        assert_eq!(all.within([]), task);
        let rest = Preferences {
            task: None,
            project: Some(project),
            device: Some(device),
        };
        assert_eq!(rest.within([]), project);
        let only_device = Preferences {
            task: None,
            project: None,
            device: Some(device),
        };
        assert_eq!(only_device.within([]), device);
        assert_eq!(Preferences::default().within([]), Permission::Ask);
        let deny: Permission = kani::any();
        assert_eq!(all.within([Permission::Allow]), task);
        assert_eq!(
            Preferences::default().within([Permission::Deny, deny]),
            Permission::Deny
        );
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn policy_resolve__deny_at_any_level_wins() {
        let cap = cap_of(kani::any());
        let trust: ExecutionTrust = kani::any();
        let m = rule_pair(kani::any(), kani::any(), kani::any(), kani::any());
        let p = rule_pair(kani::any(), kani::any(), kani::any(), kani::any());
        let g = rule_pair(kani::any(), kani::any(), kani::any(), kani::any());
        let policy = Policy {
            machine: &m,
            project: &p,
            agent: &g,
        };
        let level: usize = kani::any();
        let idx: usize = kani::any();
        kani::assume(level < 3 && idx < 2);
        let all = [&m, &p, &g];
        let rule = all[level][idx];
        kani::assume(rule.capability == cap && rule.permission == Permission::Deny);
        kani::cover!(true);
        assert_eq!(policy.resolve(cap, trust), Permission::Deny);
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn policy_resolve__allow_needs_trust_and_every_level() {
        let cap = cap_of(kani::any());
        let trust: ExecutionTrust = kani::any();
        let m = rule_pair(kani::any(), kani::any(), kani::any(), kani::any());
        let p = rule_pair(kani::any(), kani::any(), kani::any(), kani::any());
        let g = rule_pair(kani::any(), kani::any(), kani::any(), kani::any());
        let policy = Policy {
            machine: &m,
            project: &p,
            agent: &g,
        };
        let result = policy.resolve(cap, trust);
        if result == Permission::Allow {
            assert!(trust != ExecutionTrust::UntrustedRemote);
            for rules in [&m, &p, &g] {
                let has_allow = rules
                    .iter()
                    .any(|r| r.capability == cap && r.permission == Permission::Allow);
                assert!(has_allow);
            }
        }
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn policy_resolve__unconfigured_is_ask_and_local_allow_is_allow() {
        let cap = cap_of(kani::any());
        let trust: ExecutionTrust = kani::any();
        assert_eq!(Policy::default().resolve(cap, trust), Permission::Ask);
        let allow = [Rule {
            capability: cap,
            permission: Permission::Allow,
        }];
        let policy = Policy {
            machine: &allow,
            project: &allow,
            agent: &allow,
        };
        let expected = if trust == ExecutionTrust::UntrustedRemote {
            Permission::Ask
        } else {
            Permission::Allow
        };
        assert_eq!(policy.resolve(cap, trust), expected);
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn policy_resolve_within__ceiling_is_a_floor() {
        let cap = cap_of(kani::any());
        let trust: ExecutionTrust = kani::any();
        let c = [Rule {
            capability: cap_of(kani::any()),
            permission: kani::any(),
        }];
        let ceilings = Ceilings {
            managed: &c,
            platform: &[],
            harness: &[],
        };
        let result = Policy::default().resolve_within(cap, trust, &ceilings);
        let limit = ceilings.limit(cap);
        assert!(result >= limit);
        assert!(result >= Permission::Ask);
        if limit == Permission::Deny {
            assert_eq!(result, Permission::Deny);
            kani::cover!(true);
        }
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn policy_resolve_within__without_ceilings_is_the_policy_alone() {
        let cap = cap_of(kani::any());
        let trust: ExecutionTrust = kani::any();
        let m = [Rule {
            capability: cap_of(kani::any()),
            permission: kani::any(),
        }];
        let policy = Policy {
            machine: &m,
            project: &[],
            agent: &[],
        };
        let result = policy.resolve_within(cap, trust, &Ceilings::default());
        assert_eq!(result, policy.resolve(cap, trust));
        kani::cover!(result == Permission::Deny);
    }
}
