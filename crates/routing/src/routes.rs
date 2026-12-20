#[cfg_attr(kani, derive(kani::Arbitrary))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Implementation,
    Review,
}

#[cfg_attr(kani, derive(kani::Arbitrary))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Low,
    Medium,
    High,
}

#[cfg_attr(kani, derive(kani::Arbitrary))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Plan,
    Build,
    Verify,
}

#[cfg_attr(kani, derive(kani::Arbitrary))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Active,
    Preview,
    Upstream,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Route<'a> {
    pub model: &'a str,
    pub account: &'a str,
}

#[derive(Debug, Clone)]
pub struct Rule<'a> {
    pub kind: Kind,
    pub level: Option<Level>,
    pub stage: Option<Stage>,
    pub pool: Vec<Route<'a>>,
}

#[derive(Debug, Clone)]
pub struct Table<'a> {
    pub rules: Vec<Rule<'a>>,
    pub decision: Route<'a>,
}

#[derive(Debug, Clone, Copy)]
pub struct Job<'a> {
    pub kind: Kind,
    pub level: Level,
    pub stage: Stage,
    pub author: Option<&'a str>,
}

#[cfg_attr(kani, derive(kani::Arbitrary))]
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Rotation {
    turns: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Outcome<'a> {
    pub executes: Route<'a>,
    pub comparison: Option<Route<'a>>,
}

#[must_use]
pub fn preview<'a>(table: &Table<'a>, rotation: &Rotation, job: &Job<'_>) -> Option<Route<'a>> {
    let rule = table.rules.iter().find(|rule| {
        rule.kind == job.kind
            && rule.level.is_none_or(|level| level == job.level)
            && rule.stage.is_none_or(|stage| stage == job.stage)
    })?;
    let independent =
        |route: &&Route<'_>| job.kind != Kind::Review || job.author != Some(route.model);
    let pool: Vec<_> = rule.pool.iter().filter(independent).collect();
    let turn = rotation.turns.checked_rem(pool.len())?;
    pool.get(turn).map(|route| **route)
}

#[must_use]
pub fn execute<'a>(
    table: &Table<'a>,
    rotation: &mut Rotation,
    job: &Job<'_>,
    mode: Mode,
    upstream: Route<'a>,
) -> Option<Outcome<'a>> {
    orbist_trace::skip!("In-memory route selection without provider dispatch");
    let outcome = match mode {
        Mode::Upstream => Outcome {
            executes: upstream,
            comparison: None,
        },
        Mode::Preview => Outcome {
            executes: upstream,
            comparison: preview(table, rotation, job),
        },
        Mode::Active => {
            let executes = preview(table, rotation, job)?;
            rotation.turns = rotation.turns.wrapping_add(1);
            Outcome {
                executes,
                comparison: None,
            }
        }
    };
    Some(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotation_wraps_instead_of_overflowing() {
        let route = Route {
            model: "m",
            account: "a",
        };
        let table = Table {
            rules: vec![Rule {
                kind: Kind::Implementation,
                level: None,
                stage: None,
                pool: vec![route],
            }],
            decision: route,
        };
        let job = Job {
            kind: Kind::Implementation,
            level: Level::Low,
            stage: Stage::Plan,
            author: None,
        };
        let mut rotation = Rotation { turns: usize::MAX };
        assert!(execute(&table, &mut rotation, &job, Mode::Active, route).is_some());
        assert_eq!(rotation.turns, 0);
    }
}

#[cfg(kani)]
mod proofs {
    #![allow(non_snake_case)]

    use super::*;

    fn table(kind: Kind, level: Option<Level>, stage: Option<Stage>) -> Table<'static> {
        let a = Route {
            model: "m1",
            account: "a",
        };
        let b = Route {
            model: "m2",
            account: "b",
        };
        Table {
            rules: vec![Rule {
                kind,
                level,
                stage,
                pool: vec![a, b],
            }],
            decision: a,
        }
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn preview__rotates_through_the_pool_and_never_panics() {
        let t = table(Kind::Implementation, None, None);
        let turns: usize = kani::any();
        let job = Job {
            kind: Kind::Implementation,
            level: kani::any(),
            stage: kani::any(),
            author: None,
        };
        let got = super::preview(&t, &Rotation { turns }, &job).unwrap();
        assert_eq!(got, t.rules[0].pool[turns % 2]);
        std::mem::forget(t);
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn preview__a_review_is_never_routed_to_the_authors_model() {
        let t = table(Kind::Review, None, None);
        let turns: usize = kani::any();
        let author = if kani::any() { "m1" } else { "m2" };
        let job = Job {
            kind: Kind::Review,
            level: kani::any(),
            stage: kani::any(),
            author: Some(author),
        };
        let got = super::preview(&t, &Rotation { turns }, &job).unwrap();
        assert!(got.model != author);
        kani::cover!(author == "m1");
        std::mem::forget(t);
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn preview__no_independent_route_or_matching_rule_means_no_route() {
        let t = table(Kind::Review, Some(Level::High), Some(Stage::Build));
        let turns: usize = kani::any();
        let level: Level = kani::any();
        let stage: Stage = kani::any();
        let job = Job {
            kind: Kind::Review,
            level,
            stage,
            author: None,
        };
        let matches = level == Level::High && stage == Stage::Build;
        assert_eq!(
            super::preview(&t, &Rotation { turns }, &job).is_some(),
            matches
        );
        let implementation = Job {
            kind: Kind::Implementation,
            ..job
        };
        assert!(super::preview(&t, &Rotation { turns }, &implementation).is_none());
        let empty = Table {
            rules: Vec::new(),
            decision: t.decision,
        };
        assert!(super::preview(&empty, &Rotation { turns }, &job).is_none());
        let drained = Table {
            rules: vec![Rule {
                kind: Kind::Implementation,
                level: None,
                stage: None,
                pool: Vec::new(),
            }],
            decision: t.decision,
        };
        assert!(super::preview(&drained, &Rotation { turns }, &implementation).is_none());
        std::mem::forget(t);
        std::mem::forget(drained);
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn execute__upstream_and_preview_run_upstream_and_never_advance() {
        let t = table(Kind::Implementation, None, None);
        let turns: usize = kani::any();
        let mut rotation = Rotation { turns };
        let job = Job {
            kind: Kind::Implementation,
            level: kani::any(),
            stage: kani::any(),
            author: None,
        };
        let upstream = Route {
            model: "up",
            account: "u",
        };
        let up = super::execute(&t, &mut rotation, &job, Mode::Upstream, upstream).unwrap();
        assert_eq!(up.executes, upstream);
        assert_eq!(up.comparison, None);
        let pv = super::execute(&t, &mut rotation, &job, Mode::Preview, upstream).unwrap();
        assert_eq!(pv.executes, upstream);
        assert_eq!(pv.comparison, super::preview(&t, &Rotation { turns }, &job));
        assert_eq!(rotation.turns, turns);
        std::mem::forget(t);
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn execute__active_runs_the_previewed_route_and_advances_once() {
        let t = table(Kind::Implementation, None, None);
        let turns: usize = kani::any();
        kani::assume(turns < usize::MAX);
        kani::cover!(true);
        let mut rotation = Rotation { turns };
        let job = Job {
            kind: Kind::Implementation,
            level: kani::any(),
            stage: kani::any(),
            author: None,
        };
        let upstream = Route {
            model: "up",
            account: "u",
        };
        let expected = super::preview(&t, &rotation, &job).unwrap();
        let got = super::execute(&t, &mut rotation, &job, Mode::Active, upstream).unwrap();
        assert_eq!(got.executes, expected);
        assert_eq!(got.comparison, None);
        assert_eq!(rotation.turns, turns + 1);
        std::mem::forget(t);
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn execute__active_without_a_route_does_not_advance() {
        let t = Table {
            rules: Vec::new(),
            decision: Route {
                model: "m",
                account: "a",
            },
        };
        let turns: usize = kani::any();
        let mut rotation = Rotation { turns };
        let job = Job {
            kind: kani::any(),
            level: kani::any(),
            stage: kani::any(),
            author: None,
        };
        let got = super::execute(&t, &mut rotation, &job, Mode::Active, t.decision);
        assert!(got.is_none());
        assert_eq!(rotation.turns, turns);
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn execute__rotation_never_overflows_at_the_largest_turn_count() {
        let t = table(Kind::Implementation, None, None);
        let mut rotation = Rotation { turns: usize::MAX };
        let job = Job {
            kind: Kind::Implementation,
            level: kani::any(),
            stage: kani::any(),
            author: None,
        };
        let got = super::execute(&t, &mut rotation, &job, Mode::Active, t.decision);
        assert!(got.is_some());
        assert_eq!(rotation.turns, 0);
        std::mem::forget(t);
    }
}
