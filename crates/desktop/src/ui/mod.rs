pub(crate) mod boards;
pub use boards::localize_history_note;
mod card_figures;
mod card_parts;
mod cards;
mod chrome;
mod common;
mod device_scope;
mod dictation;
mod draw;
mod figures;
mod first_run;
mod forms;
mod general_page;
mod notifications;
pub mod probe;
mod provider;
mod search_panel;
mod settings_figures;
mod settings_page;
mod settings_scroll;
mod stage;
mod stages;
pub mod startup;
pub(crate) mod top_bar;
mod updates;
mod views;
mod voice;

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::FluentBuilder;
use gpui::{
    App, AppContext, Context, Entity, FocusHandle, Focusable, InteractiveElement, IntoElement,
    KeyBinding, KeyDownEvent, Keystroke, ModifiersChangedEvent, ParentElement, Render,
    ScrollHandle, Styled, Subscription, Window, WindowAppearance, actions, div, px,
};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::{Theme, ThemeMode};

use self::forms::Forms;
use self::notifications::{Severity, Topic};
use crate::cloud::Action as CloudAction;
use crate::sources::{AccountChange, ProjectChange, Visibility};
use orbist_protocol::cloud::SignInChoice;

use crate::card::{Card, Hotkey};
use crate::deck::{Answer, CardSize, CardView, Deck};
use crate::flows::{Event, Inbox, Scale};
use crate::keys::{Command, Keymap, primary_keystroke, reserved_action};
use crate::model::{Notice, PodSize, Workspace, fresh_notices};
use crate::pages::{self, Effect, Intent, PageState, SettingsTab};
use crate::search::{SearchEntry, search};
use crate::session::{Focus, Overlay, Panel, Session, Stage};
use crate::sources::SettingsSources;
use crate::theme;
use crate::tray::TrayAction;

actions!(
    orbist,
    [
        Open,
        RetryService,
        PreviousItem,
        NextItem,
        ListView,
        StackView,
        ConversationView,
    ]
);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Motion {
    Live,
    Frozen(f32),
}

const ROOT: &str = "Orbist";
const IN_INPUT: &str = "Orbist > Input";
pub(crate) const RETRY_KEY: &str = "alt-r";
pub(crate) const ALLOW_DESKTOP_KEY: &str = "alt-a";
pub(crate) const REFUSE_DESKTOP_KEY: &str = "alt-f";
pub(crate) const COPY_INVITE_KEY: &str = "alt-c";
pub(crate) const NEW_INVITE_KEY: &str = "alt-n";
pub(crate) const REVOKE_INVITE_KEY: &str = "alt-x";

pub(super) fn open_url(url: impl Into<String>, cx: &App) {
    orbist_trace::skip!("Offloads URL opening to a detached background task");
    let url = url.into();
    cx.background_spawn(async move {
        orbist_engine::execution::open_browser(&url);
    })
    .detach();
}

fn spelled(keystroke: &Keystroke) -> String {
    let modifiers = keystroke.modifiers;
    [
        (modifiers.control, "ctrl-"),
        (modifiers.platform, "cmd-"),
        (modifiers.alt, "alt-"),
        (modifiers.shift, "shift-"),
    ]
    .into_iter()
    .filter_map(|(held, name)| held.then_some(name))
    .chain([keystroke.key.as_str()])
    .collect()
}

fn bindings() -> Vec<KeyBinding> {
    orbist_trace::skip!("Only fixed navigation actions use the app keymap");
    let mut bindings = Vec::new();
    for context in [ROOT, IN_INPUT] {
        bindings.extend([
            KeyBinding::new("alt-1", ListView, Some(context)),
            KeyBinding::new("alt-2", StackView, Some(context)),
            KeyBinding::new("alt-3", ConversationView, Some(context)),
            KeyBinding::new(RETRY_KEY, RetryService, Some(context)),
        ]);
    }
    bindings.extend([
        KeyBinding::new("left", PreviousItem, Some(ROOT)),
        KeyBinding::new("right", NextItem, Some(ROOT)),
    ]);
    bindings
}

pub fn init(cx: &mut App) {
    gpui_component::init(cx);
    dress(None, cx);
    orbist_trace::skip!("Window shortcuts are installed when the shell opens");
    cx.bind_keys(bindings());
}

fn dress(window: Option<&mut Window>, cx: &mut App) {
    let mode = if theme::is_light() {
        ThemeMode::Light
    } else {
        ThemeMode::Dark
    };
    let size = Theme::global(cx).font_size;
    Theme::change(mode, window, cx);
    let shared = Theme::global_mut(cx);
    shared.font_size = size;
    shared.font_family = theme::sans().into();
    shared.mono_font_family = theme::mono().into();
    shared.colors.background = theme::void();
    shared.colors.foreground = theme::text();
    shared.colors.muted_foreground = theme::quiet();
    shared.colors.caret = theme::accent();
    shared.colors.ring = theme::accent_glow();
    shared.colors.title_bar = theme::void();
    shared.colors.title_bar_border = theme::hairline();
    shared.colors.selection = theme::accent_fill();
}

pub const CLOCK_FPS: f32 = 30.0;

#[derive(Clone, Copy, Debug)]
pub enum Change {
    Grew { from: f32, revision: u32 },
    Landed { from: (f32, f32), revision: u32 },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskRequest {
    project: String,
    query: String,
}

#[derive(Clone, Debug)]
pub struct Views {
    record_tab: usize,
    browser_control: bool,
    cards_only: bool,
    speed: usize,
    key_row: Command,
    no_panel_slot: bool,
    board: BoardFilter,
    frame: Frame,
    pub(crate) knowledge_tab: usize,
    pub(crate) sandbox: crate::flows::Sandbox,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Frame {
    #[default]
    Fitted,
    Expanded,
}

#[derive(Clone, Debug, Default)]
struct BoardFilter {
    view: usize,
    all: bool,
    tag: Option<String>,
}

impl Default for Views {
    fn default() -> Self {
        orbist_trace::skip!("Initializes default UI stage, panel, and preview sandbox state");
        Self {
            record_tab: 0,
            browser_control: false,
            no_panel_slot: false,
            board: BoardFilter::default(),
            frame: Frame::default(),
            cards_only: false,
            speed: 2,
            key_row: Command::Search,
            knowledge_tab: 1,
            sandbox: crate::flows::Sandbox::new(&["set speed"]),
        }
    }
}

pub struct Shell {
    talk: voice::Talk,
    dictation: dictation::Dictation,
    updates: updates::Updates,
    views: Views,
    workspace: Rc<dyn Workspace>,
    session: Session,
    motion: Motion,
    provider: provider::Cloud,
    composer: Entity<InputState>,
    browser_task: String,
    browser_page: Option<orbist_protocol::local::BrowserFrame>,
    browser_field: Entity<InputState>,
    browser_password: Entity<InputState>,
    steering: Entity<InputState>,
    steer_target: Option<String>,
    joining: Joining,
    query: Entity<InputState>,
    root_focus: FocusHandle,
    recovery_title_focus: FocusHandle,
    recovery_ui: RecoveryUiState,
    toolbar: top_bar::Toolbar,
    selected_result: usize,
    results_scroll: ScrollHandle,
    settings_scroll: ScrollHandle,
    settings_reveal: Rc<std::cell::Cell<bool>>,
    deck: Deck,
    reply: Entity<InputState>,
    pub(crate) collapsed_sides: [bool; 2],
    keymap: Keymap,
    hint_timer: Option<gpui::Task<()>>,
    pub(crate) revealed: gpui::Modifiers,
    recall: Option<(usize, String)>,
    scope: device_scope::Scope,
    pages: PageState,
    configuration: crate::configuration::State,
    desktop_request: std::cell::Cell<Option<orbist_protocol::DesktopRequest>>,
    project_error: Option<String>,
    picked_project: Option<(String, Option<String>)>,
    new_folder: Entity<InputState>,
    new_goal: Entity<InputState>,
    wording: Entity<InputState>,
    pub(crate) forms: Forms,
    recording: Option<Command>,
    key_test_mode: bool,
    key_test_result: Option<String>,
    key_cleaned_notice: Option<String>,
    key_cleaned_shown: bool,
    appearance_undo: Option<(Intent, crate::sources::Appearance)>,
    pub(super) themes_dir_override: Option<std::path::PathBuf>,
    pub(super) themes_catalog: crate::themes::ThemeCatalog,
    pub(super) theme_notice: Option<String>,
    theme_builder: Option<boards::ThemeBuilder>,
    collision: Option<(Command, String, Option<Command>)>,
    scale: Scale,
    inbox: Inbox,
    notice: Option<String>,
    notifications: notifications::Stack,
    zoom: u16,
    missing: HashSet<String>,
    expanded_commands: HashSet<String>,
    left_canvas: HashSet<String>,
    changes: HashMap<String, Change>,
    revision: u32,
    resumed: bool,
    found: Vec<String>,
    cleanup_dialog: Option<CleanupDialog>,
    _subscriptions: Vec<Subscription>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CleanupOption {
    StopProcess,
    ForgetSession,
    CloseTask,
    DeleteHistory,
    ConfirmDeleteHistory,
}

pub struct CleanupDialog {
    pub task: String,
    pub title: String,
    pub preview: crate::model::SessionCleanupPreview,
    pub options: orbist_protocol::SessionCleanupOptions,
    pub error: Option<String>,
}

impl CleanupDialog {
    fn can_confirm(&self) -> bool {
        orbist_trace::skip!("Mirror engine eligibility before enabling session cleanup");
        orbist_engine::work::plan_session_cleanup(orbist_engine::work::SessionCleanupInput {
            running: self.preview.running,
            pinned: self.preview.pinned,
            has_dependents: self.preview.has_dependents,
            remote_assigned: self.preview.remote_worker.is_some(),
            remote_offline: self.preview.remote_offline,
            options: self.options,
        })
        .is_ok()
    }
}

fn restored(
    workspace: &dyn Workspace,
    composer: &Entity<InputState>,
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> (Session, bool) {
    let mut session = Session::new(workspace);
    let resume = workspace.resume();
    let resumed = resume.is_some();
    if let Some(resume) = resume {
        session.resume(resume);
    }
    let draft = session.draft().to_owned();
    composer.update(cx, |composer, cx| composer.set_value(draft, window, cx));
    (session, resumed)
}

#[derive(PartialEq)]
pub(super) enum RecoveryCheck {
    Checking,
    Finished,
}

#[derive(Default)]
pub(super) struct RecoveryUiState {
    pub details_open: bool,
    pub chooser_open: bool,
    pub selected_backup: Option<crate::model::RecoveryBackup>,
    pub status: Option<String>,
    pub update_check: Option<RecoveryCheck>,
    pub copied: bool,
    pub focused_for: Option<String>,
}

pub(crate) struct Joining {
    pub(crate) link: Entity<InputState>,
    pub(crate) error: Option<String>,
    _entered: Subscription,
}

impl Joining {
    fn new(window: &mut Window, cx: &mut Context<Shell>) -> Self {
        let link = hinted("orbist://home?…", window, cx);
        let entered = cx.subscribe_in(&link, window, |shell, _, event, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                shell.connect_home(window, cx);
            }
        });
        Self {
            link,
            error: None,
            _entered: entered,
        }
    }
}

fn load_themes(folder: Option<&std::path::Path>) -> crate::themes::ThemeCatalog {
    orbist_trace::skip!("Reads the theme folder; choosing a theme records the change");
    folder.map_or_else(
        || crate::themes::load_dir(&crate::themes::themes_dir()),
        crate::themes::load_dir,
    )
}

fn hinted(text: &'static str, window: &mut Window, cx: &mut Context<Shell>) -> Entity<InputState> {
    cx.new(|cx| InputState::new(window, cx).placeholder(text))
}

impl Shell {
    pub fn new(
        workspace: Rc<dyn Workspace>,
        motion: Motion,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        orbist_trace::skip!("Shell construction initializes view state before user actions");
        crate::locale::choose(&workspace.sources().appearance().language);
        let composer = hinted("", window, cx);
        let steering = hinted(tr!("Message to crewmate"), window, cx);
        let query = hinted(tr!("Search commands, cards and settings"), window, cx);
        let reply = hinted(tr!("Reply to your first mate…"), window, cx);
        let forms = Forms::new(window, cx);
        let mut subscriptions = forms.watch(window, cx);
        let id = window.window_handle();
        let shortcut = cx.listener(Self::shortcut);
        subscriptions.extend([
            cx.subscribe_in(&steering, window, Self::steer_event),
            cx.intercept_keystrokes(move |event, window, cx| {
                if window.window_handle() == id {
                    shortcut(event, window, cx);
                }
            }),
            cx.observe_window_activation(window, |shell, window, cx| {
                if !window.is_window_active() {
                    shell.hide_hints(cx);
                }
            }),
            cx.observe_window_appearance(window, Shell::apply_theme),
            cx.subscribe_in(&reply, window, Self::reply_event),
            cx.subscribe_in(&composer, window, Self::composer_event),
            cx.subscribe_in(&query, window, Self::query_event),
        ]);
        let themes_dir_override = workspace.sources().themes_dir();
        let (session, resumed) = restored(workspace.as_ref(), &composer, window, cx);
        let mut shell = Self {
            talk: voice::Talk::default(),
            dictation: dictation::Dictation::new(window, cx),
            updates: updates::Updates::default(),
            views: Views::default(),
            collapsed_sides: workspace.collapsed_sides(),
            keymap: workspace.keymap(),
            hint_timer: None,
            revealed: gpui::Modifiers::none(),
            key_cleaned_notice: workspace.take_keymap_notice(),
            workspace,
            session,
            motion,
            provider: provider::Cloud::default(),
            composer,
            browser_task: String::new(),
            browser_page: None,
            browser_field: hinted(tr!("Site URL or page input"), window, cx),
            browser_password: cx.new(|cx| InputState::new(window, cx).masked(true)),
            steering,
            steer_target: None,
            joining: Joining::new(window, cx),
            query,
            root_focus: cx.focus_handle(),
            recovery_title_focus: cx.focus_handle(),
            recovery_ui: RecoveryUiState::default(),
            toolbar: top_bar::Toolbar::new(cx),
            selected_result: 0,
            results_scroll: ScrollHandle::new(),
            settings_scroll: ScrollHandle::new(),
            settings_reveal: Rc::new(std::cell::Cell::new(false)),
            deck: Deck::default(),
            reply,
            recall: None,
            scope: device_scope::Scope::default(),
            pages: PageState::default(),
            configuration: crate::configuration::State::default(),
            desktop_request: std::cell::Cell::default(),
            project_error: None,
            picked_project: None,
            new_folder: hinted("~/work/project", window, cx),
            new_goal: hinted(tr!("What it is for"), window, cx),
            wording: hinted(tr!("Reword it before you approve"), window, cx),
            forms,
            recording: None,
            key_test_mode: false,
            key_test_result: None,
            key_cleaned_shown: false,
            appearance_undo: None,
            themes_catalog: load_themes(themes_dir_override.as_deref()),
            themes_dir_override,
            theme_notice: None,
            theme_builder: None,
            collision: None,
            scale: Scale::Percent(100),
            inbox: Inbox::default(),
            notice: None,
            notifications: notifications::Stack::new(window, cx),
            zoom: 100,
            missing: HashSet::new(),
            expanded_commands: HashSet::new(),
            left_canvas: HashSet::new(),
            changes: HashMap::new(),
            revision: 0,
            resumed,
            found: Vec::new(),
            cleanup_dialog: None,
            _subscriptions: subscriptions,
        };
        shell.apply_appearance(window, cx);
        shell.start_theme_watcher(cx);
        shell
    }

    fn reply_event(
        &mut self,
        state: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        orbist_trace::skip!("Card replies trace when the deck records them");
        match event {
            InputEvent::Change => {
                if let Some(card) = self.current_card() {
                    let draft = state.read(cx).value().to_string();
                    self.deck.set_draft(&card.id, draft);
                }
            }
            InputEvent::PressEnter { .. } => {
                if let Some(card) = self.current_card()
                    && self.deck.reply(&card)
                {
                    self.record(&card);
                    self.root_focus.focus(window, cx);
                }
                cx.notify();
            }
            InputEvent::Focus | InputEvent::Blur => {}
        }
    }

    fn apply_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        orbist_trace::skip!("Applies active built-in or custom palette and font look");
        let appearance = self.sources().appearance();
        let chosen = appearance.theme;
        theme::set_look(theme::Look {
            app: appearance.app_font,
            reading: appearance.reading_font,
            code: appearance.code_font,
            style: appearance.style,
        });
        let system_light = matches!(
            window.appearance(),
            WindowAppearance::Light | WindowAppearance::VibrantLight
        );
        let (palette, notice) = match appearance.custom_theme.as_deref() {
            Some(slug) => {
                if let Some(custom) = self.themes_catalog.find(slug) {
                    (custom.palette, None)
                } else if let Some(err) = self.themes_catalog.error_for(slug) {
                    (
                        crate::themes::DARK_PALETTE,
                        Some(tr!(
                            "Theme '{name}' is invalid ({reason}). Using Dark instead.",
                            name = err.slug,
                            reason = err.reason
                        )),
                    )
                } else {
                    (
                        crate::themes::DARK_PALETTE,
                        Some(tr!(
                            "Theme '{name}' was not found. Using Dark instead.",
                            name = slug
                        )),
                    )
                }
            }
            None => (crate::themes::resolve_built_in(chosen, system_light), None),
        };
        self.theme_notice = notice;
        theme::set_palette(palette);
        dress(Some(window), cx);
        window.refresh();
        cx.notify();
    }

    pub(super) fn themes_dir(&self) -> std::path::PathBuf {
        orbist_trace::skip!("Resolves active themes folder with optional test override");
        self.themes_dir_override
            .clone()
            .unwrap_or_else(crate::themes::themes_dir)
    }

    pub fn set_themes_dir(
        &mut self,
        dir: std::path::PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        orbist_trace::skip!("Configures an isolated themes directory and reloads it");
        self.themes_dir_override = Some(dir);
        self.reload_themes(window, cx);
    }

    pub fn reload_themes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        orbist_trace::skip!("Reloads theme files from disk without restarting");
        let dir = self.themes_dir();
        self.themes_catalog = crate::themes::load_dir(&dir);
        self.apply_theme(window, cx);
    }

    fn start_theme_watcher(&self, cx: &mut Context<Self>) {
        orbist_trace::skip!("Polls theme folder signature so hand-edited themes reload live");
        let dir = self.themes_dir();
        cx.spawn(async move |shell, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(2))
                    .await;
                let keep_going = shell
                    .update(cx, |shell, cx| {
                        let current_dir = shell.themes_dir();
                        let target_dir = if current_dir == dir {
                            &dir
                        } else {
                            &current_dir
                        };
                        let sig = crate::themes::dir_signature(target_dir);
                        if sig != shell.themes_catalog.signature {
                            shell.themes_catalog = crate::themes::load_dir(target_dir);
                            let appearance = shell.sources().appearance();
                            if let Some(slug) = appearance.custom_theme.as_deref() {
                                if let Some(custom) = shell.themes_catalog.find(slug) {
                                    theme::set_palette(custom.palette);
                                    shell.theme_notice = None;
                                } else if let Some(err) = shell.themes_catalog.error_for(slug) {
                                    theme::set_palette(crate::themes::DARK_PALETTE);
                                    shell.theme_notice = Some(tr!(
                                        "Theme '{name}' is invalid ({reason}). Using Dark instead.",
                                        name = err.slug,
                                        reason = err.reason
                                    ));
                                } else {
                                    theme::set_palette(crate::themes::DARK_PALETTE);
                                    shell.theme_notice = Some(tr!(
                                        "Theme '{name}' was not found. Using Dark instead.",
                                        name = slug
                                    ));
                                }
                                dress(None, cx);
                            }
                            cx.notify();
                        }
                    })
                    .is_ok();
                if !keep_going {
                    return;
                }
            }
        })
        .detach();
    }

    pub(super) fn sync_theme_draft(&mut self, cx: &mut Context<Self>) {
        orbist_trace::skip!("Mirrors theme builder input fields into the live draft preview");
        let Some(builder) = &mut self.theme_builder else {
            return;
        };
        builder.draft.name = self.forms.theme_name.read(cx).value().to_string();
        builder.draft.background = self.forms.theme_bg.read(cx).value().to_string();
        builder.draft.surface = self.forms.theme_surface.read(cx).value().to_string();
        builder.draft.raised = self.forms.theme_raised.read(cx).value().to_string();
        builder.draft.text = self.forms.theme_text.read(cx).value().to_string();
        builder.draft.muted = self.forms.theme_muted.read(cx).value().to_string();
        builder.draft.accent = self.forms.theme_accent.read(cx).value().to_string();
        builder.draft.danger = self.forms.theme_danger.read(cx).value().to_string();
        builder.draft.hairline = self.forms.theme_hairline.read(cx).value().to_string();
        builder.error = None;
        cx.notify();
    }

    fn load_theme_into_forms(
        &self,
        seed: &crate::themes::ThemeSeed,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        orbist_trace::skip!("Fills theme builder form inputs from a ThemeSeed");
        let pairs = [
            (&self.forms.theme_name, &seed.name),
            (&self.forms.theme_bg, &seed.background),
            (&self.forms.theme_surface, &seed.surface),
            (&self.forms.theme_raised, &seed.raised),
            (&self.forms.theme_text, &seed.text),
            (&self.forms.theme_muted, &seed.muted),
            (&self.forms.theme_accent, &seed.accent),
            (&self.forms.theme_danger, &seed.danger),
            (&self.forms.theme_hairline, &seed.hairline),
        ];
        for (field, value) in pairs {
            let value = value.clone();
            field.update(cx, |input, cx| input.set_value(value, window, cx));
        }
    }

    fn save_custom_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        orbist_trace::skip!("Validates and saves the custom theme draft to disk");
        let Some(builder) = self.theme_builder.clone() else {
            return;
        };
        let dir = self.themes_dir();
        let name = builder.draft.name.clone();
        let result = match builder.editing_slug.as_deref() {
            Some(old_slug) => match crate::themes::sanitize_slug(&name) {
                Ok(slug) if slug == old_slug => {
                    crate::themes::save_theme(&dir, &name, &builder.draft).map(|(saved, _)| saved)
                }
                Ok(_) => {
                    crate::themes::save_theme(&dir, &name, &builder.draft).map(|(saved, _)| {
                        if let Err(err) = crate::themes::delete_theme(&dir, old_slug) {
                            orbist_trace::err!("Could not remove renamed theme: {err}");
                        }
                        saved
                    })
                }
                Err(err) => Err(err),
            },
            None => crate::themes::save_theme(&dir, &name, &builder.draft).map(|(saved, _)| saved),
        };
        match result {
            Ok(slug) => {
                self.themes_catalog = crate::themes::load_dir(&dir);
                let mut appearance = self.sources().appearance();
                appearance.custom_theme = Some(slug);
                self.sources().set_appearance(appearance);
                self.theme_builder = None;
                self.apply_theme(window, cx);
            }
            Err(err) => {
                if let Some(state) = &mut self.theme_builder {
                    state.error = Some(err);
                }
                cx.notify();
            }
        }
    }

    fn delete_custom_theme(&mut self, slug: &str, window: &mut Window, cx: &mut Context<Self>) {
        orbist_trace::skip!("Deletes a custom theme file and falls back to Dark if active");
        let dir = self.themes_dir();
        match crate::themes::delete_theme(&dir, slug) {
            Ok(()) => {
                self.themes_catalog = crate::themes::load_dir(&dir);
                let mut appearance = self.sources().appearance();
                if appearance.custom_theme.as_deref() == Some(slug) {
                    appearance.custom_theme = None;
                    appearance.theme = 0;
                    self.sources().set_appearance(appearance);
                }
                if self
                    .theme_builder
                    .as_ref()
                    .and_then(|b| b.editing_slug.as_deref())
                    == Some(slug)
                {
                    self.theme_builder = None;
                }
                self.apply_theme(window, cx);
            }
            Err(err) => {
                self.theme_notice = Some(err);
                cx.notify();
            }
        }
    }

    fn ask_edit_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        orbist_trace::skip!("Sends the active theme file path through ask_setting");
        let path_hint = self
            .theme_builder
            .as_ref()
            .and_then(|b| b.editing_slug.as_deref())
            .map_or_else(
                || self.themes_dir().display().to_string(),
                |slug| {
                    self.themes_dir()
                        .join(format!("{slug}.toml"))
                        .display()
                        .to_string()
                },
            );
        let prompt = tr!("Edit the theme file at {path}", path = path_hint);
        let intent = self.ask_setting(prompt);
        if matches!(intent, Intent::NeedsAccount) {
            let message =
                tr!("Connect an account in Intelligence → Accounts to ask a crewmate.").to_owned();
            self.notice = Some(message.clone());
            if let Some(state) = &mut self.theme_builder {
                state.error = Some(message);
            }
            cx.notify();
        } else {
            self.apply_setting(&intent, window, cx);
        }
    }

    fn handle_theme_intent(
        &mut self,
        intent: &Intent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        orbist_trace::skip!("Handles theme builder and custom theme actions");
        match intent {
            Intent::OpenThemeBuilder(editing) => {
                let (slug, seed) = match editing
                    .as_deref()
                    .and_then(|slug| self.themes_catalog.find(slug))
                {
                    Some(custom) => (Some(custom.slug.clone()), custom.seed.clone()),
                    None => (
                        None,
                        crate::themes::seed_from_palette(tr!("My Theme"), theme::active_palette()),
                    ),
                };
                self.load_theme_into_forms(&seed, window, cx);
                self.theme_builder = Some(boards::ThemeBuilder {
                    editing_slug: slug,
                    draft: seed,
                    error: None,
                });
                cx.notify();
                true
            }
            Intent::CloseThemeBuilder => {
                self.theme_builder = None;
                cx.notify();
                true
            }
            Intent::ToggleThemeBase => {
                if let Some(builder) = &mut self.theme_builder {
                    builder.draft.light = !builder.draft.light;
                    cx.notify();
                }
                true
            }
            Intent::SaveCustomTheme => {
                self.save_custom_theme(window, cx);
                true
            }
            Intent::RenameCustomTheme(slug) => {
                if let Some(custom) = self.themes_catalog.find(slug).cloned() {
                    self.load_theme_into_forms(&custom.seed, window, cx);
                    self.theme_builder = Some(boards::ThemeBuilder {
                        editing_slug: Some(custom.slug),
                        draft: custom.seed,
                        error: None,
                    });
                    cx.notify();
                }
                true
            }
            Intent::DuplicateCustomTheme(slug) => {
                let dir = self.themes_dir();
                match crate::themes::duplicate_theme(&dir, slug) {
                    Ok(copy_slug) => {
                        self.themes_catalog = crate::themes::load_dir(&dir);
                        let mut appearance = self.sources().appearance();
                        appearance.custom_theme = Some(copy_slug);
                        self.sources().set_appearance(appearance);
                        self.apply_theme(window, cx);
                    }
                    Err(err) => {
                        self.theme_notice = Some(err);
                        cx.notify();
                    }
                }
                true
            }
            Intent::DeleteCustomTheme(slug) => {
                self.delete_custom_theme(slug, window, cx);
                true
            }
            Intent::OpenThemesFolder => {
                let dir = self.themes_dir();
                if let Err(err) = std::fs::create_dir_all(&dir) {
                    orbist_trace::err!("Could not create themes folder: {err}");
                }
                open_url(format!("file://{}", dir.display()), cx);
                true
            }
            Intent::AskEditTheme => {
                self.ask_edit_theme(window, cx);
                true
            }
            _ => false,
        }
    }

    pub fn refresh_locale(&self, window: &mut Window, cx: &mut Context<Self>) {
        orbist_trace::skip!("Refreshes cached placeholders after a locale change");
        self.forms.translate_placeholders(window, cx);
        self.dictation.refresh_locale(window, cx);
    }

    fn apply_appearance(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        orbist_trace::skip!("Restoring saved appearance during shell initialization");
        self.apply_theme(window, cx);
        self.set_scale(
            Scale::Percent(self.sources().appearance().scale.clamp(64, 150)),
            window,
            cx,
        );
        self.apply_card_size();
        cx.set_reduce_motion(
            self.toolbar.system_reduced || self.sources().appearance().reduced_motion,
        );
    }

    fn apply_card_size(&mut self) {
        let chosen = self.sources().appearance().card_size;
        if let Some(size) = CardSize::ALL.get(chosen) {
            self.deck.set_size(*size);
        }
    }

    #[must_use]
    pub fn session(&self) -> &Session {
        &self.session
    }

    #[must_use]
    pub fn composer_text(&self, cx: &App) -> String {
        self.composer.read(cx).value().to_string()
    }

    #[must_use]
    pub fn composer_is_focused(&self, window: &Window, cx: &App) -> bool {
        self.composer.focus_handle(cx).is_focused(window)
    }

    #[must_use]
    pub fn settings_tab(&self) -> SettingsTab {
        orbist_trace::skip!("Reads the open settings page");
        self.pages.tab
    }

    #[must_use]
    pub fn settings_scroll_state(&self) -> (gpui::Point<gpui::Pixels>, gpui::Bounds<gpui::Pixels>) {
        orbist_trace::skip!("Read-only viewport state for keyboard scroll tests");
        (self.settings_scroll.offset(), self.settings_scroll.bounds())
    }

    #[must_use]
    pub fn selected_cloud_provider(&self) -> Option<&'static str> {
        orbist_trace::skip!("Reads selected cloud provider for the active mate");
        self.provider.selected_for(self.session.active())
    }

    pub(super) fn composer_input(&self, cx: &Context<Self>) -> gpui::Div {
        orbist_trace::skip!("Render a localized, ellipsized hint without changing typed input");
        let hint = tr!("Ask your first mate…");
        probe::note("composer-input");
        div()
            .relative()
            .flex_1()
            .min_w_0()
            .text_size(common::size_of(13.5))
            .debug_selector(|| "composer-input".to_owned())
            .children(self.composer.read(cx).value().is_empty().then(|| {
                div()
                    .absolute()
                    .top(px(0.))
                    .left(px(0.))
                    .size_full()
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .overflow_hidden()
                    .child(
                        div()
                            .w_full()
                            .min_w_0()
                            .text_ellipsis()
                            .text_color(theme::quiet())
                            .when_some(probe::text(hint), |el, selector| {
                                el.debug_selector(move || selector)
                            })
                            .child(hint),
                    )
            }))
            .child(
                Input::new(&self.composer)
                    .appearance(false)
                    .aria_label(tr!("give your first mate a task, or press Alt+M to talk")),
            )
    }

    #[must_use]
    pub fn placement_choice_color(&self, provider: Option<&'static str>) -> gpui::Hsla {
        orbist_trace::skip!("Pure theme color lookup for composer placement buttons");
        provider::choice_color(self.selected_cloud_provider(), provider)
    }

    #[cfg(feature = "snapshot")]
    pub(crate) fn select_cloud_provider(
        &mut self,
        provider: Option<&'static str>,
        cx: &mut Context<Self>,
    ) {
        orbist_trace::skip!("Snapshot helper selects a composer placement choice");
        self.provider.select(self.session.active(), provider);
        cx.notify();
    }

    #[must_use]
    pub fn window_is_focused(&self, window: &Window) -> bool {
        orbist_trace::skip!("Reads whether the window root holds keyboard focus");
        self.root_focus.is_focused(window)
    }

    pub fn open_overlay(&mut self, overlay: Overlay, window: &mut Window, cx: &mut Context<Self>) {
        if self.session.in_first_run() {
            return;
        }
        match &overlay {
            Overlay::Search => {
                self.selected_result = 0;
                self.query
                    .update(cx, |query, cx| query.set_value("", window, cx));
            }
            Overlay::Cards => {
                let cards = self.cards();
                let position = self.deck.position(&cards);
                self.deck.select(&cards, position);
                self.load_reply(window, cx);
            }
            Overlay::Settings => {
                self.fill_dictation(window, cx);
                self.pages.tab = SettingsTab::General;
            }
            Overlay::TaskDetail(_) => {}
            Overlay::Connect => {
                self.joining.error = None;
            }
        }
        orbist_trace::event!(
            "desktop.overlay_opened",
            "overlay": overlay.as_ref(),
            "task": if let Overlay::TaskDetail(task) = &overlay { Some(task) } else { None }
        );
        self.session.open(overlay);
        self.sync_focus(window, cx);
    }

    pub fn open_cleanup_dialog(&mut self, task: String, cx: &mut Context<Self>) {
        orbist_trace::event!("desktop.cleanup_dialog_opened", "task": &task);
        let title = self
            .workspace
            .first_mates()
            .iter()
            .flat_map(|mate| mate.crew.iter())
            .find(|crew| crew.key == task)
            .map_or_else(|| task.clone(), |crew| format!("{task} · {}", crew.title));
        let preview = match self.workspace.preview_clean_session(&task) {
            Ok(preview) => preview,
            Err(error) => {
                self.set_notice(Some(error), cx);
                return;
            }
        };
        self.cleanup_dialog = Some(CleanupDialog {
            task,
            title,
            preview,
            options: orbist_protocol::SessionCleanupOptions::default(),
            error: None,
        });
        cx.notify();
    }

    pub fn toggle_cleanup_option(&mut self, option: CleanupOption, cx: &mut Context<Self>) {
        orbist_trace::skip!("Toggles a checkbox in the session cleanup confirmation dialog");
        if let Some(dialog) = &mut self.cleanup_dialog {
            match option {
                CleanupOption::StopProcess => {
                    dialog.options.stop_process = !dialog.options.stop_process;
                }
                CleanupOption::ForgetSession => {
                    dialog.options.forget_session = !dialog.options.forget_session;
                }
                CleanupOption::CloseTask => {
                    dialog.options.close_task = !dialog.options.close_task;
                }
                CleanupOption::DeleteHistory => {
                    dialog.options.delete_history = !dialog.options.delete_history;
                    if !dialog.options.delete_history {
                        dialog.options.delete_history_confirmed = false;
                    }
                }
                CleanupOption::ConfirmDeleteHistory => {
                    dialog.options.delete_history_confirmed =
                        !dialog.options.delete_history_confirmed;
                }
            }
            dialog.error = None;
            cx.notify();
        }
    }

    pub fn stop_from_cleanup_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        orbist_trace::event!("desktop.cleanup_dialog_devices");
        self.cleanup_dialog = None;
        self.show_settings(SettingsTab::Devices, window, cx);
    }

    pub fn close_cleanup_dialog(&mut self, cx: &mut Context<Self>) {
        orbist_trace::skip!("Closes the session cleanup dialog without applying changes");
        self.cleanup_dialog = None;
        cx.notify();
    }

    pub fn confirm_cleanup_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dialog) = &mut self.cleanup_dialog else {
            return;
        };
        if !dialog.can_confirm() {
            return;
        }
        let task = dialog.task.clone();
        let options = dialog.options;
        match self.workspace.clean_session(&task, options) {
            Ok(result) => {
                orbist_trace::event!(
                    "desktop.cleanup_dialog_confirmed",
                    "task": &task,
                    "deleted_history": result.history_deleted,
                    "queued_remote": result.queued_remote.is_some(),
                );
                self.cleanup_dialog = None;
                if result.closed || result.history_deleted {
                    self.left_canvas.insert(task);
                    self.dismiss(window, cx);
                }
                self.refresh(window, cx);
                self.notice = Some(if !result.unresolved_pids.is_empty() {
                    let pids = result
                        .unresolved_pids
                        .iter()
                        .map(u32::to_string)
                        .collect::<Vec<_>>()
                        .join(", ");
                    tr!(
                        "Could not stop processes {pids}. Check them on the worker.",
                        pids = pids
                    )
                } else if result.history_deleted {
                    tr!("Session cleaned up and history deleted").to_owned()
                } else if result.queued_remote.is_some() {
                    tr!("Session cleaned up; remote process stop queued for reconnect").to_owned()
                } else {
                    tr!("Session cleaned up").to_owned()
                });
                cx.notify();
            }
            Err(error) => {
                orbist_trace::event!(
                    "desktop.cleanup_dialog_refused",
                    "task": &task,
                );
                if let Some(dialog) = &mut self.cleanup_dialog {
                    dialog.error = Some(error);
                }
                cx.notify();
            }
        }
    }

    pub fn cleanup_dialog_open(&self) -> bool {
        orbist_trace::skip!("Read-only accessor for cleanup dialog visibility in tests");
        self.cleanup_dialog.is_some()
    }

    pub fn dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.cleanup_dialog.is_some() {
            self.close_cleanup_dialog(cx);
            return;
        }
        if self.session.in_first_run() && !self.connects_first_run() {
            self.account_choice(SignInChoice::Skip, window, cx);
            return;
        }
        if self.session.overlay() == Some(&Overlay::Settings) {
            if self.close_scope_menu(cx) {
                return;
            }
            if self.pages.menu.as_deref() == Some(pages::PHONE_DIALOG) {
                self.pages.menu = None;
                self.sync_focus(window, cx);
                return;
            }
            if self.pages.tab == SettingsTab::Automation && self.pages.rule.draft.is_some() {
                self.run_setting(&Intent::BackFromRuleDraft, window, cx);
                return;
            }
            let back = match self.pages.tab {
                SettingsTab::PersonalCloud
                    if self.pages.cloud.selected.is_some()
                        || self.pages.cloud.preview.is_some()
                        || self.pages.cloud.account
                        || self.pages.cloud.plan.is_some() =>
                {
                    Some(SettingsTab::PersonalCloud)
                }
                tab => tab.parent(),
            };
            if let Some(tab) = back {
                self.run_setting(&Intent::Open(tab), window, cx);
                return;
            }
        }
        self.recording = None;
        self.key_test_mode = false;
        if self.session.overlay() == Some(&Overlay::Settings)
            && self.pages.tab == SettingsTab::Keyboard
            && self.key_cleaned_shown
        {
            self.key_cleaned_notice = None;
        }
        self.pages.cloud.exported_kit = None;
        self.forms
            .recovery_kit
            .update(cx, |input, cx| input.set_value("", window, cx));
        if self.pages.menu.take().is_some() {
            cx.notify();
            return;
        }
        if let Some(overlay) = self.session.overlay() {
            if *overlay == Overlay::Settings {
                settings_scroll::clear_page(cx);
            }
            orbist_trace::event!(
                "desktop.overlay_dismissed",
                "overlay": overlay.as_ref()
            );
        }
        self.session.dismiss();
        self.session.repair_focus(self.workspace.as_ref());
        self.sync_focus(window, cx);
    }

    pub fn activate(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.session.active() != id {
            orbist_trace::event!("desktop.mate_selected", "mate": id);
        }
        self.session.activate(id);
        self.remember_view();
        self.show_first_mate(window, cx);
    }

    pub fn recovery_title_is_focused(&self, window: &Window) -> bool {
        orbist_trace::skip!("Reads keyboard focus without changing it");
        self.recovery_title_focus.is_focused(window)
    }

    pub fn sync_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        orbist_trace::skip!(
            "Restores keyboard focus after navigation without changing the session"
        );
        if self.workspace.store_recovery().is_some() {
            self.recovery_title_focus.focus(window, cx);
        } else if self.session.in_first_run() {
            if !self.joining.link.focus_handle(cx).is_focused(window) {
                self.root_focus.focus(window, cx);
            }
        } else {
            match (self.session.focus(), self.session.overlay()) {
                (Focus::Composer, _) => self.composer.focus_handle(cx).focus(window, cx),
                (_, Some(Overlay::Search)) => self.query.focus_handle(cx).focus(window, cx),
                (_, Some(Overlay::Connect)) => self.joining.link.focus_handle(cx).focus(window, cx),
                _ => self.root_focus.focus(window, cx),
            }
        }
        cx.notify();
    }

    pub(crate) fn quiet(&self) -> bool {
        self.workspace
            .first_mate(self.session.active())
            .is_some_and(|mate| mate.crew.is_empty() && mate.history.is_empty())
    }

    pub(crate) fn start_with(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.session.set_draft(text.to_owned());
        self.show_first_mate(window, cx);
        self.composer.focus_handle(cx).focus(window, cx);
    }

    fn remember_view(&self) {
        self.workspace
            .viewing(self.session.active(), self.session.recent());
    }

    fn composer_event(
        &mut self,
        state: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        orbist_trace::skip!("Composer edits and history contain private text");
        match event {
            InputEvent::PressEnter { .. } => self.ask(window, cx),
            InputEvent::Change => {
                let value = state.read(cx).value().to_string();
                if self
                    .recall
                    .as_ref()
                    .is_some_and(|(_, shown)| *shown == value)
                {
                    return;
                }
                self.recall = None;
                if let Some(start) = self.quiet().then(|| views::start(&value)).flatten() {
                    self.start_with(start, window, cx);
                } else {
                    self.workspace.save_draft(self.session.active(), &value);
                    self.session.set_draft(value);
                    cx.notify();
                }
            }
            InputEvent::Focus => {
                self.session.focus_composer();
                cx.notify();
            }
            InputEvent::Blur => {}
        }
    }

    fn ask(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.composer.read(cx).value().to_string();
        if self.talk.recording.is_some() || self.talk.processing || text.trim().is_empty() {
            return;
        }
        let sent = if let Some(sent) = self.provider.send(self.session.active(), &text) {
            sent
        } else if self.talk.spoken {
            self.workspace.capture(
                self.session.active(),
                orbist_protocol::Capture::Spoken(text),
            )
        } else {
            self.workspace.ask(self.session.active(), &text)
        };
        if !sent {
            return;
        }
        orbist_trace::skip!("Sending clears private composer history navigation");
        self.workspace.save_draft(self.session.active(), "");
        cx.notify();
        self.recall = None;
        if self.talk.spoken {
            self.notice = None;
            self.talk.spoken = false;
        }
        self.session.set_draft(String::new());
        self.composer
            .update(cx, |composer, cx| composer.set_value("", window, cx));
        self.refresh(window, cx);
    }

    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(next) = self.workspace.refreshed() {
            self.replace_workspace(next, window, cx);
        }
    }

    pub fn search_for(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = text.to_owned();
        self.query
            .update(cx, |query, cx| query.set_value(text, window, cx));
        cx.notify();
    }

    pub fn request_quit(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        orbist_trace::skip!("Guards app quit when an unsaved automation draft has edits");
        if self.pages.rule.draft.is_some() {
            if self.draft_is_dirty(cx) {
                if self.session.overlay() != Some(&Overlay::Settings) {
                    self.open_overlay(Overlay::Settings, window, cx);
                }
                self.pages.tab = SettingsTab::Automation;
                if let Some(draft) = &mut self.pages.rule.draft {
                    draft.phase = pages::DraftPhase::ConfirmDiscard;
                    draft.pending_exit = Some(pages::DraftExit::Quit);
                }
                cx.notify();
                return false;
            }
            self.pages.rule.draft = None;
            self.pages.rule.simulation = None;
        }
        true
    }

    pub fn tray(&mut self, action: TrayAction, window: &mut Window, cx: &mut Context<Self>) {
        orbist_trace::event!("desktop.tray_action", "action": action.id());
        match action {
            TrayAction::Open => {
                window.activate_window();
                cx.activate(true);
            }
            TrayAction::PauseAll => self.run_setting(&Intent::PauseAll, window, cx),
            TrayAction::ResumeAll => self.run_setting(&Intent::ResumeAll, window, cx),
            TrayAction::Quit => {
                if self.request_quit(window, cx) {
                    cx.quit();
                }
            }
        }
    }

    pub fn watch_tray(
        &self,
        mut next: impl FnMut() -> Option<TrayAction> + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        orbist_trace::skip!("Tray actions are recorded when dispatched");
        cx.spawn_in(window, async move |shell, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(200))
                    .await;
                while let Some(action) = next() {
                    let run = shell.update_in(cx, |shell, window, cx| {
                        shell.tray(action, window, cx);
                    });
                    if run.is_err() {
                        return;
                    }
                }
            }
        })
        .detach();
    }

    pub fn watch_runs(&self, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |shell, cx| {
            loop {
                let run = shell.update_in(cx, Shell::tick);
                if run.is_err() {
                    return;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(300))
                    .await;
            }
        })
        .detach();
    }

    pub fn tick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.session.overlay() == Some(&Overlay::Settings) {
            self.refresh_device(cx);
        }
        if self.provider.pump() {
            cx.notify();
        }
        self.update_audio(window, cx);
        self.check_microphone(cx);
        if matches!(self.session.stage(), Stage::Browser)
            && self
                .browser_page
                .as_ref()
                .is_some_and(|page| !page.address.is_empty())
        {
            self.browser_action(orbist_protocol::local::BrowserAction::Frame, cx);
        }
        if self.workspace.pump() {
            self.refresh(window, cx);
        }
        if self.session.in_first_run() && self.workspace.home_reached() {
            orbist_trace::event!("desktop.first_run_home_reached");
            self.session.finish_first_run();
            self.workspace.finish_first_run();
            self.sync_focus(window, cx);
        }
        if self.session.overlay() == Some(&Overlay::Connect) && self.workspace.connected() {
            self.session.dismiss();
            self.session.repair_focus(self.workspace.as_ref());
            self.sync_focus(window, cx);
        }
        let Some(failure) = self.workspace.failure() else {
            return;
        };
        if let Some((mate, text)) = failure.draft
            && mate == self.session.active()
            && self.composer.read(cx).value().is_empty()
        {
            self.session.set_draft(text.clone());
            self.composer
                .update(cx, |composer, cx| composer.set_value(text, window, cx));
            if let Some(key) = failure.kept {
                self.workspace.discard(&key);
            }
        }
        self.outcome(failure.text, Severity::Error, Topic::Service, cx);
    }

    pub fn retry_service(&mut self, cx: &mut Context<Self>) {
        orbist_trace::skip!("Service and outbox handlers record confirmed retries");
        let Some(service) = self.workspace.service().filter(|service| service.retry) else {
            self.resend(cx);
            return;
        };
        let pauses = !service.pauses.is_empty();
        let ask =
            pauses && self.sources().general().confirm_before_retry && !self.pages.confirming_retry;
        orbist_trace::event!(
            "desktop.retry_service",
            "pauses": pauses,
            "confirm": ask
        );
        if ask {
            self.pages.confirming_retry = true;
            self.show_retry_confirmation();
        } else {
            self.pages.confirming_retry = false;
            self.workspace.retry_service();
        }
        cx.notify();
    }

    pub fn reconnect_service(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        orbist_trace::event!("desktop.reconnect_requested");
        self.workspace.retry_service();
        if self.workspace.desktop_key().is_some() {
            self.open_overlay(Overlay::Connect, window, cx);
        }
        cx.notify();
    }

    pub fn resend(&mut self, cx: &mut Context<Self>) {
        if let Some(unsent) = self.workspace.unsent() {
            self.workspace.resend(&unsent.key);
            cx.notify();
        }
    }

    pub fn copy_unsent(&mut self, cx: &mut Context<Self>) {
        if let Some(unsent) = self.workspace.unsent() {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(unsent.words));
        }
    }

    pub fn discard_unsent(&mut self, cx: &mut Context<Self>) {
        orbist_trace::skip!(
            "The workspace discard is the recorded step; the first click only asks"
        );
        if let Some(unsent) = self.workspace.unsent() {
            if self.pages.confirming_discard {
                self.pages.confirming_discard = false;
                self.workspace.discard(&unsent.key);
            } else {
                self.pages.confirming_discard = true;
                self.show_discard_confirmation();
            }
            cx.notify();
        }
    }

    pub fn keep_unsent(&mut self, cx: &mut Context<Self>) {
        orbist_trace::skip!("Cancelling the question changes no stored data");
        self.pages.confirming_discard = false;
        cx.notify();
    }

    pub fn keep_running(&mut self, cx: &mut Context<Self>) {
        self.pages.confirming_retry = false;
        cx.notify();
    }

    #[must_use]
    pub fn notify_enabled(&self) -> bool {
        orbist_trace::skip!("Read-only check of the user's notification preference");
        self.sources().general().notify.on
    }

    #[must_use]
    pub(crate) fn detail_card(&self, key: &str) -> Option<Card> {
        orbist_trace::skip!("Read-only lookup of a waiting decision card for task detail");
        self.cards().into_iter().find(|card| {
            matches!(
                card.chip,
                crate::card::Chip::RequiredAction | crate::card::Chip::Decision
            ) && (card.id == key || card.task.as_deref() == Some(key))
        })
    }

    fn active_card(&self) -> Option<Card> {
        orbist_trace::skip!("Read-only lookup of the active card in stack or detail");
        match self.session.overlay() {
            Some(Overlay::Cards) => self.current_card(),
            Some(Overlay::TaskDetail(key)) => self.detail_card(key),
            _ => None,
        }
    }

    #[must_use]
    pub(crate) fn command_expanded(&self, card_id: &str) -> bool {
        orbist_trace::skip!("Read-only check of collapsible raw command state");
        self.expanded_commands.contains(card_id)
    }

    pub(crate) fn toggle_command_expanded(&mut self, card_id: &str, cx: &mut Context<Self>) {
        orbist_trace::skip!("UI-only toggle of the collapsible raw command preview");
        if !self.expanded_commands.remove(card_id) {
            self.expanded_commands.insert(card_id.to_owned());
        }
        cx.notify();
    }

    #[must_use]
    pub fn landed_left(&self, key: &str) -> bool {
        orbist_trace::skip!("Read-only check of whether a finished crew node has left the canvas");
        self.left_canvas.contains(key)
            || self
                .workspace
                .pinned_notes(self.session.active())
                .iter()
                .any(|note| note.task == key)
    }

    #[must_use]
    pub fn waiting_count(&self) -> usize {
        orbist_trace::skip!("Read-only count of waiting decisions on the active mate");
        let mut keys = HashSet::new();
        if let Some(mate) = self.workspace.first_mate(self.session.active()) {
            for crew in &mate.crew {
                if crew.state == crate::model::CrewState::Asking {
                    keys.insert(crew.key.clone());
                }
            }
        }
        for card in self.cards() {
            if matches!(
                card.chip,
                crate::card::Chip::RequiredAction | crate::card::Chip::Decision
            ) {
                keys.insert(card.task.unwrap_or(card.id));
            }
        }
        keys.len()
    }

    pub fn unpin_note(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        orbist_trace::event!("desktop.canvas_unpin", "id": id);
        let _unpinned = self.workspace.unpin_note(id);
        self.refresh(window, cx);
    }

    pub fn watch_notices(
        &self,
        play: impl Fn(u8) + 'static,
        post: impl Fn(&Notice) + 'static,
        clicked: impl Fn() -> Option<String> + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        orbist_trace::skip!("Background notice loop; individual transitions record events");
        cx.spawn_in(window, async move |shell, cx| {
            orbist_trace::skip!("The audio backend records playback without notice text");
            let mut announced = HashSet::new();
            loop {
                cx.background_executor().timer(Duration::from_secs(2)).await;
                let run = shell.update_in(cx, |shell, window, cx| {
                    let latest = shell
                        .workspace
                        .refreshed()
                        .map_or_else(|| shell.workspace.notices(), |next| next.notices());
                    let fresh = fresh_notices(latest, &mut announced);
                    if !fresh.is_empty() {
                        shell.refresh(window, cx);
                        let volume = shell.sources().voice().chime();
                        if volume > 0 && shell.sources().appearance().notice_sound {
                            play(volume);
                        }
                        if shell.notify_enabled() {
                            fresh.iter().for_each(&post);
                        }
                        let active_mate = shell.session.active().to_owned();
                        for notice in &fresh {
                            if let Some(task) = notice.id.strip_prefix("done/") {
                                shell.left_canvas.insert(task.to_owned());
                            }
                            if shell.workspace.notice_mate(&notice.id).as_deref()
                                == Some(active_mate.as_str())
                            {
                                shell.open_overlay(Overlay::Cards, window, cx);
                                let cards = shell.cards();
                                let wanted = notice.id.strip_prefix("done/").unwrap_or(&notice.id);
                                if let Some(index) = cards
                                    .iter()
                                    .position(|known| known.id == wanted)
                                    .or_else(|| {
                                        cards
                                            .iter()
                                            .position(|known| known.task.as_deref() == Some(wanted))
                                    })
                                {
                                    shell.select_card(index, window, cx);
                                }
                            }
                        }
                    }
                    while let Some(id) = clicked() {
                        shell.follow_notice(&id, window, cx);
                        window.activate_window();
                        cx.activate(true);
                    }
                });
                if run.is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    pub fn follow_notice(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        orbist_trace::event!("desktop.follow_notice", "notice": id);
        let Some((mate, card)) = self.workspace.follow(id) else {
            return;
        };
        if let Some(task) = id.strip_prefix("done/") {
            self.left_canvas.insert(task.to_owned());
        }
        self.activate(&mate, window, cx);
        self.open_overlay(Overlay::Cards, window, cx);
        let cards = self.workspace.deck(&mate);
        let visible = self.deck.visible(&cards);
        if let Some(index) = visible
            .iter()
            .position(|known| known.id == card)
            .or_else(|| {
                visible
                    .iter()
                    .position(|known| known.task.as_deref() == Some(card.as_str()))
            })
        {
            self.select_card(index, window, cx);
        }
        self.refresh(window, cx);
    }

    fn record(&mut self, card: &Card) {
        orbist_trace::skip!("Card decisions and failures can contain private text");
        let Some(answer) = self.deck.answer(&card.id) else {
            return;
        };
        let (answer, replies) = match answer {
            Answer::Choice(choice) => (card.choices.get(choice).cloned(), true),
            Answer::Action(action) => (
                card.actions.get(action).map(|action| action.label.clone()),
                false,
            ),
            Answer::Free => (Some(self.deck.draft(&card.id).to_owned()), true),
        };
        let answer = answer.unwrap_or_default();
        if let Err(error) = self.workspace.decide(card, &answer, replies) {
            let text = tr!("That card has changed: {error}", error = error);
            self.notifications
                .message(text.clone(), Severity::Error, Topic::Task);
            self.notice = Some(text);
        }
    }

    fn show_first_mate(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        orbist_trace::skip!("Reset private recall position on conversation change");
        self.talk.recording = None;
        self.talk.spoken = false;
        self.recall = None;
        let draft = self.session.draft().to_owned();
        self.composer
            .update(cx, |composer, cx| composer.set_value(draft, window, cx));
        self.sync_focus(window, cx);
    }

    fn results(&self, cx: &App) -> Vec<SearchEntry> {
        self.groups(cx)
            .into_iter()
            .flat_map(|group| group.entries)
            .collect()
    }

    fn groups(&self, cx: &App) -> Vec<crate::search::SearchGroup> {
        search(
            self.workspace.as_ref(),
            self.session.active(),
            &self.query.read(cx).value(),
        )
    }

    fn run_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = self.results(cx).into_iter().nth(self.selected_result) else {
            return;
        };
        self.run_entry(&entry, window, cx);
    }

    fn run_entry(&mut self, entry: &SearchEntry, window: &mut Window, cx: &mut Context<Self>) {
        if entry.refused.is_some() {
            return;
        }
        if entry.title == Command::Cards.name() {
            self.open_overlay(Overlay::Cards, window, cx);
        } else if entry.title == Command::Settings.name() || entry.detail == "General" {
            self.open_overlay(Overlay::Settings, window, cx);
        } else if entry.title == Command::SwitchFirstMate.name() {
            self.dismiss(window, cx);
            self.session.switch_recent();
            self.session.end_switch();
            self.remember_view();
            self.show_first_mate(window, cx);
        } else if !entry.detail.is_empty() {
            self.open_overlay(Overlay::TaskDetail(entry.detail.clone()), window, cx);
        }
    }

    fn select_crew(&mut self, delta: isize, window: &mut Window, cx: &mut Context<Self>) {
        if self.session.overlay().is_some() || self.session.in_first_run() {
            return;
        }
        self.session.select_crew(self.workspace.as_ref(), delta);
        self.sync_focus(window, cx);
    }

    pub(crate) fn connects_first_run(&self) -> bool {
        self.session.first_run_choice() > 0 && self.workspace.desktop_key().is_some()
    }

    pub(crate) fn connect_home(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let link = self.joining.link.read(cx).value().trim().to_owned();
        if link.is_empty() {
            self.joining.link.focus_handle(cx).focus(window, cx);
        } else {
            self.joining.error = self.workspace.join_home(&link).err();
            if self.joining.error.is_none() {
                self.joining
                    .link
                    .update(cx, |input, cx| input.set_value("", window, cx));
            }
        }
        cx.notify();
    }

    fn account_choice(
        &mut self,
        choice: SignInChoice,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .sources()
            .cloud()
            .is_some_and(|view| !crate::cloud::sign_in_enabled(&view, &choice))
        {
            return;
        }
        let skip = choice == SignInChoice::Skip;
        orbist_trace::event!("desktop.first_run_choice", "skip": skip);
        self.pages
            .cloud
            .apply(&CloudAction::SignIn(choice), self.workspace.sources());
        if skip
            || self
                .sources()
                .cloud()
                .is_some_and(|view| view.identity.issuer.is_some())
        {
            self.workspace.leave_home();
            self.session.finish_first_run();
            self.workspace.finish_first_run();
            self.pages.cloud = crate::cloud::State::default();
            self.sync_focus(window, cx);
        }
        cx.notify();
    }

    fn open_focused(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        orbist_trace::skip!("Dispatches Enter to the focused control or active card");
        if self.session.in_first_run() {
            if self.connects_first_run() {
                self.connect_home(window, cx);
                return;
            }
            self.account_choice(SignInChoice::Skip, window, cx);
            return;
        } else if self.session.overlay() == Some(&Overlay::Connect) {
            self.connect_home(window, cx);
            return;
        } else if self.session.overlay() == Some(&Overlay::Settings) {
            if let Some(action) = boards::cloud::main_action(self) {
                self.run_setting(&action, window, cx);
            }
            return;
        } else if matches!(self.session.stage(), Stage::Board) {
            let first = self
                .workspace
                .first_mate(self.session.active())
                .and_then(|mate| mate.crew.first())
                .map(|crew| crew.key.clone());
            if let Some(key) = first {
                self.show_stage(Stage::Record(key), window, cx);
                return;
            }
        } else if matches!(
            self.session.overlay(),
            Some(Overlay::Cards | Overlay::TaskDetail(_))
        ) {
            self.press(Hotkey::Enter, window, cx);
            return;
        } else if self.session.overlay().is_none() {
            self.session.open_selected_detail();
        }
        self.sync_focus(window, cx);
    }

    pub(crate) fn move_item(&mut self, delta: isize, window: &mut Window, cx: &mut Context<Self>) {
        if self.session.in_first_run() {
            self.session.move_first_run_choice(delta);
        } else if let Stage::Viewer(index) = *self.session.stage() {
            let length = self.current_card().map_or(0, |card| card.evidence.len());
            self.session
                .show_stage(Stage::Viewer(wrap(index, delta, length)));
        } else if self.session.overlay() == Some(&Overlay::Cards) {
            self.turn_card(delta, window, cx);
        }
        cx.notify();
    }

    #[must_use]
    pub fn cards(&self) -> Vec<Card> {
        self.workspace.deck(self.session.active())
    }

    #[must_use]
    pub fn current_card(&self) -> Option<Card> {
        let cards = self.cards();
        self.deck.current(&cards).cloned()
    }

    #[must_use]
    pub fn zoom(&self) -> u16 {
        orbist_trace::skip!("Read-only getter for current viewer zoom level");
        self.zoom
    }

    #[must_use]
    pub fn notice(&self) -> Option<&str> {
        self.notice.as_deref()
    }

    pub fn save_viewed(&mut self, cx: &mut Context<Self>) {
        let Stage::Viewer(index) = *self.session.stage() else {
            return;
        };
        let Some(name) = self
            .current_card()
            .and_then(|card| card.evidence.get(index).cloned())
        else {
            return;
        };
        orbist_trace::skip!("Saved paths are private");
        match self.workspace.save_artifact(self.session.active(), &name) {
            Ok(path) => self.outcome(
                tr!("Saved to {path}", path = path.display()),
                Severity::Success,
                Topic::Save,
                cx,
            ),
            Err(error) => self.outcome(error, Severity::Error, Topic::Save, cx),
        }
    }

    #[must_use]
    pub fn deck(&self) -> &Deck {
        &self.deck
    }

    #[must_use]
    pub fn inbox(&self) -> &Inbox {
        &self.inbox
    }

    fn load_reply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let draft = self
            .current_card()
            .map_or_else(String::new, |card| self.deck.draft(&card.id).to_owned());
        self.reply
            .update(cx, |reply, cx| reply.set_value(draft, window, cx));
    }

    pub fn focus_reply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.reply.focus_handle(cx).focus(window, cx);
    }

    pub fn turn_card(&mut self, delta: isize, window: &mut Window, cx: &mut Context<Self>) {
        if self.session.overlay() != Some(&Overlay::Cards) {
            return;
        }
        let cards = self.cards();
        let typing = self.reply.focus_handle(cx).is_focused(window);
        self.deck.turn(&cards, delta);
        self.load_reply(window, cx);
        if typing {
            self.release_hidden_reply(window, cx);
        } else {
            self.root_focus.focus(window, cx);
        }
        cx.notify();
    }

    fn select_card(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let cards = self.cards();
        self.deck.select(&cards, index);
        self.load_reply(window, cx);
        cx.notify();
    }

    pub(crate) fn show_cards_as(
        &mut self,
        view: CardView,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.deck.view = view;
        self.release_hidden_reply(window, cx);
        cx.notify();
    }

    fn release_hidden_reply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.reply.focus_handle(cx).is_focused(window) {
            return;
        }
        let shown = self
            .current_card()
            .is_some_and(|card| match self.deck.view {
                CardView::List => false,
                CardView::Conversation => true,
                CardView::Stack => !self.deck.inert(&card) && cards::takes_reply(&card),
            });
        if !shown {
            self.root_focus.focus(window, cx);
        }
    }

    pub fn put_all_aside(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.session.overlay() != Some(&Overlay::Cards) {
            return;
        }
        let cards = self.cards();
        orbist_trace::event!("desktop.cards_all_aside", "count": cards.len());
        self.deck.put_all_aside(&cards);
        self.load_reply(window, cx);
        self.root_focus.focus(window, cx);
        cx.notify();
    }

    pub(crate) fn choose(&mut self, choice: usize, cx: &mut Context<Self>) {
        if let Some(card) = self.current_card()
            && self.deck.choose(&card, choice)
        {
            self.record(&card);
        }
        cx.notify();
    }

    pub fn act(&mut self, action: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.cleanup_dialog.is_some() {
            return;
        }
        let Some(card) = self.active_card() else {
            return;
        };
        let Some(chosen) = card.actions.get(action) else {
            return;
        };
        orbist_trace::event!(
            "desktop.card_action",
            "card": &card.id,
            "action": chosen.label,
            "primary": chosen.primary
        );
        if chosen.hotkey == Hotkey::Escape {
            self.dismiss(window, cx);
        } else if chosen.label.as_str() == "Clean up session…" {
            if let Some(task) = card.task {
                self.open_cleanup_dialog(task, cx);
            }
        } else if chosen.primary && !card.evidence.is_empty() {
            self.show_stage(Stage::Viewer(0), window, cx);
        } else if chosen.primary && matches!(chosen.label.as_ref(), "Answer" | "Choose") {
            if self.deck.reply(&card) {
                self.record(&card);
            } else {
                self.focus_reply(window, cx);
            }
        } else if self.deck.act(&card, action) {
            if matches!(chosen.label.as_str(), "Pin to canvas" | "Dismiss")
                && let Some(task) = &card.task
            {
                self.left_canvas.insert(task.clone());
            }
            self.record(&card);
            self.refresh(window, cx);
        }
        cx.notify();
    }

    fn press(&mut self, hotkey: Hotkey, window: &mut Window, cx: &mut Context<Self>) {
        orbist_trace::skip!("Dispatches card hotkey to act(), which traces the action");
        let action = self.active_card().and_then(|card| {
            card.actions
                .iter()
                .position(|action| action.hotkey == hotkey)
        });
        if let Some(action) = action {
            self.act(action, window, cx);
        }
    }

    pub fn toggle_detail(&mut self, detail: usize, cx: &mut Context<Self>) {
        if let Some(card) = self.current_card() {
            self.deck.toggle_detail(&card.id, detail);
        }
        cx.notify();
    }

    pub fn put_aside(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.session.overlay() != Some(&Overlay::Cards) {
            return;
        }
        if let Some(card) = self.current_card() {
            orbist_trace::event!("desktop.card_aside", "card": &card.id);
            self.deck.put_aside(&card.id);
        }
        self.load_reply(window, cx);
        cx.notify();
    }

    pub fn restore_card(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        orbist_trace::event!("desktop.card_restored", "card": id);
        self.deck.restore(id);
        self.load_reply(window, cx);
        cx.notify();
    }

    fn query_event(
        &mut self,
        _: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        orbist_trace::skip!("Search text stays private while selecting a result");
        match event {
            InputEvent::Change => {
                self.selected_result = 0;
                cx.notify();
            }
            InputEvent::PressEnter { .. } => self.run_selected(window, cx),
            InputEvent::Focus | InputEvent::Blur => {}
        }
    }

    fn steer_event(
        &mut self,
        _: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        orbist_trace::skip!("Typing stays private until the user submits a steer");
        if matches!(event, InputEvent::PressEnter { .. }) {
            self.send_steer(window, cx);
        }
    }

    fn send_steer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        orbist_trace::skip!("Live workspace records the send outcome without draft text");
        let (Stage::Record(task), Some(target)) = (self.session.stage(), &self.steer_target) else {
            return;
        };
        let message = self.steering.read(cx).value().to_string();
        match self.workspace.steer(task, target, &message) {
            Ok(()) => {
                self.steering
                    .update(cx, |field, cx| field.set_value("", window, cx));
                cx.notify();
            }
            Err(reason) => self.outcome(reason, Severity::Error, Topic::Task, cx),
        }
    }

    pub fn show_stage(&mut self, stage: Stage, window: &mut Window, cx: &mut Context<Self>) {
        if self.session.in_first_run() {
            return;
        }
        orbist_trace::event!("desktop.stage_changed", "stage": stage.as_ref());
        if matches!(stage, Stage::Browser) {
            if let Stage::Record(task) = self.session.stage() {
                self.browser_task = task.clone();
            }
            self.browser_field
                .update(cx, |field, cx| field.set_value("", window, cx));
            self.browser_password
                .update(cx, |field, cx| field.set_value("", window, cx));
            self.browser_page = None;
            self.browser_action(orbist_protocol::local::BrowserAction::Frame, cx);
        }
        if let Stage::Record(task) = &stage {
            if self.session.stage() != &stage {
                self.steer_target = self.workspace.steer_target(task).map(str::to_owned);
                self.steering
                    .update(cx, |field, cx| field.set_value("", window, cx));
            }
            self.views.record_tab = 0;
        }
        self.session.show_stage(stage);
        self.root_focus.focus(window, cx);
        cx.notify();
    }

    fn follow_panel(&mut self, name: &str, cx: &mut Context<Self>) {
        orbist_trace::skip!("Panel transitions are traced by toggle_panel");
        let panel = match name {
            "Activity" => Panel::Activity,
            "Batches" => Panel::Batches,
            "Tasks" => Panel::Tasks,
            "Knowledge" => Panel::Knowledge,
            _ => return,
        };
        let shown = self.sources().panel_visibility(name) == Visibility::Shown;
        if shown != (self.session.panel() == Some(panel)) {
            self.toggle_panel(panel, cx);
        }
    }

    pub fn toggle_panel(&mut self, panel: Panel, cx: &mut Context<Self>) {
        self.session.toggle_panel(panel);
        orbist_trace::event!(
            "desktop.panel_toggled",
            "panel": panel.as_ref(),
            "open": self.session.panel() == Some(panel)
        );
        cx.notify();
    }

    pub fn remove_source(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.missing.insert(name.to_owned());
        self.sync_focus(window, cx);
    }

    #[must_use]
    pub fn begin_task_search(&mut self, query: &str) -> TaskRequest {
        TaskRequest {
            project: self.session.active().to_owned(),
            query: query.to_owned(),
        }
    }

    pub fn deliver_task_search(&mut self, request: &TaskRequest, found: Vec<String>) -> bool {
        let current = request.project == self.session.active() && !request.query.is_empty();
        if current {
            self.found = found;
        }
        current
    }

    fn outcome(&mut self, text: String, severity: Severity, topic: Topic, cx: &mut Context<Self>) {
        orbist_trace::skip!("The stack records only a sequence number for private shell events");
        self.notifications.message(text.clone(), severity, topic);
        self.notice = Some(text);
        cx.notify();
    }

    pub fn set_notice(&mut self, notice: Option<String>, cx: &mut Context<Self>) {
        orbist_trace::skip!("The stack records arrivals without their contents");
        if let Some(text) = &notice {
            self.notifications
                .message(text.clone(), Severity::Info, Topic::General);
        }
        self.notice = notice;
        cx.notify();
    }

    pub fn receive(&mut self, event: Event, cx: &mut Context<Self>) {
        orbist_trace::skip!("The notification feed records arrivals without inbox contents");
        let previous_urgent = self.inbox.urgent.len();
        self.inbox.receive(event);
        self.sync_inbox(previous_urgent);
        cx.notify();
    }

    pub fn set_scale(&mut self, scale: Scale, window: &mut Window, cx: &mut Context<Self>) {
        orbist_trace::skip!("Window presentation only, shortcut and layout preferences stay local");
        self.scale = scale;
        let size = px(20.0 * scale.factor());
        Theme::global_mut(cx).font_size = size;
        window.set_rem_size(size);
        cx.notify();
    }

    #[must_use]
    pub fn clock_paused(&self) -> bool {
        matches!(self.session.overlay(), Some(overlay) if *overlay != Overlay::Settings)
    }

    #[must_use]
    pub fn grew(&self, key: &str) -> bool {
        matches!(self.changes.get(key), Some(Change::Grew { .. }))
    }

    pub fn replace_workspace(
        &mut self,
        workspace: Rc<dyn Workspace>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let active = self.session.active().to_owned();
        let crew_of = |source: &dyn Workspace| {
            source
                .first_mate(&active)
                .map_or_else(Vec::new, |mate| mate.crew.clone())
        };
        let before = crew_of(self.workspace.as_ref());
        let placed = crate::layout::orbit(&before, 0.0);
        self.revision += 1;
        self.changes.clear();
        for crew in crew_of(workspace.as_ref()) {
            let Some(old) = before.iter().find(|old| old.key == crew.key) else {
                continue;
            };
            let landed = crew.state == crate::model::CrewState::Landed && old.state != crew.state;
            let grew = diameter(crew.size) > diameter(old.size);
            let from = placed.iter().find(|placement| placement.key == crew.key);
            let change = match from {
                Some(placement) if landed => Some(Change::Landed {
                    from: (
                        placement.x - placement.diameter / 2.0,
                        placement.y - placement.diameter / 2.0,
                    ),
                    revision: self.revision,
                }),
                _ => grew.then(|| Change::Grew {
                    from: diameter(old.size),
                    revision: self.revision,
                }),
            };
            if let Some(change) = change {
                self.changes.insert(crew.key.clone(), change);
            }
        }
        let reply_target = |shell: &Self| {
            shell.current_card().map(|card| {
                let update = shell.workspace.card_update(&card.id).map(str::to_owned);
                (card.id, update)
            })
        };
        let previous = reply_target(self);
        self.deck
            .retain_replies(|id| self.workspace.card_update(id) == workspace.card_update(id));
        orbist_trace::skip!("Route changes are traced when selected");
        let navigation = workspace
            .navigation()
            .filter(|n| self.resumed && Some(*n) != self.workspace.navigation())
            .cloned();
        self.workspace = workspace;
        self.session.repair_focus(self.workspace.as_ref());
        if self.session.overlay() == Some(&Overlay::Cards) && previous != reply_target(self) {
            self.load_reply(window, cx);
        }
        if !self.resumed
            && let Some(resume) = self.workspace.resume()
        {
            self.resumed = true;
            self.session.resume(resume);
            if self.composer.read(cx).value().is_empty() {
                let draft = self.session.draft().to_owned();
                self.composer
                    .update(cx, |composer, cx| composer.set_value(draft, window, cx));
            }
        }
        if let Some(route) = navigation {
            self.picked_project = None;
            self.follow_route(route, window, cx);
        } else if let Some((path, name)) = &self.picked_project
            && let Some(index) = self
                .sources()
                .projects()
                .iter()
                .position(|p| p.project.folder == *path)
            && let Some(mate) = self
                .workspace
                .first_mates()
                .iter()
                .find(|m| m.folder.as_ref() == Some(path))
        {
            let id = mate.id.clone();
            if let Some(name) = name {
                self.sources()
                    .change_project(index, &ProjectChange::Rename(name.clone()));
            }
            self.picked_project = None;
            self.activate(&id, window, cx);
        }
        window.refresh();
        cx.notify();
    }

    fn follow_route(
        &mut self,
        route: orbist_engine::desktop::Navigation,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use orbist_engine::desktop::Destination;
        orbist_trace::event!("desktop.route_received");
        if route.destination == Destination::Folder {
            let selected = cx.prompt_for_paths(gpui::PathPromptOptions {
                files: false,
                directories: true,
                multiple: false,
                prompt: Some(tr!("Choose folder").into()),
            });
            cx.spawn_in(window, async move |shell, cx| {
                if let Ok(Ok(Some(paths))) = selected.await
                    && let Some(path) = paths
                        .first()
                        .and_then(|p| p.canonicalize().ok())
                        .and_then(|p| p.to_str().map(String::from))
                {
                    drop(shell.update_in(cx, move |shell, window, cx| {
                        if let Some(mate) = shell
                            .workspace
                            .first_mates()
                            .iter()
                            .find(|m| m.folder.as_ref() == Some(&path))
                        {
                            let id = mate.id.clone();
                            shell.activate(&id, window, cx);
                        } else {
                            match shell
                                .sources()
                                .add_project(&path, route.name.as_deref().unwrap_or_default())
                            {
                                Ok(()) => shell.picked_project = Some((path, route.name)),
                                Err(error) => shell.set_notice(
                                    Some(tr!("Cannot add the project: {error}", error = error)),
                                    cx,
                                ),
                            }
                        }
                    }));
                }
            })
            .detach();
            return;
        }
        let id = route.target.conversation().0;
        if self.workspace.first_mate(&id).is_none() {
            return;
        }
        self.activate(&id, window, cx);
        match route.destination {
            Destination::Board => self.show_stage(Stage::Board, window, cx),
            Destination::Settings => {
                let tab = self
                    .sources()
                    .projects()
                    .iter()
                    .position(|p| format!("project/{}", p.id) == id)
                    .map_or(SettingsTab::Projects, SettingsTab::ProjectPage);
                self.show_settings(tab, window, cx);
            }
            Destination::Home | Destination::Folder => {}
        }
    }

    #[must_use]
    pub fn keymap(&self) -> &Keymap {
        &self.keymap
    }

    pub fn record_key(
        &mut self,
        command: Command,
        keystroke: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), Command> {
        orbist_trace::skip!("Recorded keys and conflicts are private preferences");
        self.recording = None;
        self.key_test_mode = false;
        self.key_test_result = None;
        let outcome = self.keymap.record(command, keystroke);
        self.collision = outcome.err().map(|other| {
            let reassignable = (!crate::keys::is_reserved_stroke(keystroke)).then_some(other);
            (command, keystroke.to_owned(), reassignable)
        });
        if outcome.is_ok() {
            self.workspace.save_keymap(&self.keymap);
        }
        cx.notify();
        outcome
    }

    fn reassign_key(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        orbist_trace::skip!("Confirm a private binding transfer in a single preference write");
        let Some((command, stroke, Some(owner))) = &self.collision else {
            return;
        };
        let mut updated = self.keymap.clone();
        updated.remove(*owner);
        if updated.record(*command, stroke).is_ok() {
            self.keymap = updated;
            self.workspace.save_keymap(&self.keymap);
            self.collision = None;
            cx.notify();
        }
    }

    pub fn remove_key(&mut self, command: Command, _: &mut Window, cx: &mut Context<Self>) {
        orbist_trace::skip!("Save removal without exposing private shortcuts");
        self.recording = None;
        self.collision = None;
        self.key_test_mode = false;
        self.key_test_result = None;
        self.keymap.remove(command);
        self.workspace.save_keymap(&self.keymap);
        cx.notify();
    }

    pub fn reset_key(
        &mut self,
        command: Command,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), Command> {
        orbist_trace::skip!("Reset uses the same private collision check as recording");
        self.record_key(command, command.default_keystroke(), window, cx)
    }

    #[must_use]
    pub fn request_preview_capability(
        &mut self,
        capability: crate::flows::Capability,
        action: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        orbist_trace::skip!("Enforces sandbox capability gate for card preview widgets");
        let allowed = self.views.sandbox.request(capability, action);
        cx.notify();
        allowed
    }

    fn show_record_tab(&mut self, tab: usize, window: &mut Window, cx: &mut Context<Self>) {
        orbist_trace::skip!("Record number keys must stay in the focused steering draft");
        if self.steering.focus_handle(cx).is_focused(window) {
            return;
        }
        if tab == stages::BROWSER_TAB {
            self.show_stage(Stage::Browser, window, cx);
        } else {
            self.views.record_tab = tab;
            cx.notify();
        }
    }

    pub fn show_settings(&mut self, tab: SettingsTab, window: &mut Window, cx: &mut Context<Self>) {
        orbist_trace::event!("desktop.settings_opened", "tab": tab.as_ref());
        if self.session.overlay() != Some(&Overlay::Settings) {
            self.open_overlay(Overlay::Settings, window, cx);
        }
        self.recording = None;
        self.key_test_mode = false;
        self.key_test_result = None;
        if tab == SettingsTab::Keyboard {
            self.key_cleaned_shown = true;
        } else if self.key_cleaned_shown {
            self.key_cleaned_notice = None;
        }
        self.pages.open(tab, self.workspace.sources());
        self.refresh_device(cx);
        self.check_configuration(&Intent::Open(tab), cx);
        self.fill_forms(window, cx);
        cx.notify();
    }

    #[must_use]
    pub fn sources(&self) -> &dyn SettingsSources {
        self.workspace.sources()
    }

    fn check_configuration(&mut self, intent: &Intent, cx: &mut Context<Self>) {
        orbist_trace::skip!("The background check records the operation without account names");
        if self.configuration.busy {
            return;
        }
        let SettingsTab::DeviceHealth(index) = self.pages.tab else {
            return;
        };
        if crate::cloud::device_id(self.sources(), index)
            != Some(orbist_protocol::cloud::Id::default())
        {
            return;
        }
        let Some(local) = self.sources().local_configuration() else {
            return;
        };
        let action = match intent {
            Intent::ReviewConfiguration(name, op)
                if self.configuration.local.as_ref() == Some(&local) =>
            {
                self.configuration.review = Some((name.clone(), *op));
                return;
            }
            Intent::Configuration(name, op)
                if self.configuration.local.as_ref() == Some(&local)
                    && self.configuration.review.as_ref() == Some(&(name.clone(), *op)) =>
            {
                let Some(row) = self
                    .configuration
                    .rows
                    .iter()
                    .find(|row| row.account == *name && row.settings.is_some())
                else {
                    return;
                };
                let Some(report) = &row.report else { return };
                Some((name.clone(), *op, report.clone()))
            }
            Intent::Open(SettingsTab::DeviceHealth(_)) => None,
            _ => return,
        };
        self.configuration.review = None;
        self.configuration.busy = true;
        self.configuration.rows.clear();
        self.configuration.local = Some(local.clone());
        let check = cx.background_spawn(async move {
            local.check(
                action
                    .as_ref()
                    .map(|(name, op, report)| (name.as_str(), *op, report)),
            )
        });
        cx.spawn(async move |shell, cx| {
            let rows = check.await;
            let _updated = shell.update(cx, |shell, cx| {
                shell.configuration.rows = rows;
                shell.configuration.busy = false;
                cx.notify();
            });
        })
        .detach();
    }

    fn handle_data_intent(
        &mut self,
        intent: &Intent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        orbist_trace::skip!("Dispatches data recovery and destructive confirmation intents");
        match intent {
            Intent::ToggleRecoveryGuide => {
                self.recovery_ui.details_open = !self.recovery_ui.details_open;
                cx.notify();
                true
            }
            Intent::General(choice) => {
                if let Err(error) = self.workspace.sources().set_general(*choice) {
                    self.outcome(error, Severity::Error, Topic::Settings, cx);
                }
                cx.notify();
                true
            }
            Intent::PromptPurge => {
                let preview = self.workspace.preview_retain("attempts", u64::MAX).ok();
                self.pages.destructive = Some(crate::pages::DestructivePrompt::Purge { preview });
                cx.notify();
                true
            }
            Intent::ConfirmPurge => {
                match self
                    .workspace
                    .confirm_retain("attempts", u64::MAX, "attempts", u64::MAX)
                {
                    Ok(_) => {
                        self.pages.destructive = None;
                        self.outcome(
                            tr!("Task data purged.").to_owned(),
                            Severity::Success,
                            Topic::Purge,
                            cx,
                        );
                    }
                    Err(error) => self.outcome(error, Severity::Error, Topic::Settings, cx),
                }
                self.refresh(window, cx);
                cx.notify();
                true
            }
            Intent::PromptRemoval(uninstall) => {
                self.pages.destructive = Some(crate::pages::DestructivePrompt::Removal(*uninstall));
                cx.notify();
                true
            }
            Intent::ConfirmRemoval(uninstall) => {
                if self.pages.destructive
                    == Some(crate::pages::DestructivePrompt::Removal(*uninstall))
                {
                    if !self.sources().installed_desktop() {
                        self.pages.destructive = None;
                        cx.notify();
                        return true;
                    }
                    match settings_page::remove_after_exit(*uninstall) {
                        Ok(()) => cx.quit(),
                        Err(error) => {
                            self.outcome(error.to_string(), Severity::Error, Topic::Settings, cx);
                        }
                    }
                }
                true
            }
            Intent::PromptReset => {
                self.pages.destructive = Some(crate::pages::DestructivePrompt::Reset);
                cx.notify();
                true
            }
            Intent::ConfirmReset => {
                let scopes: Vec<String> = crate::pages::RESET_SCOPES
                    .into_iter()
                    .map(str::to_owned)
                    .collect();
                match self.workspace.reset_data(&scopes, &scopes) {
                    Ok(()) => {
                        self.pages.destructive = None;
                        self.outcome(
                            tr!("Local data deleted.").to_owned(),
                            Severity::Success,
                            Topic::Delete,
                            cx,
                        );
                    }
                    Err(error) => self.outcome(error, Severity::Error, Topic::Settings, cx),
                }
                self.refresh(window, cx);
                cx.notify();
                true
            }
            Intent::CancelDestructive => {
                self.pages.destructive = None;
                cx.notify();
                true
            }
            _ => false,
        }
    }

    fn ask_setting(&self, text: String) -> Intent {
        orbist_trace::skip!("Rendering settings must not log draft prompts");
        if self.sources().intelligence().accounts.is_empty() {
            Intent::NeedsAccount
        } else {
            Intent::Ask(text)
        }
    }

    fn mcp_setting(
        &mut self,
        intent: &Intent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        use orbist_protocol::LocalRequest;
        orbist_trace::skip!("Desktop settings dispatch records only the action name");
        let pending = self.pages.pending_mcp.take();
        let request = match intent {
            Intent::EditMcp(name) => {
                let endpoint = self
                    .sources()
                    .integrations()
                    .into_iter()
                    .find(|row| row.name == *name)
                    .map_or_default(|row| match row.server {
                        crate::sources::Server::Addressed { url } => url,
                        crate::sources::Server::Coordinator { command, .. } => command,
                        _ => String::new(),
                    });
                self.forms
                    .mcp_name
                    .update(cx, |input, cx| input.set_value(name.clone(), window, cx));
                self.forms
                    .endpoint
                    .update(cx, |input, cx| input.set_value(endpoint, window, cx));
                self.pages.menu = Some("mcp".into());
                self.pages.settings_error = None;
                self.pages.mcp_result = None;
                return true;
            }
            Intent::SaveMcp => LocalRequest::ConfigureIntegration {
                name: self.forms.mcp_name.read(cx).value().trim().into(),
                endpoint: self.forms.endpoint.read(cx).value().trim().into(),
            },
            Intent::Policy(name, action, ask) => LocalRequest::SetIntegrationPolicy {
                name: name.clone(),
                action: action.clone(),
                ask: *ask,
            },
            Intent::RunMcp(name, action, ask) => {
                let raw = self.forms.arguments.read(cx).value();
                let Ok(arguments) =
                    serde_json::from_str::<serde_json::Value>(if raw.trim().is_empty() {
                        "{}"
                    } else {
                        raw.as_ref()
                    })
                else {
                    self.pages.settings_error = Some(tr!("Invalid JSON").to_owned());
                    return true;
                };
                if *ask {
                    self.pages.pending_mcp = Some((name.clone(), action.clone(), arguments));
                    self.pages.settings_error = None;
                    return true;
                }
                LocalRequest::InvokeIntegration {
                    name: name.clone(),
                    action: action.clone(),
                    arguments,
                    confirmed: false,
                }
            }
            Intent::ConfirmMcp => {
                let Some((name, action, arguments)) = pending else {
                    return true;
                };
                LocalRequest::InvokeIntegration {
                    name,
                    action,
                    arguments,
                    confirmed: true,
                }
            }
            _ => return false,
        };
        self.pages.settings_error = None;
        self.pages.mcp_result = None;
        match self.sources().integration_request(request) {
            Ok(output) => {
                self.pages.mcp_result =
                    output.map(|text| orbist_engine::execution::Scrubber::machine_text(&text));
                self.pages.menu = None;
            }
            Err(error) => {
                self.pages.settings_error =
                    Some(orbist_engine::execution::Scrubber::machine_text(&error));
            }
        }
        self.refresh(window, cx);
        true
    }

    fn prepare_cloud_intent(
        &mut self,
        intent: &Intent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Intent> {
        orbist_trace::skip!("Reads and clears cloud form inputs without tracing recovery secrets");
        if matches!(
            intent,
            Intent::Cloud(CloudAction::Select(_) | CloudAction::Cancel | CloudAction::ClearKit)
                | Intent::Open(SettingsTab::PersonalCloud)
                | Intent::Close
        ) {
            self.forms
                .destination
                .update(cx, |input, cx| input.set_value("", window, cx));
            self.forms
                .recovery_kit
                .update(cx, |input, cx| input.set_value("", window, cx));
        }
        if matches!(intent, Intent::Cloud(CloudAction::Review(_))) {
            return Some(Intent::Cloud(CloudAction::Review(
                self.forms.destination.read(cx).value().to_string(),
            )));
        }
        if let Intent::Cloud(CloudAction::UnlockWithKit {
            workspace,
            kit,
            isolated,
        }) = intent
        {
            let value = if kit.is_empty() {
                self.forms.recovery_kit.read(cx).value().to_string()
            } else {
                kit.clone()
            };
            self.forms
                .recovery_kit
                .update(cx, |input, cx| input.set_value("", window, cx));
            return Some(Intent::Cloud(CloudAction::UnlockWithKit {
                workspace: *workspace,
                kit: value,
                isolated: *isolated,
            }));
        }
        if *intent == Intent::Cloud(CloudAction::CopyKit)
            && let Some(kit) = &self.pages.cloud.exported_kit
        {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(kit.clone()));
        }
        None
    }

    fn submit_project(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        orbist_trace::skip!("The coordinator traces registration without the private form fields");
        let folder = self.new_folder.read(cx).value().trim().to_owned();
        let goal = self.new_goal.read(cx).value().trim().to_owned();
        if folder.is_empty() || goal.is_empty() {
            return false;
        }
        if let Err(error) = self.workspace.sources().add_project(&folder, &goal) {
            self.project_error = Some(tr!("Cannot add the project: {error}", error = error));
            cx.notify();
            return false;
        }
        self.project_error = None;
        for input in [&self.new_folder, &self.new_goal] {
            input.update(cx, |input, cx| input.set_value("", window, cx));
        }
        true
    }

    fn draft_is_dirty(&self, cx: &Context<Self>) -> bool {
        orbist_trace::skip!("Pure check for unsaved edits in automation draft editor");
        let name = self.forms.rule_name.read(cx).value();
        let what = self.forms.what.read(cx).value();
        let only_if = self.forms.only_if.read(cx).value();
        let time = self.forms.time.read(cx).value();
        let minutes = self.forms.minutes.read(cx).value();
        self.pages.rule.draft.as_ref().is_some_and(|d| d.dirty)
            || !name.trim().is_empty()
            || !what.trim().is_empty()
            || !only_if.trim().is_empty()
            || (!time.trim().is_empty() && time.trim() != "09:00")
            || (!minutes.trim().is_empty() && minutes.trim() != "30")
    }

    #[allow(clippy::too_many_lines)]
    fn handle_automation_intent(
        &mut self,
        intent: &Intent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match intent {
            Intent::NewRuleDraft => {
                if self.pages.rule.draft.is_some() {
                    return true;
                }
                orbist_trace::event!("desktop.rule_draft_opened");
                let project = self
                    .sources()
                    .projects()
                    .into_iter()
                    .next()
                    .map_or_default(|p| (Some(p.id), p.project.name));
                for (field, val) in [
                    (&self.forms.rule_name, ""),
                    (&self.forms.what, ""),
                    (&self.forms.only_if, ""),
                    (&self.forms.time, "09:00"),
                    (&self.forms.zone_search, ""),
                    (&self.forms.minutes, "30"),
                ] {
                    field.update(cx, |input, cx| input.set_value(val, window, cx));
                }
                self.forms
                    .rule_name
                    .update(cx, |input, cx| input.focus(window, cx));
                self.pages.rule.simulation = None;
                self.pages.rule.notice = None;
                let (zone, zone_known) = self.sources().system_time_zone();
                self.pages.rule.draft = Some(crate::pages::RuleDraftState {
                    phase: pages::DraftPhase::Editing,
                    dirty: false,
                    pending_exit: None,
                    error: None,
                    what_error: None,
                    request_id: format!(
                        "rule-{}-{}",
                        std::process::id(),
                        std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .unwrap_or_default()
                            .as_nanos()
                    ),
                    project_id: project.0,
                    project: project.1,
                    frequency: "every day".to_owned(),
                    zone,
                    zone_fallback: !zone_known,
                    placement: orbist_engine::desktop::RulePlacement::Auto,
                    fallback_to_auto: false,
                });
                true
            }
            Intent::BackFromRuleDraft => {
                if self.draft_is_dirty(cx) {
                    if let Some(draft) = &mut self.pages.rule.draft {
                        draft.phase = pages::DraftPhase::ConfirmDiscard;
                        draft.pending_exit = None;
                    }
                } else {
                    self.pages.rule.draft = None;
                    self.pages.rule.simulation = None;
                    self.root_focus.focus(window, cx);
                }
                true
            }
            Intent::KeepRuleDraft => {
                if let Some(draft) = &mut self.pages.rule.draft {
                    draft.phase = pages::DraftPhase::Editing;
                    draft.pending_exit = None;
                }
                true
            }
            Intent::DiscardRuleDraft => {
                orbist_trace::event!("desktop.rule_draft_discarded");
                let exit = self
                    .pages
                    .rule
                    .draft
                    .as_mut()
                    .and_then(|draft| draft.pending_exit.take());
                self.pages.rule.draft = None;
                self.pages.rule.simulation = None;
                match exit {
                    Some(pages::DraftExit::Open(tab)) => {
                        self.pages.open(tab, self.workspace.sources());
                        self.refresh_device(cx);
                        self.fill_forms(window, cx);
                        self.refresh(window, cx);
                    }
                    Some(pages::DraftExit::CloseSettings) => self.dismiss(window, cx),
                    Some(pages::DraftExit::Quit) => cx.quit(),
                    None => self.root_focus.focus(window, cx),
                }
                true
            }
            Intent::SetRule(idx, choice) if *idx == usize::MAX => {
                let reset = matches!(choice, crate::sources::RuleChoice::Project(id, _) if self.pages.rule.draft.as_ref().is_some_and(|draft| draft.project_id != Some(*id) && !self.sources().rule_pin_fits(Some(*id), &draft.placement)));
                if let Some(draft) = &mut self.pages.rule.draft {
                    draft.dirty = true;
                    match choice {
                        crate::sources::RuleChoice::Frequency(f) => draft.frequency.clone_from(f),
                        crate::sources::RuleChoice::Zone(z) => {
                            draft.zone.clone_from(z);
                            draft.zone_fallback = false;
                            self.forms
                                .zone_search
                                .update(cx, |input, cx| input.set_value("", window, cx));
                        }
                        crate::sources::RuleChoice::Project(id, p) => {
                            draft.project_id = Some(*id);
                            draft.project.clone_from(p);
                            self.pages.rule.simulation = None;
                            if reset {
                                draft.placement = orbist_engine::desktop::RulePlacement::Auto;
                                draft.fallback_to_auto = false;
                                draft.error = Some(format!(
                                    "{} · {}",
                                    tr!("No eligible agent for this project"),
                                    tr!("Auto (let Orbist decide)")
                                ));
                            }
                        }
                    }
                    self.pages.menu = None;
                }
                true
            }
            Intent::SetRule(_, crate::sources::RuleChoice::Zone(_)) => {
                self.forms
                    .zone_search
                    .update(cx, |input, cx| input.set_value("", window, cx));
                false
            }
            Intent::SetRule(index, crate::sources::RuleChoice::Project(id, _)) => {
                self.pages.rule.simulation = None;
                if self.sources().rules().get(*index).is_some_and(|r| {
                    r.project_id != Some(*id)
                        && !self.sources().rule_pin_fits(Some(*id), &r.placement)
                }) {
                    self.pages.rule.notice = Some(format!(
                        "{} · {}",
                        tr!("No eligible agent for this project"),
                        tr!("Auto (let Orbist decide)")
                    ));
                }
                false
            }
            Intent::SaveRuleDraft => {
                let Some(mut state) = self.pages.rule.draft.clone() else {
                    return true;
                };
                if state.phase == pages::DraftPhase::Saving {
                    return true;
                }
                state.phase = pages::DraftPhase::Saving;
                state.error = None;
                self.pages.rule.draft = Some(state.clone());

                let name = self.forms.rule_name.read(cx).value().trim().to_owned();
                let what = self.forms.what.read(cx).value().to_string();
                let only_if = self.forms.only_if.read(cx).value().to_string();
                let time = self.forms.time.read(cx).value().trim().to_owned();
                let minutes = self
                    .forms
                    .minutes
                    .read(cx)
                    .value()
                    .trim()
                    .parse::<u16>()
                    .unwrap_or(30);
                let when = if matches!(state.frequency.as_str(), "issue" | "pull_request") {
                    state.frequency.clone()
                } else {
                    crate::sources::format_schedule(&state.frequency, &time)
                };
                let draft = crate::sources::RuleDraft {
                    when,
                    what,
                    only_if,
                    minutes,
                };
                match self.sources().create_rule_draft(
                    &state.request_id,
                    &name,
                    state.project_id,
                    &draft,
                    &state.zone,
                    &state.placement,
                    state.fallback_to_auto,
                ) {
                    Ok(index) => {
                        orbist_trace::event!("desktop.rule_draft_saved", "index": index);
                        self.pages
                            .open(SettingsTab::AutomationRule(index), self.workspace.sources());
                        self.pages.rule.notice = Some(tr!("Saved automation draft").to_owned());
                        self.fill_forms(window, cx);
                    }
                    Err(err) => {
                        state.phase = pages::DraftPhase::Editing;
                        state.error = Some(err);
                        self.pages.rule.draft = Some(state);
                    }
                }
                true
            }
            Intent::SetRuleAuto(index, auto) => {
                let project = if *index == usize::MAX {
                    self.pages.rule.draft.as_ref().and_then(|d| d.project_id)
                } else {
                    self.sources()
                        .rules()
                        .into_iter()
                        .nth(*index)
                        .and_then(|r| r.project_id)
                };
                let placement = if *auto {
                    orbist_engine::desktop::RulePlacement::Auto
                } else {
                    let devices = self.sources().available_rule_devices(project);
                    let Some((device, harness, account)) =
                        devices.into_iter().find_map(|(id, _, agents)| {
                            agents
                                .into_iter()
                                .next()
                                .map(|(driver, account)| (id, driver, account))
                        })
                    else {
                        let message = tr!("No eligible agent for this project").to_owned();
                        if let Some(draft) = &mut self.pages.rule.draft {
                            draft.error = Some(message);
                        } else {
                            self.pages.rule.notice = Some(message);
                        }
                        return true;
                    };
                    orbist_engine::desktop::RulePlacement::Pinned {
                        device,
                        harness,
                        account,
                        model: None,
                    }
                };
                self.run_setting(
                    &Intent::SetRulePlacement(*index, placement, false),
                    window,
                    cx,
                );
                true
            }
            Intent::SetRulePlacement(index, placement, fallback) => {
                self.pages.rule.simulation = None;
                if *index == usize::MAX {
                    if let Some(draft) = &mut self.pages.rule.draft {
                        draft.dirty = true;
                        draft.placement = placement.clone();
                        draft.fallback_to_auto = *fallback;
                        draft.error = None;
                    }
                } else {
                    self.pages.rule.notice = self
                        .sources()
                        .set_rule_placement(*index, placement, *fallback)
                        .err();
                }
                self.pages.menu = None;
                true
            }
            Intent::SimulateRule(index) => {
                let what = self.forms.what.read(cx).value().to_string();
                let only_if = self.forms.only_if.read(cx).value().to_string();
                let time = self.forms.time.read(cx).value().trim().to_owned();
                if *index == usize::MAX {
                    if what.trim().is_empty() {
                        self.pages.rule.simulation = None;
                        if let Some(draft) = &mut self.pages.rule.draft {
                            draft.what_error = Some(
                                tr!("Describe what should happen before simulating.").to_owned(),
                            );
                        }
                        return true;
                    }
                    orbist_trace::event!("desktop.rule_simulated");
                    let draft_snapshot = self.pages.rule.draft.as_mut().map(|draft| {
                        draft.what_error = None;
                        (
                            draft.frequency.clone(),
                            draft.zone.clone(),
                            draft.project_id,
                            draft.placement.clone(),
                            draft.fallback_to_auto,
                        )
                    });
                    if let Some((frequency, zone, project, placement, fallback_to_auto)) =
                        draft_snapshot
                    {
                        let when = if matches!(frequency.as_str(), "issue" | "pull_request") {
                            frequency
                        } else {
                            crate::sources::format_schedule(&frequency, &time)
                        };
                        let sim = self.sources().simulate_rule(
                            None,
                            &when,
                            &what,
                            &only_if,
                            &zone,
                            project,
                            &placement,
                            fallback_to_auto,
                        );
                        self.pages.rule.simulation = Some(sim);
                    }
                } else if let Some(rule) = self.sources().rules().into_iter().nth(*index) {
                    orbist_trace::event!("desktop.rule_simulated");
                    let (freq, _) = rule.schedule();
                    let when = if matches!(freq, "issue" | "pull_request") {
                        freq.to_owned()
                    } else {
                        crate::sources::format_schedule(freq, &time)
                    };
                    let sim = self.sources().simulate_rule(
                        Some(*index),
                        &when,
                        &what,
                        &only_if,
                        &rule.zone,
                        rule.project_id,
                        &rule.placement,
                        rule.fallback_to_auto,
                    );
                    self.pages.rule.simulation = Some(sim);
                }
                true
            }
            Intent::RetryRuleRun(index, occurrence) => {
                orbist_trace::event!("desktop.rule_run_retried", "rule": *index);
                self.pages.rule.notice = match self.sources().retry_run(*index, occurrence) {
                    Ok(()) => Some(tr!("Retry requested").to_owned()),
                    Err(err) => Some(err),
                };
                true
            }
            _ => false,
        }
    }

    fn clear_project_drafts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        orbist_trace::skip!("Clears per-project drafts on scope switch so edits never leak");
        for field in [
            &self.forms.rename,
            &self.forms.tag,
            &self.forms.cap,
            &self.forms.spec_path,
            &self.forms.shared_instructions,
            &self.forms.private_instructions,
            &self.forms.repo,
            &self.forms.move_repo,
        ] {
            field.update(cx, |input, cx| input.set_value("", window, cx));
        }
    }

    fn record_skill_result(
        &mut self,
        slug: String,
        name: String,
        ok: bool,
        summary: String,
        failed_step: Option<usize>,
    ) {
        orbist_trace::skip!("Records dry-run skill test result in session state");
        self.pages.skill.recent_results.retain(|r| r.slug != slug);
        self.pages.skill.recent_results.insert(
            0,
            crate::pages::SkillTestResult {
                slug,
                name,
                ok,
                summary,
                failed_step,
            },
        );
        self.pages.skill.recent_results.truncate(6);
    }

    fn skill_unavailable(&mut self) {
        orbist_trace::event!("desktop.skill_unavailable");
        self.pages.skill.notice = Some(crate::pages::SkillNotice {
            message: tr!("Unavailable").to_owned(),
            is_error: true,
            action_label: None,
            action_slug: None,
            open_editor: false,
            reload: false,
        });
    }

    fn open_skill_editor(
        &mut self,
        slug: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        orbist_trace::skip!("Populates the skill editor from current skill state");
        let Some(skill) = self
            .sources()
            .skill_items()
            .into_iter()
            .find(|s| s.slug == slug || s.name == slug)
        else {
            self.skill_unavailable();
            return true;
        };
        let (name, description, body, disk_hash) =
            (skill.name, skill.description, skill.body, skill.disk_hash);
        self.forms
            .skill_name
            .update(cx, |input, cx| input.set_value(&name, window, cx));
        self.forms
            .skill_description
            .update(cx, |input, cx| input.set_value(&description, window, cx));
        self.forms
            .skill_body
            .update(cx, |input, cx| input.set_value(&body, window, cx));
        self.pages.skill.viewing = None;
        self.pages.skill.last_validation = None;
        self.pages.skill.last_preview = None;
        self.pages.skill.editing = Some(crate::pages::SkillEditor {
            is_new: false,
            project: skill.project,
            original_slug: Some(skill.slug.clone()),
            loaded_name: name,
            enabled: skill.on,
            confirm_delete: false,
            disk_hash,
            changed_on_disk: false,
        });
        self.pages.skill.highlight = Some(skill.slug);
        true
    }

    #[allow(clippy::too_many_lines)]
    fn handle_skill_intent(
        &mut self,
        intent: &Intent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match intent {
            Intent::Open(SettingsTab::ProjectPage(index)) => {
                if self.pages.draft_project != Some(*index) {
                    self.clear_project_drafts(window, cx);
                    self.pages.draft_project = Some(*index);
                    self.pages.validated_project = None;
                }
                false
            }
            Intent::ValidateProject(index) => {
                orbist_trace::event!("desktop.project_validated", "project": *index);
                self.pages.validated_project = Some(*index);
                true
            }
            Intent::ProjectRecovery(index, target) => {
                orbist_trace::event!("desktop.project_recovery", "project": *index, "target": *target);
                let sources = self.workspace.sources();
                match *target {
                    "accounts" => self.pages.open(SettingsTab::Intelligence, sources),
                    "devices" => self.pages.open(SettingsTab::Devices, sources),
                    "folder" => {
                        self.pages.open(SettingsTab::Projects, sources);
                        self.pages.menu = Some(boards::projects::FOLDER_FORM.to_owned());
                    }
                    "repository" | "cap" => {
                        self.pages.open(SettingsTab::ProjectPage(*index), sources);
                    }
                    _ => {}
                }
                true
            }
            Intent::ViewSkill(slug) => {
                orbist_trace::event!("desktop.skill_viewed", "slug": slug);
                self.pages.skill.editing = None;
                if !self
                    .sources()
                    .skill_items()
                    .iter()
                    .any(|item| item.slug == *slug)
                {
                    self.skill_unavailable();
                    return true;
                }
                self.pages.skill.viewing = Some(slug.clone());
                self.pages.skill.highlight = Some(slug.clone());
                true
            }
            Intent::CloseSkillView => {
                self.pages.skill.viewing = None;
                true
            }
            Intent::NewSkill => {
                orbist_trace::event!("desktop.skill_new");
                for field in [
                    &self.forms.skill_name,
                    &self.forms.skill_description,
                    &self.forms.skill_sample,
                ] {
                    field.update(cx, |input, cx| input.set_value("", window, cx));
                }
                self.forms.skill_body.update(cx, |input, cx| {
                    input.set_value("", window, cx);
                });
                self.pages.skill.viewing = None;
                self.pages.skill.last_validation = None;
                self.pages.skill.last_preview = None;
                self.pages.skill.notice = None;
                self.pages.skill.editing = Some(crate::pages::SkillEditor {
                    is_new: true,
                    project: 0,
                    original_slug: None,
                    loaded_name: String::new(),
                    enabled: true,
                    confirm_delete: false,
                    disk_hash: None,
                    changed_on_disk: false,
                });
                true
            }
            Intent::EditSkill(slug) => {
                orbist_trace::event!("desktop.skill_edit", "slug": slug);
                self.open_skill_editor(slug, window, cx)
            }
            Intent::ReloadSkill(slug) => {
                orbist_trace::event!("desktop.skill_reloaded", "slug": slug);
                let typed_name = self.pages.skill.editing.as_ref().and_then(|e| {
                    let current = self.forms.skill_name.read(cx).value().to_string();
                    (e.original_slug.as_deref() == Some(slug.as_str()) && current != e.loaded_name)
                        .then_some(current)
                });
                self.pages.skill.notice = None;
                let handled = self.open_skill_editor(slug, window, cx);
                if let Some(name) = typed_name {
                    self.forms
                        .skill_name
                        .update(cx, |input, cx| input.set_value(&name, window, cx));
                }
                handled
            }
            Intent::CancelSkillEdit => {
                self.pages.skill.editing = None;
                self.pages.skill.last_validation = None;
                self.pages.skill.last_preview = None;
                true
            }
            Intent::SkillScope(project) => {
                if let Some(editing) = &mut self.pages.skill.editing {
                    editing.project = *project;
                }
                true
            }
            Intent::CopyRunbook(name) => {
                orbist_trace::event!("desktop.skill_copied");
                match self.sources().copy_runbook_result(name) {
                    Ok(copy_name) => {
                        let slug = orbist_engine::work::runbook_to_skill_slug(&copy_name);
                        self.pages.skill.highlight = Some(slug.clone());
                        self.pages.skill.notice = Some(crate::pages::SkillNotice {
                            message: tr!("Copied as {name}", name = copy_name),
                            is_error: false,
                            action_label: Some(tr!("Edit").to_owned()),
                            action_slug: Some(slug.clone()),
                            open_editor: true,
                            reload: false,
                        });
                        let _ = self.open_skill_editor(&slug, window, cx);
                    }
                    Err(err) => {
                        let copy_name = orbist_engine::work::copy_skill_name(name);
                        let slug = orbist_engine::work::runbook_to_skill_slug(&copy_name);
                        let exists = err
                            == orbist_engine::work::MemoryError::AlreadyExists(copy_name.clone())
                                .to_string();
                        self.pages.skill.notice = Some(crate::pages::SkillNotice {
                            message: if exists {
                                tr!("{name} already exists", name = copy_name)
                            } else {
                                err
                            },
                            is_error: true,
                            action_label: exists.then(|| tr!("Open").to_owned()),
                            action_slug: exists.then_some(slug),
                            open_editor: false,
                            reload: false,
                        });
                    }
                }
                true
            }
            Intent::ToggleSkill(project, slug, enabled) => {
                orbist_trace::event!("desktop.skill_toggled", "slug": slug, "enabled": *enabled);
                if let Err(err) = self.sources().toggle_skill(*project, slug, *enabled) {
                    self.pages.skill.notice = Some(crate::pages::SkillNotice {
                        message: err,
                        is_error: true,
                        action_label: None,
                        action_slug: None,
                        open_editor: false,
                        reload: false,
                    });
                }
                true
            }
            Intent::SaveSkill => {
                let name = self.forms.skill_name.read(cx).value().to_string();
                let description = self.forms.skill_description.read(cx).value().to_string();
                let body = self.forms.skill_body.read(cx).value().to_string();
                let (project, enabled, expected_disk_hash, original_slug) = self
                    .pages
                    .skill
                    .editing
                    .as_ref()
                    .map_or((0, true, None, None), |e| {
                        (
                            e.project,
                            e.enabled,
                            e.disk_hash.clone(),
                            e.original_slug.clone(),
                        )
                    });
                let validation = orbist_engine::work::validate_skill(&name, &description, &body);
                if !validation.ok {
                    self.pages.skill.last_validation = Some(validation.clone());
                    self.pages.skill.notice = Some(crate::pages::SkillNotice {
                        message: validation
                            .errors
                            .into_iter()
                            .map(|e| e.message)
                            .collect::<Vec<_>>()
                            .join("; "),
                        is_error: true,
                        action_label: None,
                        action_slug: None,
                        open_editor: false,
                        reload: false,
                    });
                    return true;
                }
                match self.sources().save_skill_checked(
                    project,
                    original_slug.as_deref(),
                    &name,
                    &description,
                    &body,
                    enabled,
                    expected_disk_hash.as_deref(),
                ) {
                    Ok(saved) => {
                        orbist_trace::event!("desktop.skill_saved", "slug": saved.slug);
                        self.pages.skill.highlight = Some(saved.slug.clone());
                        self.pages.skill.editing = Some(crate::pages::SkillEditor {
                            is_new: false,
                            project: saved.project,
                            original_slug: Some(saved.slug.clone()),
                            loaded_name: saved.name.clone(),
                            enabled: saved.on,
                            confirm_delete: false,
                            disk_hash: saved.disk_hash,
                            changed_on_disk: false,
                        });
                        self.pages.skill.last_validation = Some(validation);
                        self.pages.skill.notice = Some(crate::pages::SkillNotice {
                            message: tr!("Saved {name}", name = saved.name),
                            is_error: false,
                            action_label: Some(tr!("View").to_owned()),
                            action_slug: Some(saved.slug),
                            open_editor: false,
                            reload: false,
                        });
                    }
                    Err(err) if err.starts_with("changed_on_disk:") => {
                        if let Some(editing) = &mut self.pages.skill.editing {
                            editing.changed_on_disk = true;
                        }
                        let slug = original_slug.unwrap_or(validation.slug);
                        self.pages.skill.notice = Some(crate::pages::SkillNotice {
                            message: tr!("This skill changed on disk. Reload it before saving.")
                                .to_owned(),
                            is_error: true,
                            action_label: Some(tr!("Reload").to_owned()),
                            action_slug: Some(slug),
                            open_editor: false,
                            reload: true,
                        });
                    }
                    Err(err) => {
                        self.pages.skill.notice = Some(crate::pages::SkillNotice {
                            message: err,
                            is_error: true,
                            action_label: None,
                            action_slug: None,
                            open_editor: false,
                            reload: false,
                        });
                    }
                }
                true
            }
            Intent::ValidateSkill => {
                let name = self.forms.skill_name.read(cx).value().to_string();
                let description = self.forms.skill_description.read(cx).value().to_string();
                let body = self.forms.skill_body.read(cx).value().to_string();
                let validation = orbist_engine::work::validate_skill(&name, &description, &body);
                let ok = validation.ok;
                let failed_step = validation.errors.first().and_then(|e| e.step_index);
                let summary = if ok {
                    tr!("Validation passed").to_owned()
                } else {
                    validation.errors.first().map_or_else(
                        || tr!("Validation failed").to_owned(),
                        |e| e.message.clone(),
                    )
                };
                let slug = validation.slug.clone();
                self.pages.skill.last_validation = Some(validation);
                self.record_skill_result(slug, name, ok, summary, failed_step);
                true
            }
            Intent::PreviewSkill => {
                let name = self.forms.skill_name.read(cx).value().to_string();
                let description = self.forms.skill_description.read(cx).value().to_string();
                let body = self.forms.skill_body.read(cx).value().to_string();
                let sample = self.forms.skill_sample.read(cx).value().to_string();
                let mut preview =
                    orbist_engine::work::preview_skill(&name, &description, &body, &sample);
                let outcome = if preview.ok {
                    tr!("Passed")
                } else {
                    tr!("Failed")
                };
                preview.summary = tr!(
                    "{outcome} · {count} steps · No side effects ran",
                    outcome = outcome,
                    count = preview.steps.len()
                );
                let ok = preview.ok;
                let failed_step = preview.errors.first().and_then(|e| e.step_index);
                let summary = preview.summary.clone();
                let slug = orbist_engine::work::runbook_to_skill_slug(&name);
                orbist_trace::event!("desktop.skill_previewed", "ok": ok, "steps": preview.steps.len());
                self.pages.skill.last_preview = Some(preview);
                self.record_skill_result(slug, name, ok, summary, failed_step);
                true
            }
            Intent::PromptDeleteSkill => {
                if let Some(editing) = &mut self.pages.skill.editing {
                    editing.confirm_delete = true;
                }
                true
            }
            Intent::CancelDeleteSkill => {
                if let Some(editing) = &mut self.pages.skill.editing {
                    editing.confirm_delete = false;
                }
                true
            }
            Intent::ConfirmDeleteSkill(project, slug) => {
                orbist_trace::event!("desktop.skill_deleted", "slug": slug);
                let expected_disk_hash = self
                    .pages
                    .skill
                    .editing
                    .as_ref()
                    .and_then(|e| e.disk_hash.as_deref());
                match self
                    .sources()
                    .delete_skill(*project, slug, expected_disk_hash)
                {
                    Ok(()) => {
                        self.pages.skill.editing = None;
                        self.pages.skill.viewing = None;
                        self.pages.skill.highlight = None;
                        self.pages.skill.notice = Some(crate::pages::SkillNotice {
                            message: tr!("Skill deleted").to_owned(),
                            is_error: false,
                            action_label: None,
                            action_slug: None,
                            open_editor: false,
                            reload: false,
                        });
                    }
                    Err(err) if err.starts_with("changed_on_disk:") => {
                        if let Some(editing) = &mut self.pages.skill.editing {
                            editing.changed_on_disk = true;
                        }
                        self.pages.skill.notice = Some(crate::pages::SkillNotice {
                            message: tr!("This skill changed on disk. Reload it before saving.")
                                .to_owned(),
                            is_error: true,
                            action_label: Some(tr!("Reload").to_owned()),
                            action_slug: Some(slug.clone()),
                            open_editor: false,
                            reload: true,
                        });
                    }
                    Err(err) => {
                        self.pages.skill.notice = Some(crate::pages::SkillNotice {
                            message: err,
                            is_error: true,
                            action_label: None,
                            action_slug: None,
                            open_editor: false,
                            reload: false,
                        });
                    }
                }
                true
            }
            Intent::OpenSkillsFolder => {
                orbist_trace::event!("desktop.skills_folder_opened");
                match self.sources().open_skills_folder() {
                    Ok(outcome) => {
                        let path = outcome.path;
                        let opened = outcome.opened;
                        let message = if opened {
                            tr!("Opened {path}", path = path)
                        } else if let Some(note) = outcome.note {
                            let note = match note {
                                crate::sources::SkillsFolderNote::Ready => {
                                    tr!("Folder ready").to_owned()
                                }
                                crate::sources::SkillsFolderNote::OpenerFailed {
                                    program,
                                    error,
                                } => tr!(
                                    "Could not open file manager ({program}): {error}",
                                    program = program,
                                    error = error
                                ),
                                crate::sources::SkillsFolderNote::Message(text) => text,
                            };
                            tr!("{note}: {path}", note = note, path = path)
                        } else {
                            tr!("Skills folder: {path}", path = path)
                        };
                        self.pages.skill.notice = Some(crate::pages::SkillNotice {
                            message,
                            is_error: !opened,
                            action_label: None,
                            action_slug: None,
                            open_editor: false,
                            reload: false,
                        });
                    }
                    Err(err) => {
                        self.pages.skill.notice = Some(crate::pages::SkillNotice {
                            message: err,
                            is_error: true,
                            action_label: None,
                            action_slug: None,
                            open_editor: false,
                            reload: false,
                        });
                    }
                }
                true
            }
            _ => false,
        }
    }

    fn project_form(
        &mut self,
        intent: &Intent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        orbist_trace::skip!("Project defaults and registration contain private folder paths");
        if let Intent::SaveProjectDefaults(reset) = intent {
            let key = self.forms.task_key.read(cx).value().trim().to_owned();
            let path = self.forms.destination.read(cx).value().trim().to_owned();
            self.pages.settings_error = if *reset {
                self.sources().set_projects_home("~").err()
            } else if key.is_empty()
                || key.len() > 16
                || !key.bytes().all(|b| b.is_ascii_alphanumeric())
            {
                Some(tr!("Use 1 to 16 letters or digits").into())
            } else {
                self.sources()
                    .set_projects_home(&path)
                    .map(|()| self.sources().set_task_key(&key))
                    .err()
            };
            if self.pages.settings_error.is_none() {
                self.fill_forms(window, cx);
            }
            cx.notify();
            return true;
        }
        *intent == Intent::AddProject && !self.submit_project(window, cx)
    }

    fn guard_rule_draft(&mut self, intent: &Intent, cx: &mut Context<Self>) -> bool {
        orbist_trace::skip!("Setting action recorded before draft navigation");
        if self.pages.rule.draft.is_some() {
            match intent {
                Intent::Open(tab) if *tab == self.pages.tab => return true,
                Intent::Open(tab) => {
                    if self.draft_is_dirty(cx) {
                        if let Some(draft) = &mut self.pages.rule.draft {
                            draft.phase = pages::DraftPhase::ConfirmDiscard;
                            draft.pending_exit = Some(pages::DraftExit::Open(*tab));
                        }
                        cx.notify();
                        return true;
                    }
                    self.pages.rule.draft = None;
                    self.pages.rule.simulation = None;
                }
                Intent::Close => {
                    if self.draft_is_dirty(cx) {
                        if let Some(draft) = &mut self.pages.rule.draft {
                            draft.phase = pages::DraftPhase::ConfirmDiscard;
                            draft.pending_exit = Some(pages::DraftExit::CloseSettings);
                        }
                        cx.notify();
                        return true;
                    }
                    self.pages.rule.draft = None;
                    self.pages.rule.simulation = None;
                }
                _ => {}
            }
        }
        false
    }

    fn start_page(&mut self, tab: SettingsTab) {
        orbist_trace::skip!("Clears page-only state; run_setting records the page change");
        self.recording = None;
        self.key_test_mode = false;
        self.key_test_result = None;
        self.collision = None;
        if tab == SettingsTab::Keyboard {
            self.key_cleaned_shown = true;
        } else if self.key_cleaned_shown {
            self.key_cleaned_notice = None;
        }
        self.settings_scroll.set_offset(gpui::Point::default());
    }

    pub(crate) fn run_setting(
        &mut self,
        intent: &Intent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        orbist_trace::event!("desktop.setting_action", "action": intent.as_ref());
        if self.guard_rule_draft(intent, cx) {
            return;
        }
        if matches!(
            intent,
            Intent::Theme(_)
                | Intent::CustomTheme(_)
                | Intent::ResetAppearance
                | Intent::CardSize(_)
                | Intent::NextFont(_)
                | Intent::NextStyle
                | Intent::Size(_)
                | Intent::Wash(_)
        ) {
            self.appearance_undo = Some((intent.clone(), self.sources().appearance()));
        }
        if self.handle_theme_intent(intent, window, cx) {
            return;
        }
        if let Intent::Open(tab) = intent {
            self.start_page(*tab);
        }
        if let Intent::MediaForm(kind) = intent {
            if kind.is_none()
                || self
                    .forms
                    .media_draft_kind
                    .is_some_and(|current| Some(current) != *kind)
            {
                for field in [
                    &self.forms.search_api_key,
                    &self.forms.search_endpoint,
                    &self.forms.search_provider,
                ] {
                    field.update(cx, |input, cx| input.set_value("", window, cx));
                }
            }
            self.forms.media_draft_kind = *kind;
        }
        if self.mcp_setting(intent, window, cx) {
            cx.notify();
            return;
        }
        if self.handle_automation_intent(intent, window, cx) {
            cx.notify();
            return;
        }
        if self.handle_skill_intent(intent, window, cx) {
            if self.pages.tab == SettingsTab::Runbooks
                && !matches!(intent, Intent::ToggleSkill(..) | Intent::SkillScope(_))
            {
                self.settings_scroll.set_offset(gpui::Point::default());
            }
            cx.notify();
            return;
        }
        if matches!(intent, Intent::NeedsAccount)
            || (matches!(intent, Intent::Ask(_))
                && self.sources().intelligence().accounts.is_empty())
        {
            return;
        }
        if let Intent::Update(action) = intent {
            self.update_action(*action, cx);
            if matches!(action, crate::updates::Action::Later) {
                self.root_focus.focus(window, cx);
            }
            return;
        }
        if self.handle_data_intent(intent, window, cx) {
            return;
        }
        let prepared = self.prepare_cloud_intent(intent, window, cx);
        let intent = prepared.as_ref().unwrap_or(intent);
        if self.project_form(intent, window, cx) {
            return;
        }
        self.handle_context_intent(intent, window, cx);
        if let Intent::OpenSignInUrl(url) = intent
            && (orbist_protocol::account::is_vendor_url(url)
                || url == "https://github.com/orbister/orbist/issues/216")
        {
            open_url(url, cx);
        }
        if let Intent::CopyInvite(link) | Intent::CopySignIn(link) = intent {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(link.clone()));
        }
        if let Intent::Login { mode, account } = intent {
            self.choose_login(mode, account.as_deref(), window, cx);
            return;
        }
        let reworded = self
            .reworded(intent, window, cx)
            .or_else(|| self.drafted(intent, cx))
            .or_else(|| self.secret_entry(intent, window, cx));
        let intent = reworded.as_ref().unwrap_or(intent);
        self.apply_setting(intent, window, cx);
    }

    fn apply_setting(&mut self, intent: &Intent, window: &mut Window, cx: &mut Context<Self>) {
        orbist_trace::skip!("Apply the prepared setting traced by run_setting");
        let workspace_changed = matches!(intent, Intent::WorkspaceSwitch(name) if name != &self.sources().active_workspace());
        match pages::apply(intent, self.workspace.sources(), &mut self.pages) {
            Effect::Size(scale) => self.set_scale(scale, window, cx),
            Effect::ReduceMotion(reduced) => {
                cx.set_reduce_motion(self.toolbar.system_reduced || reduced);
            }
            Effect::None => {}
        }
        if matches!(intent, Intent::NextLanguage) {
            self.refresh_locale(window, cx);
        }
        if workspace_changed && self.pages.settings_error.is_none() {
            self.clear_scoped_secrets(window, cx);
        }
        if matches!(intent, Intent::ConfigureSearchService { .. })
            && self.pages.settings_error.is_none()
        {
            for field in [
                &self.forms.search_api_key,
                &self.forms.search_endpoint,
                &self.forms.search_provider,
            ] {
                field.update(cx, |input, cx| input.set_value("", window, cx));
            }
            self.forms.media_draft_kind = None;
        }
        if matches!(intent, Intent::Open(_)) {
            self.refresh_device(cx);
        }
        if matches!(
            intent,
            Intent::Open(SettingsTab::DeviceHealth(_))
                | Intent::ReviewConfiguration(..)
                | Intent::Configuration(..)
        ) {
            self.check_configuration(intent, cx);
        }
        if let Intent::CyclePanel(name) | Intent::RemovePanel(name) = intent {
            self.follow_panel(name, cx);
        }
        if *intent == Intent::Close {
            self.dismiss(window, cx);
        }
        if matches!(intent, Intent::Project(_, ProjectChange::Tag(_))) {
            self.forms
                .tag
                .update(cx, |input, cx| input.set_value("", window, cx));
        }
        if let Intent::Ask(text) = intent {
            self.dismiss(window, cx);
            let text = text.clone();
            self.composer
                .update(cx, |input, cx| input.set_value(text, window, cx));
        }
        if matches!(intent, Intent::InvitePhone)
            || matches!(intent, Intent::Menu(name) if name == pages::PHONE_DIALOG)
        {
            self.sync_focus(window, cx);
        }
        self.restyle(intent, window, cx);
        if matches!(intent, Intent::Open(_)) {
            self.fill_forms(window, cx);
        }
        self.refresh(window, cx);
        cx.notify();
    }

    fn start_key_test(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        orbist_trace::event!("desktop.shortcut_test_started");
        self.recording = None;
        self.collision = None;
        self.key_test_mode = true;
        self.key_test_result = Some(tr!("Press a shortcut to see its action.").to_owned());
        self.root_focus.focus(window, cx);
        cx.notify();
    }

    fn undo_appearance(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        orbist_trace::event!("desktop.appearance_undo");
        let Some((intent, previous)) = self.appearance_undo.take() else {
            return;
        };
        let mut current = self.sources().appearance();
        match intent {
            Intent::Theme(_) | Intent::CustomTheme(_) => {
                current.theme = previous.theme;
                current.custom_theme = previous.custom_theme;
            }
            Intent::ResetAppearance => {
                let language = current.language;
                let volume = current.volume;
                let pause_when_away = current.pause_when_away;
                let notice_sound = current.notice_sound;
                current = previous;
                current.language = language;
                current.volume = volume;
                current.pause_when_away = pause_when_away;
                current.notice_sound = notice_sound;
            }
            Intent::Size(_) => current.scale = previous.scale,
            Intent::Wash(_) => current.wash = previous.wash,
            Intent::CardSize(_) => current.card_size = previous.card_size,
            Intent::NextFont(0) => current.app_font = previous.app_font,
            Intent::NextFont(1) => current.reading_font = previous.reading_font,
            Intent::NextFont(_) => current.code_font = previous.code_font,
            Intent::NextStyle => current.style = previous.style,
            _ => return,
        }
        self.sources().set_appearance(current.clone());
        self.apply_theme(window, cx);
        self.set_scale(Scale::Percent(current.scale.clamp(64, 150)), window, cx);
        self.apply_card_size();
        self.refresh(window, cx);
        cx.notify();
    }

    fn restyle(&mut self, intent: &Intent, window: &mut Window, cx: &mut Context<Self>) {
        orbist_trace::skip!("Applies an appearance choice run_setting already traced");
        if matches!(
            intent,
            Intent::Theme(_)
                | Intent::CustomTheme(_)
                | Intent::ResetAppearance
                | Intent::NextFont(_)
                | Intent::NextStyle
        ) {
            self.apply_theme(window, cx);
        }
        if matches!(intent, Intent::CardSize(_) | Intent::ResetAppearance) {
            self.apply_card_size();
        }
        if matches!(intent, Intent::ResetAppearance) {
            let scale = self.sources().appearance().scale;
            self.set_scale(Scale::clamped(scale), window, cx);
            cx.set_reduce_motion(
                self.toolbar.system_reduced || self.sources().appearance().reduced_motion,
            );
        }
    }

    fn handle_context_intent(
        &mut self,
        intent: &Intent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        orbist_trace::skip!("Called from run_setting which records desktop.setting_action");
        match intent {
            Intent::WorkspaceCreate => {
                let name = self.forms.workspace.read(cx).value().trim().to_owned();
                if !name.is_empty() {
                    self.pages.settings_error =
                        self.workspace.sources().create_workspace(&name).err();
                    self.forms
                        .workspace
                        .update(cx, |input, cx| input.set_value("", window, cx));
                }
            }
            Intent::AddRepository(index) => {
                let folder = self.forms.repo.read(cx).value().trim().to_owned();
                if !folder.is_empty() {
                    self.pages.settings_error = self
                        .workspace
                        .sources()
                        .add_repository(*index, &folder)
                        .err();
                    self.forms
                        .repo
                        .update(cx, |input, cx| input.set_value("", window, cx));
                }
            }
            Intent::MoveRepository(project, repository) => {
                let dest = self.forms.move_repo.read(cx).value().trim().to_owned();
                if !dest.is_empty() {
                    self.pages.settings_error = self
                        .workspace
                        .sources()
                        .move_repository(*project, *repository, &dest)
                        .err();
                    self.forms
                        .move_repo
                        .update(cx, |input, cx| input.set_value("", window, cx));
                }
            }
            Intent::SaveInstructions(index) => {
                let shared = self
                    .forms
                    .shared_instructions
                    .read(cx)
                    .value()
                    .trim()
                    .to_owned();
                let private = self
                    .forms
                    .private_instructions
                    .read(cx)
                    .value()
                    .trim()
                    .to_owned();
                self.pages.settings_error = self
                    .workspace
                    .sources()
                    .save_instructions(*index, &shared, &private)
                    .err();
            }
            Intent::ApproveSuggestion {
                project,
                kind,
                subject,
                personal,
                receipt,
            } => {
                let typed = self.wording.read(cx).value().trim().to_owned();
                let wording = (!typed.is_empty()).then_some(typed.as_str());
                self.workspace
                    .sources()
                    .approve_suggestion(*project, kind, subject, wording, *personal, receipt);
                if wording.is_some() {
                    self.wording
                        .update(cx, |input, cx| input.set_value("", window, cx));
                }
            }
            _ => {}
        }
    }

    fn reworded(
        &mut self,
        intent: &Intent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Intent> {
        if *intent != Intent::ApproveProposal {
            return None;
        }
        let wording = self.wording.read(cx).value().trim().to_owned();
        if wording.is_empty() {
            return None;
        }
        self.wording
            .update(cx, |input, cx| input.set_value("", window, cx));
        Some(Intent::ApproveWording(wording))
    }

    pub fn show_keyboard_page(&mut self, cx: &mut Context<Self>) {
        self.pages.tab = SettingsTab::Keyboard;
        cx.notify();
    }

    fn viewer_key(&mut self, keystroke: &gpui::Keystroke, cx: &mut Context<Self>) {
        orbist_trace::skip!("Pure viewer zoom/save key dispatch");
        if self.keymap.matches(Command::Save, &spelled(keystroke)) {
            self.save_viewed(cx);
            return;
        }
        match keystroke.key.as_str() {
            "+" | "=" => {
                let current = if self.zoom == 0 { 100 } else { self.zoom };
                self.zoom = (current + 25).min(400);
            }
            "-" => {
                let current = if self.zoom == 0 { 100 } else { self.zoom };
                self.zoom = current.saturating_sub(25).max(25);
            }
            "0" => self.zoom = 0,
            "1" => self.zoom = 100,
            _ => return,
        }
        cx.notify();
    }

    fn settings_key_down(
        &mut self,
        event: &KeyDownEvent,
        stroke: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        orbist_trace::skip!("Settings overlay key dispatch leaves scale tracing to run_setting");
        if matches!(stroke, "tab" | "shift-tab") {
            if event.keystroke.modifiers.shift {
                window.focus_prev(cx);
            } else {
                window.focus_next(cx);
            }
            self.settings_reveal.set(true);
            cx.stop_propagation();
            return;
        }
        if self.pages.tab == SettingsTab::Devices
            && matches!(stroke, ALLOW_DESKTOP_KEY | REFUSE_DESKTOP_KEY)
        {
            if !event.is_held
                && let Some(request) = self.desktop_request.take()
            {
                self.run_setting(
                    &Intent::DecideDesktop(request, stroke == ALLOW_DESKTOP_KEY),
                    window,
                    cx,
                );
            }
            return;
        }
        if let Some(intent) = self.invite_intent(stroke) {
            self.run_setting(&intent, window, cx);
        } else {
            let typing = event.prefer_character_input
                || window
                    .context_stack()
                    .iter()
                    .any(|context| context.contains("Input"));
            self.settings_key(&event.keystroke.key, typing, window, cx);
        }
    }

    #[allow(clippy::too_many_lines)]
    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        orbist_trace::skip!("Key dispatch leaves scale tracing to run_setting");
        if self.cleanup_dialog.is_some() {
            return;
        }
        let keystroke = &event.keystroke;
        if !event.is_held
            && !self.session.in_first_run()
            && self.session.overlay().is_none()
            && matches!(self.session.stage(), Stage::Orbit)
        {
            match spelled(keystroke).as_str() {
                "alt-m" => return self.toggle_talk(window, cx),
                "alt-b" if self.talk.recording.is_some() => return self.abandon(cx),
                _ => {}
            }
        }
        if self.session.in_first_run() && !self.connects_first_run() && !event.is_held {
            for (key, choice) in [("1", SignInChoice::GitHub), ("2", SignInChoice::Google)] {
                if spelled(keystroke) == primary_keystroke(key) {
                    self.account_choice(choice, window, cx);
                    return;
                }
            }
        }
        if matches!(self.session.stage(), Stage::Viewer(_)) {
            self.viewer_key(keystroke, cx);
            return;
        }
        let stroke = spelled(keystroke);
        if matches!(self.session.stage(), Stage::Record(_)) && self.session.overlay().is_none() {
            if let Ok(number @ 1..=7) = keystroke.key.parse::<usize>() {
                self.show_record_tab(number - 1, window, cx);
            }
            return;
        }
        if matches!(self.session.stage(), Stage::Board) && self.session.overlay().is_none() {
            if keystroke.key == "w" {
                self.open_overlay(Overlay::Cards, window, cx);
            }
            return;
        }
        if self.session.overlay() == Some(&Overlay::Settings) {
            self.settings_key_down(event, &stroke, window, cx);
            return;
        }
        if !matches!(
            self.session.overlay(),
            Some(Overlay::Cards | Overlay::TaskDetail(_))
        ) {
            return;
        }
        for number in 1..=4_usize {
            if stroke == primary_keystroke(&number.to_string()) {
                if self
                    .active_card()
                    .is_some_and(|card| !card.choices.is_empty())
                {
                    self.choose(number - 1, cx);
                } else {
                    self.press_primary_key(&stroke, window, cx);
                }
                return;
            }
        }
        self.press_primary_key(&stroke, window, cx);
    }

    fn regain_settings_focus(&self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        orbist_trace::skip!("Moves keyboard focus back to the window root and records nothing");
        let lost = self.session.overlay() == Some(&Overlay::Settings)
            && !self.root_focus.contains_focused(window, cx);
        if lost {
            self.root_focus.focus(window, cx);
        }
        lost
    }

    fn navigate_input(
        &mut self,
        stroke: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        orbist_trace::skip!("Navigation must not log recalled drafts or query text");
        if matches!(stroke, "up" | "down") {
            let older = stroke == "up";
            if self.query.focus_handle(cx).is_focused(window) {
                self.move_result(if older { -1 } else { 1 }, cx);
                cx.stop_propagation();
                return true;
            }
            if self.composer_is_focused(window, cx) {
                self.recall_message(older, window, cx);
                cx.stop_propagation();
                return true;
            }
        }
        false
    }

    fn shortcut(
        &mut self,
        event: &gpui::KeystrokeEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        orbist_trace::skip!("Shortcut dispatch must not record input or recalled text");
        if !event.keystroke.is_modifier_key() {
            self.hide_hints(cx);
        }
        if !event
            .context_stack
            .iter()
            .any(|context| context.contains(ROOT))
            && !self.regain_settings_focus(window, cx)
        {
            return;
        }
        let stroke = spelled(&event.keystroke);
        if self.cleanup_dialog.is_some() {
            cx.stop_propagation();
            if stroke == "escape" {
                self.close_cleanup_dialog(cx);
            }
            return;
        }
        if self.key_test_mode {
            self.key_test_mode = false;
            if self.session.overlay() == Some(&Overlay::Settings)
                && self.pages.tab == SettingsTab::Keyboard
            {
                cx.stop_propagation();
                if event.keystroke.is_modifier_key() {
                    self.key_test_mode = true;
                } else {
                    let action = reserved_action(&stroke)
                        .map(crate::locale::shown)
                        .or_else(|| {
                            Command::ALL
                                .into_iter()
                                .find(|&command| self.keymap.matches(command, &stroke))
                                .map(Command::name)
                        });
                    orbist_trace::event!("desktop.shortcut_test", "matched": action.is_some());
                    self.key_test_result = Some(action.map_or_else(
                        || tr!("No action assigned").to_owned(),
                        |name| tr!("Would run: {name}", name = name),
                    ));
                    cx.notify();
                }
                return;
            }
        }
        if let Some(command) = self.recording {
            cx.stop_propagation();
            if !event.keystroke.is_modifier_key() {
                let _collision_is_shown = self.record_key(command, &stroke, window, cx);
            }
            return;
        }
        if self.notification_key(&stroke, window, cx) {
            cx.stop_propagation();
            return;
        }
        if self.notification_focused(window, cx)
            || event.input_preference == gpui::InputPreference::CharacterInput
        {
            return;
        }
        if self.navigate_input(&stroke, window, cx) {
            return;
        }
        let keymap = if self.session.overlay() == Some(&Overlay::Settings)
            && self.pages.tab == SettingsTab::Keyboard
            && crate::keys::editor_navigation(&stroke)
        {
            &Keymap::default()
        } else {
            &self.keymap
        };
        let Some(command) = Command::ALL
            .into_iter()
            .find(|&command| keymap.matches(command, &stroke))
        else {
            return;
        };
        if event
            .context_stack
            .iter()
            .any(|context| context.contains("Input"))
            && !keymap.while_typing(command)
        {
            return;
        }
        self.dispatch_shortcut(command, window, cx);
    }

    fn dispatch_shortcut(&mut self, command: Command, window: &mut Window, cx: &mut Context<Self>) {
        orbist_trace::skip!("Dispatch an already matched shortcut");
        match command {
            Command::Search => self.open_overlay(Overlay::Search, window, cx),
            Command::Cards => self.open_overlay(Overlay::Cards, window, cx),
            Command::Settings => self.open_overlay(Overlay::Settings, window, cx),
            Command::Board => self.show_stage(Stage::Board, window, cx),
            Command::FindTask => {
                if self.session.panel() != Some(Panel::Tasks) {
                    self.toggle_panel(Panel::Tasks, cx);
                }
            }
            Command::MainMessage => self.main_message(window, cx),
            Command::SwitchFirstMate => {
                if !self.session.in_first_run() {
                    self.session.switch_recent();
                    self.show_first_mate(window, cx);
                }
            }
            Command::PreviousCrew => self.select_crew(-1, window, cx),
            Command::NextCrew => self.select_crew(1, window, cx),
            Command::PreviousCard => self.turn_card(-1, window, cx),
            Command::NextCard => self.turn_card(1, window, cx),
            Command::PutAside => self.put_aside(window, cx),
            Command::PutAllAside => self.put_all_aside(window, cx),
            Command::Maximize => {
                self.deck.toggle_maximized();
                cx.notify();
            }
            Command::Talk | Command::Abandon => unreachable!(),
            Command::Save => {
                if matches!(self.session.stage(), Stage::Viewer(_)) {
                    self.save_viewed(cx);
                }
            }
            Command::Open => window.dispatch_action(Box::new(Open), cx),
            Command::Dismiss => self.dismiss(window, cx),
            Command::ZoomIn | Command::ZoomOut | Command::ResetZoom => {
                if matches!(self.session.stage(), Stage::Viewer(_)) {
                    return;
                }
                let Scale::Percent(current) = self.scale;
                let size = match command {
                    Command::ZoomIn => current.saturating_add(10),
                    Command::ZoomOut => current.saturating_sub(10),
                    _ => 100,
                };
                let Scale::Percent(size) = Scale::clamped(size);
                self.run_setting(&Intent::Size(size), window, cx);
            }
        }
        cx.stop_propagation();
    }

    fn recall_message(&mut self, older: bool, window: &mut Window, cx: &mut Context<Self>) {
        orbist_trace::skip!("Browsing sent messages leaves the private draft unchanged");
        let position = self.recall.as_ref().map_or(0, |(index, _)| *index);
        let index = if older {
            position + 1
        } else if position > 0 {
            position - 1
        } else {
            return;
        };
        let text = if index == 0 {
            self.session.draft().to_owned()
        } else {
            let Some(turn) = self
                .workspace
                .first_mate(self.session.active())
                .and_then(|mate| {
                    mate.history
                        .iter()
                        .rev()
                        .filter(|turn| turn.speaker == crate::model::Speaker::Captain)
                        .nth(index - 1)
                })
            else {
                return;
            };
            turn.text.clone()
        };
        self.recall = (index > 0).then(|| (index, text.clone()));
        self.composer
            .update(cx, |input, cx| input.set_value(text, window, cx));
    }

    fn invite_intent(&self, stroke: &str) -> Option<Intent> {
        if self.pages.tab != SettingsTab::Devices || !stroke.starts_with("alt-") {
            return None;
        }
        let invite = self.workspace.sources().devices().invite?;
        match stroke {
            COPY_INVITE_KEY => invite.minutes_left.map(|_| Intent::CopyInvite(invite.link)),
            NEW_INVITE_KEY => Some(Intent::InvitePhone),
            REVOKE_INVITE_KEY => Some(Intent::RevokeInvites),
            _ => None,
        }
    }

    fn press_primary_key(&mut self, stroke: &str, window: &mut Window, cx: &mut Context<Self>) {
        orbist_trace::skip!("Dispatches primary card hotkey to act(), which traces the action");
        let pressed = self.active_card().and_then(|card| {
            card.actions.iter().position(|action| match action.hotkey {
                Hotkey::Primary(key) => primary_keystroke(key) == stroke,
                Hotkey::PrimaryEnter => primary_keystroke("enter") == stroke,
                Hotkey::None | Hotkey::Enter | Hotkey::Escape => false,
            })
        });
        if let Some(action) = pressed {
            self.act(action, window, cx);
        }
    }

    fn move_result(&mut self, delta: isize, cx: &mut Context<Self>) {
        let length = self.results(cx).len();
        self.selected_result = wrap(self.selected_result, delta, length);
        let mut row = 0;
        let mut remaining = self.selected_result;
        for group in self.groups(cx) {
            row += 1;
            if remaining < group.entries.len() {
                break;
            }
            remaining -= group.entries.len();
            row += group.entries.len();
        }
        self.results_scroll.scroll_to_item(row + remaining);
        cx.notify();
    }

    fn hide_hints(&mut self, cx: &mut Context<Self>) {
        orbist_trace::skip!("Transient shortcut badges never log keyboard input");
        self.hint_timer = None;
        if self.revealed.modified() {
            self.revealed = gpui::Modifiers::none();
            cx.notify();
        }
    }

    fn modifiers_changed(
        &mut self,
        event: &ModifiersChangedEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        orbist_trace::skip!("Unrelated modifier releases must preserve the focused input");
        self.hide_hints(cx);
        let held = event.modifiers;
        if held.modified() && !held.function {
            self.hint_timer = Some(cx.spawn(async move |shell, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(300))
                    .await;
                let _window_closed = shell.update(cx, |shell, cx| {
                    shell.revealed = held;
                    cx.notify();
                });
            }));
        }
        if !held.modified() && self.session.end_switch() {
            self.remember_view();
            self.sync_focus(window, cx);
        }
    }
}

fn diameter(size: PodSize) -> f32 {
    size.diameter()
}

fn wrap(index: usize, delta: isize, length: usize) -> usize {
    if length == 0 {
        return 0;
    }
    (index + delta.rem_euclid(length.cast_signed()).cast_unsigned()) % length
}

impl Shell {
    fn choose_login(
        &mut self,
        mode: &str,
        account: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pages.menu = None;
        orbist_trace::skip!("Account identity stays out of shell notification traces");
        match self.workspace.choose_login(self.session.active(), mode) {
            Ok(()) => {
                self.outcome(
                    tr!("First mate login changed. Existing tasks are kept.").to_owned(),
                    Severity::Success,
                    Topic::Account,
                    cx,
                );
                if let Some(account) = account {
                    self.workspace
                        .sources()
                        .change_account(account, AccountChange::FirstMate);
                }
            }
            Err(error) => self.outcome(error, Severity::Error, Topic::Settings, cx),
        }
        self.refresh(window, cx);
        cx.notify();
    }

    fn main_message(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.session.stage(), Stage::Browser) {
            orbist_trace::skip!("Private addresses must not enter notices or traces");
            if self.browser_page.is_some() {
                self.browser_field.focus_handle(cx).focus(window, cx);
                return;
            }
            let address = stages::BROWSER_ADDRESS;
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(address.to_owned()));
            self.outcome(
                tr!("Copied {command}", command = address),
                Severity::Success,
                Topic::Copy,
                cx,
            );
            return;
        }
        self.composer.focus_handle(cx).focus(window, cx);
    }

    pub(super) fn check_recovery_updates(&mut self, cx: &mut Context<Self>) {
        if self.recovery_ui.update_check == Some(RecoveryCheck::Checking) {
            return;
        }
        let prefs = self.updates.prefs.clone();
        self.recovery_ui.update_check = Some(RecoveryCheck::Checking);
        self.recovery_ui.status = Some(tr!("Checking for updates…").to_owned());
        orbist_trace::event!("desktop.recovery_check_updates");
        cx.notify();
        let task = cx.background_spawn(async move { crate::updates::check(&prefs) });
        cx.spawn(async move |shell, cx| {
            let result = task.await;
            let _updated = shell.update(cx, |shell, cx| {
                shell.recovery_ui.update_check = Some(RecoveryCheck::Finished);
                match result {
                    Ok(Some((crate::updates::Banner::Available(upgrade, _), _))) => {
                        let version = upgrade.version.trim_start_matches('v').to_owned();
                        shell.recovery_ui.status = Some(tr!(
                            "Update available: v{version}. Download and install it, then reopen Orbist.",
                            version = version
                        ));
                    }
                    Ok(_) => {
                        shell.recovery_ui.status =
                            Some(tr!("No newer Orbist version is available yet.").to_owned());
                    }
                    Err(_) => {
                        shell.recovery_ui.status = Some(
                            tr!("Could not check for updates. Open releases or check your connection.")
                                .to_owned(),
                        );
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn open_recovery_folder(&mut self, cx: &mut Context<Self>) {
        orbist_trace::event!("desktop.recovery_open_folder");
        if let Err(error) = self.workspace.open_recovery_folder() {
            self.recovery_ui.status = Some(tr!(
                "Could not open the data folder: {error}",
                error = error
            ));
        }
        cx.notify();
    }

    pub(super) fn export_recovery_readable(&mut self, cx: &mut Context<Self>) {
        orbist_trace::event!("desktop.recovery_export_clicked");
        match self.workspace.export_recovery_readable() {
            Ok((path, exported, skipped)) => {
                self.recovery_ui.status = Some(tr!(
                    "Saved readable records to {path} ({exported} saved, {skipped} skipped).",
                    path = path,
                    exported = exported,
                    skipped = skipped
                ));
            }
            Err(error) => {
                self.recovery_ui.status = Some(tr!(
                    "Could not export readable data: {error}",
                    error = error
                ));
            }
        }
        cx.notify();
    }

    pub(super) fn restore_recovery_backup(
        &mut self,
        selected: &crate::model::RecoveryBackup,
        cx: &mut Context<Self>,
    ) {
        orbist_trace::event!("desktop.recovery_restore_confirmed");
        match self.workspace.restore_recovery_backup(selected) {
            Ok(preserved) => {
                self.recovery_ui.chooser_open = false;
                self.recovery_ui.selected_backup = None;
                self.recovery_ui.status = Some(if preserved.is_empty() {
                    tr!("Restored backup. Retrying startup…").to_owned()
                } else {
                    tr!(
                        "Restored backup. Previous file kept at {path}. Retrying startup…",
                        path = preserved
                    )
                });
            }
            Err(error) => {
                self.recovery_ui.selected_backup = None;
                self.recovery_ui.status =
                    Some(tr!("Could not restore backup: {error}", error = error));
            }
        }
        cx.notify();
    }

    fn render_body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        orbist_trace::skip!("Selects the active top-level screen for rendering");
        if let Some(recovery) = self.workspace.store_recovery() {
            let key = format!("{:?}:{}", recovery.kind, recovery.preserved);
            if self.recovery_ui.focused_for.as_deref() != Some(key.as_str()) {
                self.recovery_ui.focused_for = Some(key);
                let handle = self.recovery_title_focus.clone();
                window.defer(cx, move |window, cx| {
                    handle.focus(window, cx);
                });
            }
            views::store_recovery(self, &recovery, cx)
        } else {
            self.recovery_ui.focused_for = None;
            if self.session.in_first_run() {
                first_run::view(self, cx)
            } else if self.session.overlay() == Some(&Overlay::Settings) {
                settings_page::view(self, window, cx)
            } else {
                chrome::main_view(self, window, cx)
            }
        }
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        orbist_trace::skip!(
            "Per-frame UI render; interactive actions record their own transitions"
        );
        if cx.reduce_motion() {
            self.changes.clear();
        }
        self.sync_notifications();
        let _hints = common::hint_scope(self.revealed);
        let body = self.render_body(window, cx);
        let overlay = match self.session.overlay() {
            Some(Overlay::Search) => Some(search_panel::view(self, cx)),
            Some(Overlay::Cards) if matches!(self.session.stage(), Stage::Viewer(_)) => None,
            Some(Overlay::Cards) => Some(cards::stack(self, window.viewport_size(), cx)),
            Some(Overlay::TaskDetail(key)) => Some(cards::detail(self, &key.clone(), cx)),
            Some(Overlay::Connect) => Some(first_run::connect_overlay(self, cx)),
            Some(Overlay::Settings) | None => None,
        };
        div()
            .key_context(ROOT)
            .track_focus(&self.root_focus)
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .bg(theme::void())
            .text_color(theme::text())
            .font_family(theme::sans())
            .on_action(cx.listener(|shell, _: &Open, window, cx| shell.open_focused(window, cx)))
            .on_action(cx.listener(|shell, _: &RetryService, _, cx| shell.retry_service(cx)))
            .on_action(cx.listener(|shell, _: &PreviousItem, window, cx| {
                shell.move_item(-1, window, cx);
            }))
            .on_action(cx.listener(|shell, _: &NextItem, window, cx| {
                shell.move_item(1, window, cx);
            }))
            .on_action(cx.listener(|shell, _: &ListView, window, cx| {
                shell.show_cards_as(CardView::List, window, cx);
            }))
            .on_action(cx.listener(|shell, _: &StackView, window, cx| {
                shell.show_cards_as(CardView::Stack, window, cx);
            }))
            .on_action(cx.listener(|shell, _: &ConversationView, window, cx| {
                shell.show_cards_as(CardView::Conversation, window, cx);
            }))
            .capture_key_down(cx.listener(Shell::toolbar_key))
            .on_key_down(cx.listener(Shell::key_down))
            .on_modifiers_changed(cx.listener(Shell::modifiers_changed))
            .child(body)
            .children(overlay)
            .children(match self.session.stage() {
                Stage::Viewer(index) => Some(stages::viewer(self, *index, cx)),
                _ => None,
            })
            .children(
                self.cleanup_dialog
                    .as_ref()
                    .map(|dialog| cards::cleanup_dialog(dialog, cx)),
            )
            .children(self.render_notifications(window, cx))
            .children(self.toolbar_popup(cx))
    }
}
