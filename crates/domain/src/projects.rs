use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ProjectId(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RepositoryId(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NavigationTarget {
    Global,
    Project(ProjectId),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ConversationId(pub String);

impl NavigationTarget {
    #[must_use]
    pub fn conversation(self) -> ConversationId {
        orbist_trace::skip!(
            "Pure stable conversation key, without reading or logging project content"
        );
        ConversationId(match self {
            Self::Global => "global".to_owned(),
            Self::Project(project) => ["project/", &project.0.to_string()].concat(),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotificationTarget(pub NavigationTarget);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitRepository {
    pub id: RepositoryId,
    pub folder: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Project {
    pub id: ProjectId,
    pub folder: PathBuf,
    pub repositories: Vec<GitRepository>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavigationError {
    DuplicateProject(ProjectId),
    DuplicateRepository {
        project: ProjectId,
        repository: RepositoryId,
    },
    UnknownProject(ProjectId),
    InvalidMruPosition(usize),
    UnknownRepository {
        project: ProjectId,
        repository: RepositoryId,
    },
}

#[derive(Debug)]
pub struct ProjectNavigation {
    projects: BTreeMap<ProjectId, Project>,
    most_recent_first: Vec<NavigationTarget>,
    active: NavigationTarget,
}

impl Default for ProjectNavigation {
    fn default() -> Self {
        Self::new()
    }
}

impl ProjectNavigation {
    #[must_use]
    pub fn new() -> Self {
        orbist_trace::skip!("Initial tab state before any project has been opened");
        Self {
            projects: BTreeMap::new(),
            most_recent_first: vec![NavigationTarget::Global],
            active: NavigationTarget::Global,
        }
    }

    #[allow(clippy::missing_errors_doc)]
    pub fn add_project(
        &mut self,
        id: ProjectId,
        folder: impl Into<PathBuf>,
        repositories: Vec<GitRepository>,
    ) -> Result<(), NavigationError> {
        orbist_trace::skip!("Builds local tab state from registered folders without logging paths");
        self.validate_project(id, &repositories)?;
        self.projects.insert(
            id,
            Project {
                id,
                folder: folder.into(),
                repositories,
            },
        );
        self.most_recent_first.push(NavigationTarget::Project(id));
        Ok(())
    }

    fn validate_project(
        &self,
        id: ProjectId,
        repositories: &[GitRepository],
    ) -> Result<(), NavigationError> {
        orbist_trace::skip!("Checks duplicate identifiers before modifying tab or project state");
        if self.projects.contains_key(&id) {
            return Err(NavigationError::DuplicateProject(id));
        }
        let duplicate = repositories.iter().enumerate().find(|(at, repository)| {
            repositories[..*at]
                .iter()
                .any(|seen| seen.id == repository.id)
        });
        match duplicate {
            Some((_, repository)) => Err(NavigationError::DuplicateRepository {
                project: id,
                repository: repository.id,
            }),
            None => Ok(()),
        }
    }

    #[allow(clippy::missing_errors_doc)]
    pub fn project(&self, id: ProjectId) -> Result<&Project, NavigationError> {
        self.projects
            .get(&id)
            .ok_or(NavigationError::UnknownProject(id))
    }

    #[must_use]
    pub fn active(&self) -> NavigationTarget {
        self.active
    }

    #[must_use]
    pub fn pinned_tab(&self) -> NavigationTarget {
        NavigationTarget::Global
    }

    #[must_use]
    pub fn mru(&self) -> &[NavigationTarget] {
        &self.most_recent_first
    }

    #[allow(clippy::missing_errors_doc)]
    pub fn switch_to(&mut self, target: NavigationTarget) -> Result<(), NavigationError> {
        self.validate_target(target)?;
        self.activate(target);
        Ok(())
    }

    #[allow(clippy::missing_errors_doc)]
    pub fn switch_to_mru(&mut self, rank: usize) -> Result<(), NavigationError> {
        let target = *self
            .most_recent_first
            .get(rank)
            .ok_or(NavigationError::InvalidMruPosition(rank))?;
        self.activate(target);
        Ok(())
    }

    #[allow(clippy::missing_errors_doc)]
    pub fn notification_target(
        &self,
        target: NotificationTarget,
    ) -> Result<NavigationTarget, NavigationError> {
        self.validate_target(target.0)?;
        Ok(target.0)
    }

    #[allow(clippy::missing_errors_doc)]
    pub fn git_enabled(&self, project: ProjectId) -> Result<bool, NavigationError> {
        Ok(!self.project(project)?.repositories.is_empty())
    }

    #[allow(clippy::missing_errors_doc)]
    pub fn repository_folder(
        &self,
        project: ProjectId,
        repository: RepositoryId,
    ) -> Result<&Path, NavigationError> {
        let project_data = self.project(project)?;
        project_data
            .repositories
            .iter()
            .find(|repo| repo.id == repository)
            .map(|repo| repo.folder.as_path())
            .ok_or(NavigationError::UnknownRepository {
                project,
                repository,
            })
    }

    fn validate_target(&self, target: NavigationTarget) -> Result<(), NavigationError> {
        if let NavigationTarget::Project(id) = target {
            self.project(id)?;
        }
        Ok(())
    }

    fn activate(&mut self, target: NavigationTarget) {
        self.active = target;
        self.most_recent_first.retain(|entry| *entry != target);
        self.most_recent_first.insert(0, target);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_project_reports_the_first_repeated_repository_like_an_ordered_set() {
        let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
        for _ in 0..3000 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let len = usize::try_from(seed % 12).unwrap();
            let repositories: Vec<GitRepository> = (0..len)
                .map(|at| GitRepository {
                    id: RepositoryId((seed >> (at * 5)) % 9),
                    folder: PathBuf::new(),
                })
                .collect();
            let project = ProjectId(seed % 4);
            let mut earlier = std::collections::BTreeSet::new();
            let reference = repositories
                .iter()
                .find(|repository| !earlier.insert(repository.id))
                .map_or(Ok(()), |repository| {
                    Err(NavigationError::DuplicateRepository {
                        project,
                        repository: repository.id,
                    })
                });
            assert_eq!(
                ProjectNavigation::new().validate_project(project, &repositories),
                reference
            );
        }
    }

    #[test]
    fn exhausted_selection_cannot_reuse_a_git_target() {
        let stored = GitSelection {
            repository: Some(7),
            revision: u64::MAX - 1,
        };
        let final_selection = stored.select(RepositoryId(7)).unwrap();
        assert_ne!(
            stored.target(ProjectId(3)),
            final_selection.target(ProjectId(3))
        );
        assert_eq!(final_selection.select(RepositoryId(8)), None);
        assert_eq!(final_selection.clear(), None);
        let cleared = stored.clear().unwrap();
        assert!(cleared.target(ProjectId(3)).is_none());
        assert_eq!(cleared.select(RepositoryId(7)), None);
    }

    #[test]
    fn project_contexts_are_independent_and_switch_in_mru_order() {
        let mut navigation = ProjectNavigation::new();
        let first = ProjectId(10);
        let second = ProjectId(20);
        navigation
            .add_project(first, "/work/first", Vec::new())
            .unwrap();
        navigation
            .add_project(second, "/work/second", Vec::new())
            .unwrap();

        navigation
            .switch_to(NavigationTarget::Project(first))
            .unwrap();
        navigation
            .switch_to(NavigationTarget::Project(second))
            .unwrap();

        assert_eq!(navigation.active(), NavigationTarget::Project(second));
        assert_eq!(navigation.pinned_tab(), NavigationTarget::Global);
        assert_eq!(
            navigation
                .notification_target(NotificationTarget(NavigationTarget::Global))
                .unwrap(),
            NavigationTarget::Global
        );
        assert_eq!(
            navigation.mru(),
            &[
                NavigationTarget::Project(second),
                NavigationTarget::Project(first),
                NavigationTarget::Global,
            ]
        );
        navigation.switch_to_mru(1).unwrap();
        assert_eq!(navigation.active(), NavigationTarget::Project(first));
        assert_eq!(
            navigation.project(first).unwrap().folder,
            Path::new("/work/first")
        );
        assert_eq!(
            navigation.project(second).unwrap().folder,
            Path::new("/work/second")
        );
    }

    #[test]
    fn repo_free_folder_disables_git_and_invalid_targets_are_typed() {
        let mut navigation = ProjectNavigation::new();
        let repo_free = ProjectId(7);
        navigation
            .add_project(repo_free, "/work/plain-folder", Vec::new())
            .unwrap();

        assert!(!navigation.git_enabled(repo_free).unwrap());
        assert_eq!(
            navigation.repository_folder(repo_free, RepositoryId(1)),
            Err(NavigationError::UnknownRepository {
                project: repo_free,
                repository: RepositoryId(1),
            })
        );
        assert_eq!(
            navigation
                .notification_target(NotificationTarget(NavigationTarget::Project(ProjectId(99)))),
            Err(NavigationError::UnknownProject(ProjectId(99)))
        );
        assert_eq!(
            navigation.switch_to(NavigationTarget::Project(ProjectId(99))),
            Err(NavigationError::UnknownProject(ProjectId(99)))
        );
    }

    #[test]
    fn repository_target_is_explicit_in_multi_repo_project() {
        let mut navigation = ProjectNavigation::new();
        let project = ProjectId(3);
        let selected = RepositoryId(12);
        navigation
            .add_project(
                project,
                "/work/monorepos",
                vec![
                    GitRepository {
                        id: RepositoryId(11),
                        folder: PathBuf::from("/work/monorepos/one"),
                    },
                    GitRepository {
                        id: selected,
                        folder: PathBuf::from("/work/monorepos/two"),
                    },
                ],
            )
            .unwrap();

        assert!(navigation.git_enabled(project).unwrap());
        assert_eq!(
            navigation.repository_folder(project, selected).unwrap(),
            Path::new("/work/monorepos/two")
        );
    }

    #[test]
    fn duplicate_repository_id_rejects_project_without_changing_mru() {
        let mut navigation = ProjectNavigation::new();
        let existing = ProjectId(1);
        let rejected = ProjectId(2);
        navigation
            .add_project(existing, "/work/existing", Vec::new())
            .unwrap();
        navigation
            .switch_to(NavigationTarget::Project(existing))
            .unwrap();
        let mru_before = navigation.mru().to_vec();

        let duplicate = RepositoryId(8);
        assert_eq!(
            navigation.add_project(
                rejected,
                "/work/rejected",
                vec![
                    GitRepository {
                        id: duplicate,
                        folder: PathBuf::from("/work/rejected/one"),
                    },
                    GitRepository {
                        id: duplicate,
                        folder: PathBuf::from("/work/rejected/two"),
                    },
                ],
            ),
            Err(NavigationError::DuplicateRepository {
                project: rejected,
                repository: duplicate,
            })
        );
        assert_eq!(navigation.mru(), mru_before);
        assert_eq!(
            navigation.project(rejected),
            Err(NavigationError::UnknownProject(rejected))
        );
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitTarget {
    pub project: ProjectId,
    pub repository: u64,
    pub revision: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitSelection {
    repository: Option<u64>,
    revision: u64,
}

impl GitSelection {
    #[must_use]
    pub fn select(self, repository: RepositoryId) -> Option<Self> {
        orbist_trace::skip!("Pure selection state transition; registry records the change");
        Some(Self {
            repository: Some(repository.0),
            revision: self.revision.checked_add(1)?,
        })
    }

    #[must_use]
    pub fn clear(self) -> Option<Self> {
        orbist_trace::skip!("Pure selection reset; registry records the change");
        Some(Self {
            repository: None,
            revision: self.revision.checked_add(1)?,
        })
    }

    #[must_use]
    pub fn repository(self) -> Option<RepositoryId> {
        orbist_trace::skip!("Pure read of selected repository");
        self.repository.map(RepositoryId)
    }

    #[must_use]
    pub fn target(self, project: ProjectId) -> Option<GitTarget> {
        self.repository.map(|repository| GitTarget {
            project,
            repository,
            revision: self.revision,
        })
    }
}

#[cfg(kani)]
mod proofs {
    #![allow(non_snake_case)]

    use super::*;
    use NavigationTarget::{Global, Project as Tab};

    fn tabs() -> ProjectNavigation {
        let mut nav = ProjectNavigation::new();
        nav.most_recent_first
            .extend([Tab(ProjectId(2)), Tab(ProjectId(1))]);
        nav
    }

    fn registered(git: bool) -> ProjectNavigation {
        let mut nav = ProjectNavigation::new();
        let repositories = if git {
            vec![GitRepository {
                id: RepositoryId(9),
                folder: "r".into(),
            }]
        } else {
            vec![]
        };
        nav.projects.insert(
            ProjectId(1),
            Project {
                id: ProjectId(1),
                folder: "p".into(),
                repositories,
            },
        );
        nav.most_recent_first.push(Tab(ProjectId(1)));
        nav
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn navigation_target_conversation() {
        let global = Global.conversation();
        assert_eq!(global.0.len(), 6);
        assert_eq!(&global.0.as_bytes()[..3], b"glo");
        assert_eq!(&global.0.as_bytes()[3..], b"bal");
        let id = u64::from(kani::any::<u8>() % 100);
        let key = Tab(ProjectId(id)).conversation();
        let bytes = key.0.as_bytes();
        assert_eq!(bytes.len(), if id < 10 { 9 } else { 10 });
        assert_eq!(&bytes[..3], b"pro");
        assert_eq!(&bytes[3..6], b"jec");
        assert_eq!(&bytes[6..8], b"t/");
        if id >= 10 {
            assert_eq!(bytes[8], b'0' + (id / 10) as u8);
        }
        assert_eq!(bytes[bytes.len() - 1], b'0' + (id % 10) as u8);
        kani::cover!(id == 0);
        kani::cover!(id == 42);
    }

    #[kani::proof]
    #[kani::unwind(2)]
    fn project_navigation_default() {
        let nav = ProjectNavigation::default();
        assert_eq!(nav.active(), nav.pinned_tab());
        assert_eq!(nav.mru(), [Global]);
        assert!(nav.projects.is_empty());
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn project_navigation_project() {
        let nav = registered(false);
        let id = ProjectId(kani::any());
        let found = nav.project(id);
        if id.0 == 1 {
            assert_eq!(found.unwrap().id, id);
        } else {
            assert!(
                matches!(found, Err(NavigationError::UnknownProject(project)) if project == id)
            );
        }
        kani::cover!(found.is_ok());
        kani::cover!(found.is_err());
        std::mem::forget(nav);
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn project_navigation_active() {
        let mut nav = tabs();
        let target = if kani::any() {
            Tab(ProjectId(1))
        } else {
            Tab(ProjectId(2))
        };
        nav.activate(target);
        assert_eq!(nav.active(), target);
        assert_eq!(nav.mru()[0], target);
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn project_navigation_pinned_tab() {
        let mut nav = tabs();
        let rank = kani::any();
        let _ = nav.switch_to_mru(rank);
        assert_eq!(nav.pinned_tab(), Global);
        assert!(nav.mru().contains(&Global));
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn project_navigation_mru() {
        let mut nav = tabs();
        nav.activate(Tab(ProjectId(1)));
        nav.activate(Tab(ProjectId(2)));
        assert_eq!(nav.mru(), [Tab(ProjectId(2)), Tab(ProjectId(1)), Global]);
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn project_navigation_switch_to() {
        let mut nav = registered(false);
        let id = ProjectId(kani::any());
        let result = nav.switch_to(Tab(id));
        if id.0 == 1 {
            assert_eq!(result, Ok(()));
            assert_eq!(nav.active(), Tab(id));
            assert_eq!(nav.mru(), [Tab(id), Global]);
        } else {
            assert_eq!(result, Err(NavigationError::UnknownProject(id)));
            assert_eq!(nav.active(), Global);
            assert_eq!(nav.mru(), [Global, Tab(ProjectId(1))]);
        }
        kani::cover!(result.is_ok());
        kani::cover!(result.is_err());
        std::mem::forget(nav);
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn project_navigation_switch_to_mru() {
        let mut nav = tabs();
        let rank = kani::any();
        let result = nav.switch_to_mru(rank);
        let a = Tab(ProjectId(1));
        let b = Tab(ProjectId(2));
        let order = match rank {
            1 => [b, Global, a],
            2 => [a, Global, b],
            _ => [Global, b, a],
        };
        assert_eq!(result.is_ok(), rank < 3);
        if rank >= 3 {
            assert_eq!(result, Err(NavigationError::InvalidMruPosition(rank)));
        }
        assert_eq!(nav.mru(), order);
        assert_eq!(nav.active(), order[0]);
        kani::cover!(rank == usize::MAX);
        kani::cover!(rank == 2);
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn project_navigation_notification_target() {
        let nav = registered(false);
        let id = ProjectId(kani::any());
        let target = if kani::any() { Global } else { Tab(id) };
        let result = nav.notification_target(NotificationTarget(target));
        if target == Global || id.0 == 1 {
            assert_eq!(result, Ok(target));
        } else {
            assert_eq!(result, Err(NavigationError::UnknownProject(id)));
        }
        assert_eq!(nav.active(), Global);
        assert_eq!(nav.mru(), [Global, Tab(ProjectId(1))]);
        std::mem::forget(nav);
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn project_navigation_git_enabled() {
        let git = kani::any();
        let nav = registered(git);
        assert_eq!(nav.git_enabled(ProjectId(1)), Ok(git));
        assert_eq!(
            nav.git_enabled(ProjectId(2)),
            Err(NavigationError::UnknownProject(ProjectId(2)))
        );
        std::mem::forget(nav);
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn project_navigation_repository_folder() {
        let nav = registered(true);
        let project = ProjectId(kani::any());
        let repository = RepositoryId(kani::any());
        let result = nav.repository_folder(project, repository);
        if project.0 != 1 {
            assert_eq!(result, Err(NavigationError::UnknownProject(project)));
        } else if repository.0 != 9 {
            assert_eq!(
                result,
                Err(NavigationError::UnknownRepository {
                    project,
                    repository
                })
            );
        } else {
            assert_eq!(result.unwrap().as_os_str(), "r");
        }
        kani::cover!(result.is_ok());
        kani::cover!(matches!(
            result,
            Err(NavigationError::UnknownRepository { .. })
        ));
        std::mem::forget(nav);
    }

    #[kani::proof]
    #[kani::unwind(2)]
    fn project_navigation_validate_target() {
        let nav = ProjectNavigation::new();
        assert_eq!(nav.validate_target(Global), Ok(()));
        let id = ProjectId(kani::any());
        assert_eq!(
            nav.validate_target(Tab(id)),
            Err(NavigationError::UnknownProject(id))
        );
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn project_navigation_activate() {
        let mut nav = tabs();
        let a = Tab(ProjectId(1));
        nav.activate(a);
        nav.activate(a);
        assert_eq!(nav.active(), a);
        assert_eq!(nav.mru(), [a, Global, Tab(ProjectId(2))]);
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn project_navigation_new() {
        let nav = ProjectNavigation::new();
        assert_eq!(nav.active(), Global);
        assert_eq!(nav.mru(), [Global]);
        assert!(nav.projects.is_empty());
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn project_navigation_add_project__new_tab() {
        let mut nav = ProjectNavigation::new();
        let project = ProjectId(7);
        nav.add_project(project, PathBuf::new(), Vec::new())
            .unwrap();
        assert_eq!(nav.active(), Global);
        assert_eq!(nav.mru(), [Global, Tab(project)]);
        assert_eq!(nav.project(project).unwrap().id, project);
        std::mem::forget(nav);
    }

    #[kani::proof]
    #[kani::unwind(2)]
    fn project_navigation_validate_project__duplicate_project_leaves_mru_intact() {
        let nav = registered(false);
        let id = ProjectId(1);
        assert_eq!(
            nav.validate_project(id, &[]),
            Err(NavigationError::DuplicateProject(id))
        );
        assert_eq!(nav.mru().len(), 2);
        assert_eq!(nav.mru()[0], Global);
        assert_eq!(nav.mru()[1], Tab(id));
        assert_eq!(nav.active(), Global);
        assert_eq!(nav.projects.len(), 1);
        std::mem::forget(nav);
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn project_navigation_validate_project__duplicate_repository_never_adds_the_project() {
        let nav = ProjectNavigation::new();
        let id = ProjectId(kani::any());
        let repository = RepositoryId(kani::any());
        let repo = || GitRepository {
            id: repository,
            folder: PathBuf::new(),
        };
        let result = nav.validate_project(id, &[repo(), repo()]);
        assert_eq!(
            result,
            Err(NavigationError::DuplicateRepository {
                project: id,
                repository
            })
        );
        assert_eq!(nav.mru(), [Global]);
        assert!(nav.projects.is_empty());
        std::mem::forget(nav);
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn git_selection_select() {
        let stored = GitSelection {
            repository: kani::any(),
            revision: kani::any(),
        };
        let repo = RepositoryId(kani::any());
        let selected = stored.select(repo);
        assert_eq!(selected.is_none(), stored.revision == u64::MAX);
        if let Some(next) = selected {
            assert_eq!(next.repository(), Some(repo));
            assert_eq!(next.revision, stored.revision + 1);
            let project = ProjectId(kani::any());
            assert_ne!(next.target(project), stored.target(project));
        }
        kani::cover!(stored.revision == u64::MAX);
        kani::cover!(stored.repository == Some(repo.0) && selected.is_some());
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn git_selection_clear() {
        let stored = GitSelection {
            repository: kani::any(),
            revision: kani::any(),
        };
        let cleared = stored.clear();
        assert_eq!(cleared.is_none(), stored.revision == u64::MAX);
        if let Some(next) = cleared {
            assert!(next.repository().is_none());
            assert_eq!(next.revision, stored.revision + 1);
            assert!(next.target(ProjectId(kani::any())).is_none());
        }
        kani::cover!(stored.revision == u64::MAX);
        kani::cover!(stored.repository.is_some() && cleared.is_some());
    }

    #[kani::proof]
    fn git_selection_repository() {
        let stored = GitSelection {
            repository: kani::any(),
            revision: kani::any(),
        };
        assert_eq!(stored.repository().map(|id| id.0), stored.repository);
    }

    #[kani::proof]
    fn git_selection_target() {
        let stored = GitSelection {
            repository: kani::any(),
            revision: kani::any(),
        };
        let project = ProjectId(kani::any());
        let target = stored.target(project);
        assert_eq!(target.is_some(), stored.repository.is_some());
        if let Some(t) = target {
            assert_eq!(Some(t.repository), stored.repository);
            assert_eq!(t.project, project);
            assert_eq!(t.revision, stored.revision);
        }
    }
}
