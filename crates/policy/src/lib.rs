pub mod desktop;
mod git;
mod operation;
pub mod pairing;
pub mod spending;

pub use git::{GitEffect, GitLoss, GitRefusal, admit_git, classify_git};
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

fn strictest(rules: &[Rule<'_>], capability: Capability<'_>, fallback: Permission) -> Permission {
    orbist_trace::skip!("Pure lookup over private capability rules");
    let mut matched: Option<Permission> = None;
    for rule in rules {
        if rule.capability == capability {
            matched = Some(matched.unwrap_or(Permission::Allow).max(rule.permission));
        }
    }
    matched.unwrap_or(fallback)
}

impl Ceilings<'_> {
    #[must_use]
    pub fn limit(&self, capability: Capability<'_>) -> Permission {
        orbist_trace::skip!("Pure combination of capability ceilings");
        strictest(self.managed, capability, Permission::Allow)
            .max(strictest(self.platform, capability, Permission::Allow))
            .max(strictest(self.harness, capability, Permission::Allow))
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
        orbist_trace::skip!("Pure policy evaluation before the effect gate");
        let trust_limit = match trust {
            ExecutionTrust::Local | ExecutionTrust::TrustedRemote => Permission::Allow,
            ExecutionTrust::UntrustedRemote => Permission::Ask,
        };

        trust_limit
            .max(strictest(self.machine, capability, Permission::Ask))
            .max(strictest(self.project, capability, Permission::Ask))
            .max(strictest(self.agent, capability, Permission::Ask))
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
        let name = if i & 1 == 0 { "a" } else { "b" };
        match (i >> 1) % 3 {
            0 => Capability::Tool(name),
            1 => Capability::Skill(name),
            _ => Capability::Mcp(name),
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

    fn pair() -> [Rule<'static>; 2] {
        rule_pair(kani::any(), kani::any(), kani::any(), kani::any())
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn strictest__matches_kind_and_name_and_resolves_duplicates() {
        use Permission::*;
        let target = kani::any::<u8>() % 6;
        let a = kani::any::<u8>() % 6;
        let b = kani::any::<u8>() % 6;
        let fallback = kani::any();
        let rules = rule_pair(a, kani::any(), b, kani::any());
        let result = super::strictest(&rules, cap_of(target), fallback);
        let expected = match (a == target, b == target) {
            (false, false) => fallback,
            (true, false) => rules[0].permission,
            (false, true) => rules[1].permission,
            (true, true) => match (rules[0].permission, rules[1].permission) {
                (Deny, _) | (_, Deny) => Deny,
                (Ask, _) | (_, Ask) => Ask,
                _ => Allow,
            },
        };
        assert_eq!(result, expected);
        kani::cover!(a == target && b == target && rules[0].permission != rules[1].permission);
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn ceilings_limit__strictest_matching_rule_wins() {
        use Permission::*;
        let cap = cap_of(kani::any());
        let [a, b, c] = [pair(), pair(), pair()];
        let ceilings = Ceilings {
            managed: &a,
            platform: &b,
            harness: &c,
        };
        let limit = ceilings.limit(cap);
        let mut deny = false;
        let mut ask = false;
        for rules in [a, b, c] {
            for rule in rules {
                if rule.capability == cap {
                    assert!(limit >= rule.permission);
                    deny |= rule.permission == Deny;
                    ask |= rule.permission == Ask;
                }
            }
        }
        assert_eq!(
            limit,
            if deny {
                Deny
            } else if ask {
                Ask
            } else {
                Allow
            }
        );
        kani::cover!(limit == Deny);
        kani::cover!(limit == Allow);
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
        let chosen = prefs.within([]);
        assert!(chosen <= result);
        assert!(result == chosen || result == l0 || result == l1);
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
    fn policy_resolve__strictest_rule_and_trust_win() {
        use Permission::*;
        let cap = cap_of(kani::any());
        let trust = kani::any();
        let [m, p, g] = [pair(), pair(), pair()];
        let policy = Policy {
            machine: &m,
            project: &p,
            agent: &g,
        };
        let result = policy.resolve(cap, trust);
        let mut deny = false;
        let mut allow = trust != ExecutionTrust::UntrustedRemote;
        for rules in [m, p, g] {
            let mut has_allow = false;
            for rule in rules {
                if rule.capability == cap {
                    deny |= rule.permission == Deny;
                    allow &= rule.permission != Ask;
                    has_allow |= rule.permission == Allow;
                }
            }
            allow &= has_allow;
        }
        assert_eq!(
            result,
            if deny {
                Deny
            } else if allow {
                Allow
            } else {
                Ask
            }
        );
        kani::cover!(result == Allow);
        kani::cover!(result == Deny);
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

    #[kani::proof]
    #[kani::unwind(4)]
    fn policy_resolve_within__configured_allow_respects_all_ceilings_and_trust() {
        use Permission::*;
        let cap = cap_of(kani::any());
        let trust = kani::any();
        let allow = [Rule {
            capability: cap,
            permission: Allow,
        }];
        let policy = Policy {
            machine: &allow,
            project: &allow,
            agent: &allow,
        };
        let [a, b, c] = [pair(), pair(), pair()];
        let ceilings = Ceilings {
            managed: &a,
            platform: &b,
            harness: &c,
        };
        let result = policy.resolve_within(cap, trust, &ceilings);
        let limit = ceilings.limit(cap);
        if trust == ExecutionTrust::UntrustedRemote && limit == Allow {
            assert_eq!(result, Ask);
            kani::cover!(true);
        } else {
            assert_eq!(result, limit);
        }
        kani::cover!(result == Allow);
        kani::cover!(result == Deny);
    }
}
