use gpui::{AppContext, ClipboardItem, Context, Entity, Subscription, Window};
use gpui_component::input::{InputEvent, InputState, TextareaState};

use super::Shell;
use crate::pages::{Intent, SettingsTab};
use crate::sources::{ProjectChange, RuleDraft, sentence};

pub struct Forms {
    pub mcp_name: Entity<InputState>,
    pub endpoint: Entity<InputState>,
    pub arguments: Entity<InputState>,
    pub import_source: Entity<InputState>,
    pub import_destination: Entity<InputState>,
    pub destination: Entity<InputState>,
    pub recovery_kit: Entity<InputState>,
    pub search: Entity<InputState>,
    pub key_search: Entity<InputState>,
    pub settings_search: Entity<InputState>,
    pub rule_name: Entity<InputState>,
    pub what: Entity<InputState>,
    pub only_if: Entity<InputState>,
    pub time: Entity<InputState>,
    pub zone_search: Entity<InputState>,
    pub minutes: Entity<InputState>,
    pub base: Entity<InputState>,
    pub account_value: Entity<InputState>,
    pub api_key: Entity<InputState>,
    pub system1_key: Entity<InputState>,
    pub budget: Entity<InputState>,
    pub sim_prompt: Entity<InputState>,
    pub secret_name: Entity<InputState>,
    pub replacement: Entity<InputState>,
    pub secret_value: Entity<InputState>,
    pub search_provider: Entity<InputState>,
    pub search_endpoint: Entity<InputState>,
    pub search_api_key: Entity<InputState>,
    pub media_draft_kind: Option<orbist_protocol::MediaKind>,
    pub cap: Entity<InputState>,
    pub rename: Entity<InputState>,
    pub tag: Entity<InputState>,
    pub task_key: Entity<InputState>,
    pub workspace: Entity<InputState>,
    pub repo: Entity<InputState>,
    pub move_repo: Entity<InputState>,
    pub spec_path: Entity<InputState>,
    pub shared_instructions: Entity<InputState>,
    pub private_instructions: Entity<InputState>,
    pub skill_name: Entity<InputState>,
    pub skill_description: Entity<InputState>,
    pub skill_body: Entity<TextareaState>,
    pub skill_sample: Entity<InputState>,
    pub theme_name: Entity<InputState>,
    pub theme_bg: Entity<InputState>,
    pub theme_surface: Entity<InputState>,
    pub theme_raised: Entity<InputState>,
    pub theme_text: Entity<InputState>,
    pub theme_muted: Entity<InputState>,
    pub theme_accent: Entity<InputState>,
    pub theme_danger: Entity<InputState>,
    pub theme_hairline: Entity<InputState>,
}

impl Forms {
    pub fn new(window: &mut Window, cx: &mut Context<Shell>) -> Self {
        orbist_trace::skip!("Creates empty form input entities for settings views");
        let mut input = |hint: &'static str, masked: bool| {
            cx.new(|cx| InputState::new(window, cx).masked(masked).placeholder(hint))
        };
        Self {
            mcp_name: input(tr!("Integration name"), false),
            endpoint: input(tr!("Absolute program path or HTTPS URL"), false),
            arguments: input(tr!("JSON arguments"), false),
            import_source: input(tr!("Source folder on this computer"), false),
            import_destination: input(tr!("Leave blank to choose automatically"), false),
            destination: input(tr!("Destination ID"), false),
            recovery_kit: input(tr!("Recovery kit"), true),
            search: input(tr!("Search automations"), false),
            key_search: input(tr!("Search keys"), false),
            settings_search: input(tr!("Find a setting"), false),
            rule_name: input(tr!("Automation name"), false),
            what: input(tr!("What should happen"), false),
            only_if: input(tr!("Optional condition"), false),
            time: input("08:30", false),
            zone_search: input(tr!("Search time zones"), false),
            minutes: input("30", false),
            base: input("https://example.com/v1", false),
            account_value: input("", false),
            api_key: input(tr!("API key"), true),
            system1_key: input(tr!("Provider API key"), true),
            budget: input("5.00", false),
            sim_prompt: input(tr!("Sample task to simulate"), false),
            secret_name: input(tr!("NAME"), false),
            replacement: input(tr!("Value"), true),
            secret_value: input(tr!("Value"), true),
            search_provider: input(tr!("Service name"), false),
            search_endpoint: input(tr!("Endpoint URL (optional)"), false),
            search_api_key: input(tr!("API key (optional)"), true),
            media_draft_kind: None,
            cap: input("0", false),
            rename: input(tr!("Project name"), false),
            tag: input(tr!("New tag"), false),
            task_key: input(tr!("INF"), false),
            workspace: input(tr!("Workspace name"), false),
            repo: input(tr!("Repository folder"), false),
            move_repo: input(tr!("Destination folder"), false),
            spec_path: input("docs/product.md", false),
            shared_instructions: input(tr!("Shared AGENTS.md rules"), false),
            private_instructions: input(tr!("Private rules on this computer"), false),
            skill_name: input(tr!("Skill name"), false),
            skill_description: input(tr!("Short description"), false),
            skill_sample: input(tr!("Sample input for dry run"), false),
            theme_name: input(tr!("Theme name"), false),
            theme_bg: input("#1a1b26", false),
            theme_surface: input("#24283b", false),
            theme_raised: input("#292e42", false),
            theme_text: input("#c0caf5", false),
            theme_muted: input("#9aa5ce", false),
            theme_accent: input("#7aa2f7", false),
            theme_danger: input("#f7768e", false),
            theme_hairline: input("#7aa2f733", false),
            skill_body: cx.new(|cx| {
                TextareaState::new(window, cx)
                    .rows(4)
                    .placeholder(tr!("Steps or instructions (use {{input}} for sample data)"))
            }),
        }
    }

    pub(super) fn translate_placeholders(&self, window: &mut Window, cx: &mut Context<Shell>) {
        orbist_trace::skip!("Update field hints without replacing draft text or subscriptions");
        for (field, hint) in [
            (&self.settings_search, tr!("Find a setting")),
            (&self.only_if, tr!("Optional condition")),
            (&self.key_search, tr!("Search keys")),
            (&self.theme_name, tr!("Theme name")),
        ] {
            field.update(cx, |input, cx| input.set_placeholder(hint, window, cx));
        }
    }

    pub fn watch(&self, window: &mut Window, cx: &mut Context<Shell>) -> Vec<Subscription> {
        orbist_trace::skip!("Subscribe to edits without logging private form values");
        let mut subscriptions =
            vec![cx.subscribe_in(&self.search, window, |_, _, event, _, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            })];
        subscriptions.push(
            cx.subscribe_in(&self.settings_search, window, |_, _, event, _, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
        );
        subscriptions.push(
            cx.subscribe_in(&self.key_search, window, |_, _, event, _, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
        );
        subscriptions.push(cx.subscribe_in(
            &self.import_source,
            window,
            |shell, input, event, _, cx| {
                if matches!(event, InputEvent::Change) {
                    shell.pages.import.clear();
                    shell.pages.import.source = input.read(cx).value().to_string();
                    cx.notify();
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &self.import_destination,
            window,
            |shell, input, event, _, cx| {
                if matches!(event, InputEvent::Change) {
                    shell.pages.import.destination = input.read(cx).value().to_string();
                    shell.pages.import.result = None;
                    cx.notify();
                }
            },
        ));
        subscriptions.push(
            cx.subscribe_in(&self.zone_search, window, |_, _, event, _, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
        );
        subscriptions.push(
            cx.subscribe_in(&self.what, window, |shell, input, event, _, cx| {
                if matches!(event, InputEvent::Change)
                    && !input.read(cx).value().trim().is_empty()
                    && let Some(draft) = &mut shell.pages.rule.draft
                    && draft.what_error.take().is_some()
                {
                    cx.notify();
                }
            }),
        );
        subscriptions.extend(
            [&self.what, &self.only_if, &self.time, &self.minutes].map(|field| {
                cx.subscribe_in(field, window, |shell, _, event, window, cx| {
                    if matches!(
                        event,
                        InputEvent::PressEnter {
                            secondary: true,
                            ..
                        }
                    ) && let SettingsTab::AutomationRule(index) = shell.pages.tab
                    {
                        shell.run_setting(&Intent::TurnOn(index), window, cx);
                    }
                })
            }),
        );
        subscriptions.extend(
            [
                &self.theme_name,
                &self.theme_bg,
                &self.theme_surface,
                &self.theme_raised,
                &self.theme_text,
                &self.theme_muted,
                &self.theme_accent,
                &self.theme_danger,
                &self.theme_hairline,
            ]
            .map(|field| {
                cx.subscribe_in(field, window, |shell, _, event, _, cx| {
                    if matches!(event, InputEvent::Change) {
                        shell.sync_theme_draft(cx);
                    }
                })
            }),
        );
        subscriptions
    }
}

fn rule_preview(draft: &RuleDraft, zone: &str, now: u64) -> String {
    orbist_trace::skip!("Preview a draft using the production scheduler without executing it");
    let text = sentence(&draft.when, &draft.what, &draft.only_if);
    let next = if matches!(draft.when.as_str(), "issue" | "pull_request") {
        tr!("Runs when a matching event arrives.").to_owned()
    } else if !draft
        .when
        .split_once(" at ")
        .and_then(|(_, time)| time.split_once(':'))
        .is_some_and(|(hour, minute)| {
            hour.parse::<u8>().is_ok_and(|hour| hour < 24)
                && minute.parse::<u8>().is_ok_and(|minute| minute < 60)
        })
    {
        tr!("No occurrence found. Check the time and time zone.").to_owned()
    } else {
        let rule = orbist_engine::desktop::Rule {
            id: 0,
            name: String::new(),
            project: None,
            when: draft.when.clone(),
            what: draft.what.clone(),
            only_if: draft.only_if.clone(),
            minutes: draft.minutes,
            zone: zone.to_owned(),
            approved: None,
            placement: orbist_engine::desktop::RulePlacement::Auto,
            fallback_to_auto: false,
        };
        let runs = orbist_engine::desktop::next_runs(&rule, now, 3);
        if runs.is_empty() {
            tr!("No occurrence found. Check the time and time zone.").to_owned()
        } else {
            tr!("Next: {next}", next = runs.join(", "))
        }
    };
    format!("{text} · {next}")
}

impl Shell {
    pub(super) fn fill_forms(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        orbist_trace::skip!("Populates input entities from current settings for editing");
        if self.pages.tab == SettingsTab::Projects {
            let path = self.sources().projects_home();
            self.forms
                .destination
                .update(cx, |input, cx| input.set_value(path, window, cx));
            let key = self.sources().task_key();
            self.forms
                .task_key
                .update(cx, |input, cx| input.set_value(key, window, cx));
        }
        if let SettingsTab::ProjectPage(index) = self.pages.tab
            && let Some(settings) = self.sources().projects().into_iter().nth(index)
        {
            self.forms.cap.update(cx, |input, cx| {
                input.set_value(
                    settings
                        .cap
                        .map_or_else(String::new, |amount| amount.to_string()),
                    window,
                    cx,
                );
            });
            self.forms.rename.update(cx, |input, cx| {
                input.set_value(settings.project.name, window, cx);
            });
            self.forms.spec_path.update(cx, |input, cx| {
                input.set_value(settings.spec, window, cx);
            });
            self.forms.shared_instructions.update(cx, |input, cx| {
                input.set_value(settings.shared_instructions, window, cx);
            });
            self.forms.private_instructions.update(cx, |input, cx| {
                input.set_value(settings.private_instructions, window, cx);
            });
        }
        let SettingsTab::AutomationRule(index) = self.pages.tab else {
            return;
        };
        let Some(rule) = self.sources().rules().into_iter().nth(index) else {
            return;
        };
        let time = rule.schedule().1.to_owned();
        for (field, value) in [
            (&self.forms.what, rule.what),
            (&self.forms.only_if, rule.only_if),
            (&self.forms.time, time),
            (&self.forms.minutes, rule.minutes.to_string()),
        ] {
            field.update(cx, |input, cx| input.set_value(value, window, cx));
        }
    }

    fn rule_draft(&self, index: usize, cx: &Context<Self>) -> Option<(RuleDraft, bool)> {
        orbist_trace::skip!("Read draft rule fields into a canonical schedule draft");
        let rule = self.sources().rules().into_iter().nth(index)?;
        let read = |field: &Entity<InputState>| field.read(cx).value().trim().to_owned();
        let (frequency, _) = rule.schedule();
        let time = read(&self.forms.time);
        let draft = RuleDraft {
            when: crate::sources::format_schedule(frequency, &time),
            what: read(&self.forms.what),
            only_if: read(&self.forms.only_if),
            minutes: read(&self.forms.minutes).parse().unwrap_or(rule.minutes),
        };
        let dirty = draft.when != rule.when
            || draft.what != rule.what
            || draft.only_if != rule.only_if
            || draft.minutes != rule.minutes;
        Some((draft, dirty))
    }

    pub(super) fn drafted(&self, intent: &Intent, cx: &Context<Self>) -> Option<Intent> {
        orbist_trace::skip!("Drafted field contents remain private until submission");
        match intent {
            Intent::EditLimit(node, key, field) => Some(Intent::Limit(
                node.clone(),
                key,
                field.read(cx).value().trim().to_owned(),
            )),
            Intent::ManualPairing(address, fingerprint) => Some(Intent::ConfirmManualPairing(
                address.read(cx).value().trim().to_owned(),
                fingerprint.read(cx).value().trim().to_owned(),
            )),
            Intent::RenameDevice(name, field) | Intent::AddressDevice(name, field) => {
                let value = field.read(cx).value().trim().to_owned();
                let action = if matches!(intent, Intent::RenameDevice(..)) {
                    crate::sources::DeviceAction::Rename(value.clone())
                } else {
                    crate::sources::DeviceAction::ChangeAddress(value.clone())
                };
                (!value.is_empty()).then_some(Intent::Device(name.clone(), action))
            }
            Intent::RunHeavy(field) => {
                let command = field.read(cx).value().trim().to_owned();
                (!command.is_empty()).then_some(Intent::HeavyRun(command))
            }
            Intent::SetCap(index) => {
                orbist_trace::skip!("Parses unsigned ledger units before saving the project");
                self.forms
                    .cap
                    .read(cx)
                    .value()
                    .trim()
                    .parse()
                    .ok()
                    .map(|amount| Intent::Project(*index, ProjectChange::Cap(amount)))
            }
            Intent::RenameProject(index) => {
                let name = self.forms.rename.read(cx).value().trim().to_owned();
                (!name.is_empty()).then_some(Intent::Project(*index, ProjectChange::Rename(name)))
            }
            Intent::TagProject(index) => {
                let tag = self.forms.tag.read(cx).value().trim().to_owned();
                (!tag.is_empty()).then_some(Intent::Project(*index, ProjectChange::Tag(tag)))
            }
            Intent::SaveSpecPath(index) => {
                let path = self.forms.spec_path.read(cx).value().trim().to_owned();
                (!path.is_empty()).then_some(Intent::Project(*index, ProjectChange::SpecPath(path)))
            }
            Intent::PreviewRule(index) => {
                let (draft, _) = self.rule_draft(*index, cx)?;
                let zone = self.sources().rules().into_iter().nth(*index)?.zone;
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .ok()
                    .and_then(|elapsed| u64::try_from(elapsed.as_millis()).ok())
                    .unwrap_or_default();
                Some(Intent::ShowPreview(rule_preview(&draft, &zone, now)))
            }
            Intent::SaveRule(index) => {
                let (draft, _) = self.rule_draft(*index, cx)?;
                Some(Intent::Store(*index, draft))
            }
            Intent::TurnOn(index) => {
                let rule = self.sources().rules().into_iter().nth(*index)?;
                if !rule.can_turn_on() {
                    return None;
                }
                let (draft, dirty) = self.rule_draft(*index, cx)?;
                if dirty {
                    return Some(Intent::Store(*index, draft));
                }
                Some(Intent::Approve(*index, rule.declared()))
            }
            _ => None,
        }
    }

    fn save_account(&mut self, cx: &Context<Self>) -> Option<Intent> {
        orbist_trace::skip!("Account settings and labels stay out of traces");
        let (id, setting) = self.pages.account_edit.clone()?;
        let value = self.forms.account_value.read(cx).value().to_string();
        self.pages.settings_error = self.sources().configure_account(&id, setting, value).err();
        self.pages
            .settings_error
            .is_none()
            .then_some(Intent::CancelAccount)
    }

    fn save_secret(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        orbist_trace::skip!("Submit masked credentials only to local storage");
        let name = self.forms.secret_name.read(cx).value().trim().to_owned();
        let value = self.forms.secret_value.read(cx).value().to_string();
        if name.is_empty() || value.is_empty() {
            self.pages.settings_error = Some(tr!("Enter a secret name and value.").to_owned());
            return;
        }
        let result = self.sources().add_secret(&name, &value);
        if result.is_ok() {
            for field in [&self.forms.secret_name, &self.forms.secret_value] {
                field.update(cx, |input, cx| input.set_value("", window, cx));
            }
        }
        self.pages.settings_error = result.err();
    }

    fn replace_secret(
        &mut self,
        name: &str,
        usage: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        orbist_trace::skip!("The replacement never enters settings actions");
        let value = self.forms.replacement.read(cx).value();
        let result = if value.trim().is_empty() {
            Err(tr!("Enter a secret name and value.").to_owned())
        } else {
            self.sources().replace_secret(name, usage, &value)
        };
        self.pages.settings_error = result.err();
        if self.pages.settings_error.is_none() {
            self.forms
                .replacement
                .update(cx, |input, cx| input.set_value("", window, cx));
            self.pages.vault_notice = Some(tr!("Credential replaced").to_owned());
        }
    }

    fn save_system1_setup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        orbist_trace::skip!("Stores a System 1 key and enables optimization without tracing input");
        let key = self.forms.system1_key.read(cx).value().trim().to_owned();
        let Some(setup) = self.pages.system1_setup.clone() else {
            return;
        };
        let board = self.sources().models();
        let provider = &setup.provider;
        if !board.system1.as_ref().is_some_and(|s| {
            s.machine == setup.machine && s.project == setup.project && s.revision == setup.revision
        }) || !board.eligible_providers().any(|p| p == provider)
        {
            self.pages.system1_setup = None;
            self.pages.settings_error = Some(tr!("Choose an eligible provider first.").to_owned());
            self.forms
                .system1_key
                .update(cx, |input, cx| input.set_value("", window, cx));
            return;
        }
        if key.is_empty() {
            if let Some(active) = &mut self.pages.system1_setup {
                active.error = Some(tr!("Enter your API key to continue.").to_owned());
            }
            return;
        }
        if let Err(error) = self.sources().save_system1_token(&provider.key_name, &key) {
            if let Some(active) = &mut self.pages.system1_setup {
                active.error = Some(error);
            }
            return;
        }
        self.forms
            .system1_key
            .update(cx, |input, cx| input.set_value("", window, cx));
        match self.sources().edit_system1(&setup.pending_config) {
            Ok(()) => {
                self.pages.system1_setup = None;
                self.pages.settings_error = None;
            }
            Err(error) => {
                if let Some(active) = &mut self.pages.system1_setup {
                    active.error = Some(error);
                }
            }
        }
    }

    fn save_search_service(&mut self, cx: &mut Context<Self>) -> Option<Intent> {
        orbist_trace::skip!("Reads search service form fields without tracing secrets");
        let name = self
            .forms
            .search_provider
            .read(cx)
            .value()
            .trim()
            .to_owned();
        let endpoint = self
            .forms
            .search_endpoint
            .read(cx)
            .value()
            .trim()
            .to_owned();
        let api_key = self.forms.search_api_key.read(cx).value().trim().to_owned();
        if name.is_empty() {
            self.pages.settings_error = Some(tr!("Enter a service name.").to_owned());
            return None;
        }
        Some(Intent::ConfigureSearchService {
            name,
            endpoint,
            api_key: (!api_key.is_empty()).then_some(api_key),
        })
    }

    fn budget_entry(&mut self, intent: &Intent, window: &mut Window, cx: &mut Context<Self>) {
        orbist_trace::skip!("Handles inline budget editor field updates");
        match intent {
            Intent::EditBudget => {
                let current = self.sources().models().ask_above.unwrap_or_default();
                self.forms
                    .budget
                    .update(cx, |input, cx| input.set_value(current, window, cx));
            }
            Intent::CancelBudget | Intent::ClearBudget => {
                self.forms
                    .budget
                    .update(cx, |input, cx| input.set_value("", window, cx));
            }
            Intent::SaveBudget => {
                let raw = self.forms.budget.read(cx).value().trim().to_owned();
                match self.sources().set_budget(&raw) {
                    Ok(()) => {
                        self.pages.budget_editing = false;
                        self.pages.budget_error = None;
                        self.forms
                            .budget
                            .update(cx, |input, cx| input.set_value("", window, cx));
                    }
                    Err(error) => {
                        self.pages.budget_error = Some(error);
                    }
                }
            }
            _ => {}
        }
    }

    pub(super) fn secret_entry(
        &mut self,
        intent: &Intent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Intent> {
        orbist_trace::skip!("Reads transient credentials and clears the input");
        match intent {
            Intent::ReadCode(session, field) => {
                let code = field.read(cx).value().trim().to_owned();
                if code.is_empty() {
                    return None;
                }
                field.update(cx, |input, cx| input.set_value("", window, cx));
                Some(Intent::SignIn(crate::sources::SignIn::Submit(
                    session.clone(),
                    code,
                )))
            }
            Intent::EditAccount(..) | Intent::CancelAccount => {
                self.forms
                    .account_value
                    .update(cx, |input, cx| input.set_value("", window, cx));
                None
            }
            Intent::SaveAccount => self.save_account(cx),
            Intent::EditBudget
            | Intent::CancelBudget
            | Intent::ClearBudget
            | Intent::SaveBudget => {
                self.budget_entry(intent, window, cx);
                None
            }
            Intent::System1(_)
            | Intent::Close
            | Intent::Open(_)
            | Intent::System1CancelSetup
            | Intent::System1SetupProvider(_) => {
                self.forms
                    .system1_key
                    .update(cx, |input, cx| input.set_value("", window, cx));
                None
            }
            Intent::System1SaveAndEnable => {
                self.save_system1_setup(window, cx);
                None
            }
            Intent::CustomEndpoint(_) => {
                self.forms
                    .api_key
                    .update(cx, |input, cx| input.set_value("", window, cx));
                None
            }
            Intent::ConnectEndpoint => {
                let base = self.forms.base.read(cx).value().trim().to_owned();
                let key = self.forms.api_key.read(cx).value().to_string();
                let result = match self.pages.pi_provider {
                    Some(provider) => self.sources().pi_key(provider, key),
                    None => self.sources().custom_endpoint(&base, key),
                };
                if result.is_ok() {
                    self.forms
                        .api_key
                        .update(cx, |input, cx| input.set_value("", window, cx));
                }
                self.pages.vault_notice = Some(
                    result.map_or_else(|error| error, |()| tr!("Connected · key saved").into()),
                );
                None
            }
            Intent::Menu(menu) if menu.starts_with("replace-secret:") => {
                let opening = self.pages.menu.as_ref() != Some(menu);
                self.forms.replacement.update(cx, |input, cx| {
                    input.set_value("", window, cx);
                    if opening {
                        input.focus(window, cx);
                    }
                });
                self.pages.vault_notice = None;
                self.pages.settings_error = None;
                None
            }
            Intent::ReplaceSecret(name, usage) => {
                self.replace_secret(name, usage, window, cx);
                None
            }
            Intent::SaveSecret => {
                self.save_secret(window, cx);
                None
            }
            Intent::SaveSearchService => self.save_search_service(cx),
            Intent::CopySecret(name) => {
                if let Some(value) = self.sources().secret_value(name) {
                    cx.write_to_clipboard(ClipboardItem::new_string(value));
                }
                None
            }
            _ => None,
        }
    }

    pub(super) fn settings_key(
        &mut self,
        key: &str,
        typing: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        orbist_trace::skip!("Settings keyboard shortcut dispatch");
        if typing || !self.root_focus.contains_focused(window, cx) {
            return;
        }
        match (self.pages.tab, key) {
            (SettingsTab::Automation, "n") => self.run_setting(&Intent::NewRuleDraft, window, cx),
            (SettingsTab::Automation, "/") => {
                self.forms
                    .search
                    .update(cx, |input, cx| input.focus(window, cx));
            }
            (_, "/") => {
                self.forms
                    .settings_search
                    .update(cx, |input, cx| input.focus(window, cx));
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        fixture::FixtureWorkspace,
        ui::{self, Motion},
    };
    use std::rc::Rc;

    #[test]
    fn schedule_preview_uses_draft_time_and_zone() {
        orbist_trace::skip!("Test calendar previews with fixed fixture times");
        let draft = RuleDraft {
            when: "every day at 08:30".into(),
            what: "check status".into(),
            only_if: String::new(),
            minutes: 30,
        };
        let preview = rule_preview(&draft, "UTC", 1_735_689_600_000);
        assert!(preview.contains("2025-01-01 08:30 UTC"), "{preview}");
        assert!(preview.contains("2025-01-03 08:30 UTC"), "{preview}");
        let invalid = RuleDraft {
            when: "every day at 99:00".into(),
            ..draft
        };
        assert!(rule_preview(&invalid, "UTC", 1_735_689_600_000).contains("No occurrence found"));
    }

    #[gpui::test]
    fn media_draft_stays_for_same_kind_and_clears_for_another(cx: &mut gpui::TestAppContext) {
        orbist_trace::skip!("Exercise local draft isolation with fixture credentials");
        cx.update(ui::init);
        let (shell, cx) = cx.add_window_view(|window, cx| {
            Shell::new(
                Rc::new(FixtureWorkspace::sample()),
                Motion::Frozen(0.0),
                window,
                cx,
            )
        });
        cx.update(|window, cx| {
            shell.update(cx, |shell, cx| {
                shell.show_settings(SettingsTab::Models, window, cx);
                shell.run_setting(
                    &Intent::MediaForm(Some(orbist_protocol::MediaKind::Search)),
                    window,
                    cx,
                );
                shell
                    .forms
                    .search_api_key
                    .update(cx, |input, cx| input.set_value("sample-key", window, cx));
                shell.show_settings(SettingsTab::Usage, window, cx);
                shell.show_settings(SettingsTab::Models, window, cx);
                shell.run_setting(
                    &Intent::MediaForm(Some(orbist_protocol::MediaKind::Search)),
                    window,
                    cx,
                );
                assert_eq!(
                    shell.forms.search_api_key.read(cx).value().as_ref(),
                    "sample-key"
                );
                shell.run_setting(
                    &Intent::MediaForm(Some(orbist_protocol::MediaKind::Image)),
                    window,
                    cx,
                );
                assert!(shell.forms.search_api_key.read(cx).value().is_empty());
                shell
                    .forms
                    .api_key
                    .update(cx, |input, cx| input.set_value("sample-key", window, cx));
                shell
                    .forms
                    .secret_value
                    .update(cx, |input, cx| input.set_value("sample-key", window, cx));
                shell.run_setting(&Intent::WorkspaceSwitch("default".into()), window, cx);
                assert_eq!(shell.forms.api_key.read(cx).value().as_ref(), "sample-key");
                shell.run_setting(&Intent::WorkspaceSwitch("other".into()), window, cx);
                assert!(shell.forms.api_key.read(cx).value().is_empty());
                assert!(shell.forms.secret_value.read(cx).value().is_empty());
            });
        });
    }

    #[gpui::test]
    fn failed_custom_connection_keeps_draft_for_retry(cx: &mut gpui::TestAppContext) {
        orbist_trace::skip!("Exercise failed credential entry with a fixture key");
        cx.update(ui::init);
        let (shell, cx) = cx.add_window_view(|window, cx| {
            Shell::new(
                Rc::new(FixtureWorkspace::sample()),
                Motion::Frozen(0.0),
                window,
                cx,
            )
        });
        cx.update(|window, cx| {
            shell.update(cx, |shell, cx| {
                shell.forms.base.update(cx, |input, cx| {
                    input.set_value("https://example.invalid/v1", window, cx);
                });
                shell
                    .forms
                    .api_key
                    .update(cx, |input, cx| input.set_value("sample-key", window, cx));
                shell.secret_entry(&Intent::ConnectEndpoint, window, cx);
                assert_eq!(shell.pages.vault_notice.as_deref(), Some("Preview only"));
                assert_eq!(shell.forms.api_key.read(cx).value().as_ref(), "sample-key");
            });
        });
    }
}
