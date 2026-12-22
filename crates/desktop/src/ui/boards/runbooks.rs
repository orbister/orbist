use gpui::{
    AnyElement, Context, IntoElement, ParentElement, Styled, div, prelude::FluentBuilder, px,
};

use super::super::Shell;
use super::super::common::{icon, mono, size_of};
use super::{
    Head, act, card, divided, field, label, link, outline, row, section, segmented, switch, titled,
};
use crate::pages::{Intent, SkillEditor, SkillNotice};
use crate::sources::{SkillItem, SkillScope};
use crate::theme;

const WIDTH: f32 = 244.0;
const HEIGHT: f32 = 148.0;

fn scope_badge(scope: SkillScope) -> &'static str {
    orbist_trace::skip!("Pure skill scope label lookup");
    match scope {
        SkillScope::BuiltIn => tr!("Built in"),
        SkillScope::Personal => tr!("Personal"),
        SkillScope::Project => tr!("Project"),
        SkillScope::Plugin => tr!("Plugin"),
    }
}

fn risk_color(risk: &str) -> gpui::Hsla {
    orbist_trace::skip!("Pure risk color mapping");
    match risk {
        "secrets" | "network" => theme::lava(),
        "writes" => theme::ember(),
        _ => theme::accent(),
    }
}

#[allow(clippy::too_many_lines)]
fn tile(
    skill: &SkillItem,
    highlighted: bool,
    is_viewing: bool,
    cx: &mut Context<Shell>,
) -> AnyElement {
    orbist_trace::skip!("Renders available skill controls");
    let on = skill.on;
    let is_built_in = skill.scope == SkillScope::BuiltIn;
    let is_recovery = skill.slug == "orbist-config";
    let glyph = div()
        .size(px(30.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(9.0))
        .border_1()
        .border_color(theme::hairline())
        .bg(theme::raised())
        .child(icon(
            skill.icon,
            15.0,
            if on { theme::accent() } else { theme::quiet() },
        ));
    let toggle = if is_recovery {
        label(tr!("Always on"))
            .font_family(theme::mono())
            .text_size(size_of(11.0))
            .text_color(theme::accent())
            .child(tr!("Always on"))
            .into_any_element()
    } else {
        switch(
            &skill.name,
            on,
            Intent::ToggleSkill(skill.project, skill.slug.clone(), !on),
            cx,
        )
        .into_any_element()
    };
    let view_btn = link(
        tr!("{a0}: View", a0 = skill.name),
        tr!("View"),
        Intent::ViewSkill(skill.slug.clone()),
        cx,
    )
    .px(px(0.0));
    let secondary = if is_viewing {
        None
    } else if is_built_in && !is_recovery {
        Some(
            link(
                format!("{}: {}", skill.name, tr!("Make your own")),
                tr!("Make your own"),
                Intent::CopyRunbook(skill.name.clone()),
                cx,
            )
            .max_w_full()
            .h_auto()
            .min_h(px(28.0))
            .into_any_element(),
        )
    } else if !is_built_in && skill.scope != SkillScope::Plugin {
        Some(
            link(
                tr!("{a0}: Edit", a0 = skill.name),
                tr!("Edit"),
                Intent::EditSkill(skill.slug.clone()),
                cx,
            )
            .into_any_element(),
        )
    } else {
        None
    };
    let badge = skill.experimental.then(|| {
        label(tr!("{a0}: experimental", a0 = skill.name))
            .px(px(6.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(theme::ember().opacity(0.5))
            .font_family(theme::mono())
            .text_size(size_of(11.0))
            .text_color(theme::ember())
            .child(tr!("experimental"))
    });
    let mut box_el = card()
        .w(px(WIDTH))
        .max_w_full()
        .min_h(px(HEIGHT))
        .p(px(12.0))
        .gap(px(8.0));
    if highlighted {
        box_el = box_el.border_color(theme::accent());
    }
    box_el
        .child(
            div()
                .flex()
                .justify_between()
                .items_center()
                .child(glyph)
                .child(toggle),
        )
        .child(
            div()
                .min_w_0()
                .text_size(size_of(14.0))
                .text_color(if on { theme::text() } else { theme::muted() })
                .child(skill.name.clone()),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(size_of(12.5))
                .text_color(theme::quiet())
                .child(skill.description.clone()),
        )
        .when_some(skill.sync_error.clone(), |el, err| {
            el.child(
                label(err.clone())
                    .min_w_0()
                    .text_size(size_of(11.5))
                    .text_color(theme::lava())
                    .child(err),
            )
        })
        .child(
            div()
                .flex()
                .flex_wrap()
                .justify_between()
                .items_center()
                .gap(px(6.0))
                .child(view_btn)
                .children(secondary)
                .children(badge),
        )
        .into_any_element()
}

fn grid(tiles: Vec<AnyElement>) -> AnyElement {
    orbist_trace::skip!("Lays out the skill tiles");
    div()
        .flex()
        .flex_wrap()
        .min_w_0()
        .gap(px(10.0))
        .children(tiles)
        .into_any_element()
}

fn notice_banner(notice: &SkillNotice, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("Renders inline feedback notice for skill actions");
    let border = if notice.is_error {
        theme::lava()
    } else {
        theme::accent()
    };
    let action = notice
        .action_label
        .clone()
        .zip(notice.action_slug.clone())
        .map(|(action_label, slug)| {
            let intent = if notice.reload {
                Intent::ReloadSkill(slug)
            } else if notice.open_editor {
                Intent::EditSkill(slug)
            } else {
                Intent::ViewSkill(slug)
            };
            outline(action_label.clone(), action_label, intent, cx)
        });
    card()
        .border_color(border)
        .p(px(12.0))
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(icon(
                    if notice.is_error {
                        "alert"
                    } else {
                        "check-circle"
                    },
                    15.0,
                    border,
                ))
                .child(
                    label(notice.message.clone())
                        .min_w_0()
                        .text_size(size_of(13.0))
                        .child(notice.message.clone()),
                ),
        )
        .children(action)
        .into_any_element()
}

fn viewer_card(skill: &SkillItem, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("Renders read-only skill content viewer without requiring an account");
    let state_text = if skill.on { tr!("On") } else { tr!("Off") };
    let mut actions = Vec::new();
    if skill.scope == SkillScope::BuiltIn && skill.slug != "orbist-config" {
        actions.push(
            outline(
                tr!("{a0}: Make your own", a0 = skill.name),
                tr!("Make your own"),
                Intent::CopyRunbook(skill.name.clone()),
                cx,
            )
            .into_any_element(),
        );
    } else if skill.scope != SkillScope::BuiltIn && skill.scope != SkillScope::Plugin {
        actions.push(
            outline(
                tr!("{a0}: Edit", a0 = skill.name),
                tr!("Edit"),
                Intent::EditSkill(skill.slug.clone()),
                cx,
            )
            .into_any_element(),
        );
    }
    actions.push(
        outline(
            tr!("Close viewer"),
            tr!("Close"),
            Intent::CloseSkillView,
            cx,
        )
        .into_any_element(),
    );
    let body_text = if skill.body.trim().is_empty() {
        skill.description.clone()
    } else {
        skill.body.clone()
    };
    let meta = format!(
        "{} · {} · {}",
        scope_badge(skill.scope),
        crate::locale::shown(&skill.origin_label),
        state_text
    );
    let content = card()
        .p(px(14.0))
        .gap(px(10.0))
        .child(
            div()
                .flex()
                .flex_wrap()
                .justify_between()
                .items_center()
                .gap(px(10.0))
                .child(titled(skill.name.clone(), meta))
                .child(div().flex().flex_wrap().gap(px(8.0)).children(actions)),
        )
        .when(!skill.description.is_empty(), |el| {
            el.child(
                div()
                    .text_size(size_of(13.0))
                    .text_color(theme::muted())
                    .child(skill.description.clone()),
            )
        })
        .child(
            div()
                .w_full()
                .p(px(12.0))
                .rounded(px(8.0))
                .border_1()
                .border_color(theme::hairline())
                .bg(theme::raised())
                .child(mono(body_text, 12.0).text_color(theme::text())),
        )
        .into_any_element();
    section(tr!("Skill preview"), content)
}

#[allow(clippy::too_many_lines)]
fn editor_card(shell: &Shell, editor: &SkillEditor, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!(
        "Renders skill editor with validation and side-effect-free dry-run preview"
    );
    let projects = shell.sources().projects();
    let mut scope_options = vec![(tr!("Personal").to_owned(), Intent::SkillScope(0))];
    for current_project in &projects {
        scope_options.push((
            current_project.project.name.clone(),
            Intent::SkillScope(current_project.id),
        ));
    }
    let scope_idx = projects
        .iter()
        .position(|project| project.id == editor.project)
        .map_or(0, |index| index + 1);
    let mut actions = vec![
        outline(tr!("Save skill"), tr!("Save"), Intent::SaveSkill, cx)
            .border_color(theme::accent())
            .into_any_element(),
        outline(
            tr!("Validate skill"),
            tr!("Validate"),
            Intent::ValidateSkill,
            cx,
        )
        .into_any_element(),
        outline(
            tr!("Preview steps"),
            tr!("Preview steps"),
            Intent::PreviewSkill,
            cx,
        )
        .into_any_element(),
        outline(
            tr!("Ask a crewmate to draft it"),
            tr!("Ask a crewmate to draft it"),
            shell.ask_setting(tr!("Write a skill about ").to_owned()),
            cx,
        )
        .into_any_element(),
        outline(
            tr!("Cancel edit"),
            tr!("Cancel"),
            Intent::CancelSkillEdit,
            cx,
        )
        .into_any_element(),
    ];
    if !editor.is_new
        && let Some(slug) = editor.original_slug.clone()
    {
        if editor.confirm_delete {
            actions.clear();
            actions.push(
                outline(
                    tr!("Confirm delete skill"),
                    tr!("Confirm delete"),
                    Intent::ConfirmDeleteSkill(editor.project, slug),
                    cx,
                )
                .border_color(theme::danger_edge())
                .text_color(theme::lava())
                .into_any_element(),
            );
            actions.push(
                outline(
                    tr!("Keep skill"),
                    tr!("Keep"),
                    Intent::CancelDeleteSkill,
                    cx,
                )
                .into_any_element(),
            );
        } else {
            actions.push(
                outline(
                    tr!("Delete skill"),
                    tr!("Delete"),
                    Intent::PromptDeleteSkill,
                    cx,
                )
                .border_color(theme::danger_edge())
                .text_color(theme::lava())
                .into_any_element(),
            );
        }
    }
    let mut content = card()
        .p(px(14.0))
        .gap(px(10.0))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(10.0))
                .child(
                    div()
                        .text_size(size_of(13.0))
                        .text_color(theme::muted())
                        .child(tr!(
                            "Dry run only — Validate and Preview never execute commands or side effects."
                        )),
                )
                .child(segmented(tr!("Scope"), scope_options, scope_idx, cx)),
        )
        .child(field(tr!("Skill name"), &shell.forms.skill_name).w_full())
        .child(field(tr!("Short description"), &shell.forms.skill_description).w_full())
        .child(super::control("skill-body", gpui::Role::Group, tr!("Steps or instructions")).w_full().child(gpui_component::input::Textarea::new(&shell.forms.skill_body)))
        .child(field(tr!("Sample input for dry run"), &shell.forms.skill_sample).w_full())
        .child(div().flex().flex_wrap().gap(px(8.0)).children(actions));

    if let Some(validation) = &shell.pages.skill.last_validation {
        let color = if validation.ok {
            theme::accent()
        } else {
            theme::lava()
        };
        let mut details = Vec::new();
        for issue in &validation.errors {
            details.push(
                div()
                    .text_size(size_of(12.5))
                    .text_color(theme::lava())
                    .child(issue.message.clone())
                    .into_any_element(),
            );
        }
        for issue in &validation.warnings {
            details.push(
                div()
                    .text_size(size_of(12.5))
                    .text_color(theme::ember())
                    .child(issue.message.clone())
                    .into_any_element(),
            );
        }
        if validation.ok && details.is_empty() {
            details.push(
                div()
                    .text_size(size_of(12.5))
                    .text_color(color)
                    .child(tr!("Validation passed"))
                    .into_any_element(),
            );
        }
        content = content.child(
            div()
                .p(px(10.0))
                .rounded(px(8.0))
                .border_1()
                .border_color(color)
                .flex()
                .flex_col()
                .gap(px(4.0))
                .children(details),
        );
    }

    if let Some(preview) = &shell.pages.skill.last_preview {
        let color = if preview.ok {
            theme::accent()
        } else {
            theme::lava()
        };
        let step_rows: Vec<AnyElement> = preview
            .steps
            .iter()
            .map(|step| {
                let chip_color = if step.ok {
                    risk_color(&step.risk)
                } else {
                    theme::lava()
                };
                let mut detail =
                    format!("{} · {}", step.index + 1, crate::locale::shown(&step.risk));
                if step.requires_approval {
                    detail.push_str(" · ");
                    detail.push_str(tr!("requires approval"));
                }
                if let Some(err) = &step.error {
                    detail.push_str(" · ");
                    detail.push_str(err);
                }
                row(format!("{}: {}", step.index + 1, step.rendered))
                    .min_h(px(36.0))
                    .py(px(6.0))
                    .child(mono(detail, 11.5).text_color(chip_color))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(size_of(12.5))
                            .child(step.rendered.clone()),
                    )
                    .into_any_element()
            })
            .collect();
        content = content.child(
            div()
                .p(px(10.0))
                .rounded(px(8.0))
                .border_1()
                .border_color(color)
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .justify_between()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_size(size_of(12.5))
                                .text_color(color)
                                .child(preview.summary.clone()),
                        )
                        .when(!preview.ok, |el| {
                            el.child(outline(
                                tr!("Retry preview"),
                                tr!("Retry"),
                                Intent::PreviewSkill,
                                cx,
                            ))
                        }),
                )
                .children(step_rows),
        );
    }

    let heading = if editor.is_new {
        tr!("New skill")
    } else {
        tr!("Edit skill")
    };
    section(heading, content.into_any_element())
}

fn recent_results(
    shell: &Shell,
    skills: &[SkillItem],
    cx: &mut Context<Shell>,
) -> Option<AnyElement> {
    orbist_trace::skip!("Renders recent dry-run validation and preview results");
    let results = &shell.pages.skill.recent_results;
    if results.is_empty() {
        return None;
    }
    let rows: Vec<AnyElement> = results
        .iter()
        .map(|res| {
            let color = if res.ok {
                theme::accent()
            } else {
                theme::lava()
            };
            let state = if res.ok { tr!("Passed") } else { tr!("Failed") };
            let summary = res
                .summary
                .strip_prefix(state)
                .and_then(|s| s.strip_prefix(" · "))
                .unwrap_or(&res.summary);
            let detail = match res.failed_step {
                Some(idx) => tr!(
                    "{state} · step {step} · {summary}",
                    state = state,
                    step = idx + 1,
                    summary = summary
                ),
                None => format!("{state} · {summary}"),
            };
            row(format!("{}: {detail}", res.name))
                .min_h(px(36.0))
                .py(px(6.0))
                .child(icon(
                    if res.ok { "check-circle" } else { "alert" },
                    15.0,
                    color,
                ))
                .child(titled(res.name.clone(), detail))
                .children(
                    skills
                        .iter()
                        .any(|s| s.slug == res.slug && s.scope != SkillScope::BuiltIn)
                        .then(|| {
                            outline(
                                tr!("{a0}: Edit", a0 = res.name),
                                tr!("Open"),
                                Intent::EditSkill(res.slug.clone()),
                                cx,
                            )
                        }),
                )
                .into_any_element()
        })
        .collect();
    Some(section(tr!("Recent results"), divided(rows)))
}

fn proposal(shell: &Shell, cx: &mut Context<Shell>) -> Option<AnyElement> {
    let facts = shell.sources().proposal()?;
    let rows: Vec<_> = facts
        .into_iter()
        .map(|fact| {
            let spoken = format!("{}: {}", fact.label, fact.value);
            let approval = fact.label == "Approval";
            row(spoken)
                .min_h(px(36.0))
                .py(px(6.0))
                .child(
                    div()
                        .w(px(100.0))
                        .text_size(size_of(12.5))
                        .text_color(theme::quiet())
                        .child(fact.label),
                )
                .child(div().flex_1().text_size(size_of(13.0)).child(fact.value))
                .when(approval, |line| {
                    line.child(outline(
                        tr!("Approval: Approve"),
                        tr!("Approve"),
                        Intent::ApproveProposal,
                        cx,
                    ))
                    .child(outline(
                        tr!("Approval: Dismiss"),
                        tr!("Dismiss"),
                        Intent::DismissProposal,
                        cx,
                    ))
                })
                .into_any_element()
        })
        .collect();
    let wording = field(tr!("Rule wording"), &shell.wording)
        .px(px(16.0))
        .py(px(8.0))
        .into_any_element();
    Some(section(
        tr!("Remember this?"),
        divided(rows.into_iter().chain([wording])),
    ))
}

#[allow(clippy::too_many_lines)]
pub fn view(shell: &Shell, cx: &mut Context<Shell>) -> (Head, Vec<AnyElement>) {
    orbist_trace::skip!(
        "Renders skills (merged runbooks), validation previews, suggestions, and learned preferences"
    );
    let skills = shell.sources().skill_items();
    let built = skills
        .iter()
        .filter(|skill| skill.scope == SkillScope::BuiltIn)
        .count();
    let mine = skills.len() - built;
    let mut head = Head::new(
        tr!("Skills"),
        tr!("Reusable guidance and workflows your first mate follows. Runbooks now live here."),
    );
    let count = tr!(
        "{built} built in · {mine} yours",
        built = built,
        mine = mine
    );
    head.actions = vec![
        label(count.clone())
            .font_family(theme::mono())
            .text_size(size_of(12.0))
            .text_color(theme::quiet())
            .child(count)
            .into_any_element(),
    ];
    let highlight = shell.pages.skill.highlight.as_deref();
    let viewing = shell.pages.skill.viewing.as_deref();
    let built_in: Vec<AnyElement> = skills
        .iter()
        .filter(|skill| skill.scope == SkillScope::BuiltIn)
        .map(|skill| {
            tile(
                skill,
                highlight == Some(skill.slug.as_str()),
                viewing == Some(skill.slug.as_str()),
                cx,
            )
        })
        .collect();
    let mut yours: Vec<AnyElement> = skills
        .iter()
        .filter(|skill| skill.scope != SkillScope::BuiltIn)
        .map(|skill| {
            tile(
                skill,
                highlight == Some(skill.slug.as_str()),
                viewing == Some(skill.slug.as_str()),
                cx,
            )
        })
        .collect();
    if let Some(slug) = highlight
        && let Some(index) = skills
            .iter()
            .filter(|skill| skill.scope != SkillScope::BuiltIn)
            .position(|skill| skill.slug == slug)
    {
        yours.swap(0, index);
    }
    yours.push(
        act(tr!("New skill"), Intent::NewSkill, cx)
            .flex_col()
            .w(px(WIDTH))
            .max_w_full()
            .min_h(px(HEIGHT))
            .rounded(px(12.0))
            .border_1()
            .border_dashed()
            .border_color(theme::hairline_strong())
            .text_size(size_of(13.0))
            .child(icon("plus", 18.0, theme::accent()))
            .child(tr!("New skill"))
            .into_any_element(),
    );
    let folder_path = shell.sources().skills_folder();
    let folder = card().child(
        row(tr!(
            "Your skills folder: {folder_path}",
            folder_path = folder_path
        ))
        .child(icon("folder", 16.0, theme::quiet()))
        .child(
            titled(tr!("Your skills folder"), "")
                .child(mono(folder_path, 12.0).text_color(theme::quiet())),
        )
        .child(outline(
            tr!("Open folder"),
            tr!("Open folder"),
            Intent::OpenSkillsFolder,
            cx,
        )),
    );
    let mut body = Vec::new();
    if let Some(notice) = &shell.pages.skill.notice {
        body.push(notice_banner(notice, cx));
    }
    if let Some(slug) = &shell.pages.skill.viewing
        && let Some(skill) = skills.iter().find(|s| s.slug == *slug)
    {
        body.push(viewer_card(skill, cx));
    }
    if let Some(editor) = &shell.pages.skill.editing {
        body.push(editor_card(shell, editor, cx));
    }
    body.extend(recent_results(shell, &skills, cx));
    if highlight.is_some() {
        body.push(section(tr!("Yours"), grid(yours)));
        body.push(section(tr!("Built in"), grid(built_in)));
    } else {
        body.push(section(tr!("Built in"), grid(built_in)));
        body.push(section(tr!("Yours"), grid(yours)));
    }
    body.push(section(tr!("Folder"), folder));
    body.extend(proposal(shell, cx));
    body.extend(live_suggestions(shell, cx));
    body.extend(learned_preferences(shell, cx));
    (head, body)
}

fn live_suggestions(shell: &Shell, cx: &mut Context<Shell>) -> Option<AnyElement> {
    orbist_trace::skip!("Renders live advice suggestions from repeated corrections and failures");
    let items = shell.sources().suggestions();
    if items.is_empty() {
        return None;
    }
    let rows: Vec<AnyElement> = items
        .into_iter()
        .map(|item| {
            let spoken = tr!(
                "{kind}: {subject} ({evidence})",
                kind = item.kind,
                subject = item.subject,
                evidence = item.evidence
            );
            row(spoken)
                .min_h(px(36.0))
                .py(px(6.0))
                .child(titled(
                    format!("{}: {}", item.kind, item.subject),
                    format!("{} · {}", item.evidence, item.scope),
                ))
                .child(outline(
                    tr!("{subject}: This project", subject = item.subject),
                    tr!("This project"),
                    Intent::ApproveSuggestion {
                        project: item.project,
                        kind: item.kind.clone(),
                        subject: item.subject.clone(),
                        personal: false,
                        receipt: item.receipt.clone(),
                    },
                    cx,
                ))
                .child(outline(
                    tr!("{subject}: All projects", subject = item.subject),
                    tr!("All projects"),
                    Intent::ApproveSuggestion {
                        project: item.project,
                        kind: item.kind.clone(),
                        subject: item.subject.clone(),
                        personal: true,
                        receipt: item.receipt,
                    },
                    cx,
                ))
                .child(outline(
                    tr!("{subject}: Dismiss", subject = item.subject),
                    tr!("Dismiss"),
                    Intent::DismissSuggestion {
                        project: item.project,
                        kind: item.kind,
                        subject: item.subject,
                    },
                    cx,
                ))
                .into_any_element()
        })
        .collect();
    Some(section(tr!("Suggestions"), divided(rows)))
}

fn learned_preferences(shell: &Shell, cx: &mut Context<Shell>) -> Option<AnyElement> {
    orbist_trace::skip!("Renders active preferences with undo and promotion actions");
    let prefs = shell.sources().active_preferences();
    if prefs.is_empty() {
        return None;
    }
    let rows: Vec<AnyElement> = prefs
        .into_iter()
        .map(|pref| {
            let reach = if pref.personal {
                tr!("All projects")
            } else {
                tr!("This project")
            };
            let mut line = row(tr!("Preference: {a0}", a0 = pref.text))
                .min_h(px(36.0))
                .py(px(6.0))
                .child(titled(pref.text.clone(), reach.to_owned()));
            if !pref.personal {
                line = line.child(outline(
                    tr!("{a0}: Promote", a0 = pref.text),
                    tr!("Promote"),
                    Intent::PromotePreference(pref.receipt.clone()),
                    cx,
                ));
            }
            line.child(outline(
                tr!("{a0}: Undo", a0 = pref.text),
                tr!("Undo"),
                Intent::UndoPreference(pref.receipt),
                cx,
            ))
            .into_any_element()
        })
        .collect();
    Some(section(tr!("Learned preferences"), divided(rows)))
}
