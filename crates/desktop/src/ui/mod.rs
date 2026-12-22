pub(crate) mod approval;
pub(crate) mod boards;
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
pub mod probe;
mod provider;
mod search_panel;
mod settings_figures;
mod settings_page;
mod stage;
mod stages;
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
    toolbar: top_bar::Toolbar,
    selected_result: usize,
    results_scroll: ScrollHandle,
    settings_scroll: ScrollHandle,
    card_guard: crate::card_guard::CardGuardState,
    press_state: CardPressState,
    rendered_once: std::cell::Cell<bool>,
    card_clock_start: std::time::Instant,
    card_clock_offset_ms: u64,
    card_focus: FocusHandle,
    approval_cmd_focus: FocusHandle,
    approval_cmd_scroll: ScrollHandle,
    approval_cmd_index: usize,
    approval_preview: Option<(crate::card_guard::CardFingerprint, usize, bool)>,
    expanded_replies: HashSet<String>,
    waiting_cards: std::collections::VecDeque<String>,
    waiting_announcement: Option<(u64, String)>,
    waiting_announcement_seq: u64,
    announced_waiting: HashSet<String>,
    deck: Deck,
    reply: Entity<InputState>,
    keymap: Keymap,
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
    appearance_undo: Option<(Intent, crate::sources::Appearance)>,
    pub(super) themes_dir_override: Option<std::path::PathBuf>,
    pub(super) themes_catalog: crate::themes::ThemeCatalog,
    pub(super) theme_notice: Option<String>,
    theme_builder: Option<boards::ThemeBuilder>,
    collision: Option<(Command, String, Option<Command>)>,
    scale: Scale,
    inbox: Inbox,
    notice: Option<String>,
    zoom: u16,
    missing: HashSet<String>,
    expanded_commands: HashSet<String>,
    left_canvas: HashSet<String>,
    changes: HashMap<String, Change>,
    revision: u32,
    resumed: bool,
    found: Vec<String>,
    _subscriptions: Vec<Subscription>,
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
        subscriptions.extend([
            cx.subscribe_in(&steering, window, Self::steer_event),
            Self::watch_shortcuts(window, cx),
            cx.observe_window_appearance(window, Shell::apply_theme),
            cx.observe_window_activation(window, Shell::on_window_activation),
            cx.subscribe_in(&reply, window, Self::reply_event),
            cx.subscribe_in(&composer, window, Self::composer_event),
            cx.subscribe_in(&query, window, Self::query_event),
        ]);
        let themes_dir_override = workspace.sources().themes_dir();
        let initial_themes_dir = themes_dir_override
            .clone()
            .unwrap_or_else(crate::themes::themes_dir);
        let themes_catalog = crate::themes::load_dir(&initial_themes_dir);
        let (session, resumed) = restored(workspace.as_ref(), &composer, window, cx);
        let mut shell = Self {
            talk: voice::Talk::default(),
            dictation: dictation::Dictation::new(window, cx),
            updates: updates::Updates::default(),
            views: Views::default(),
            keymap: workspace.keymap(),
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
            toolbar: top_bar::Toolbar::new(cx),
            selected_result: 0,
            results_scroll: ScrollHandle::new(),
            settings_scroll: ScrollHandle::new(),
            card_guard: crate::card_guard::CardGuardState::default(),
            press_state: CardPressState::default(),
            rendered_once: std::cell::Cell::new(false),
            card_clock_start: std::time::Instant::now(),
            card_clock_offset_ms: 0,
            card_focus: cx.focus_handle(),
            approval_cmd_focus: cx.focus_handle(),
            approval_cmd_scroll: ScrollHandle::new(),
            approval_cmd_index: 0,
            approval_preview: None,
            expanded_replies: HashSet::new(),
            waiting_cards: std::collections::VecDeque::new(),
            waiting_announcement: None,
            waiting_announcement_seq: 0,
            announced_waiting: HashSet::new(),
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
            appearance_undo: None,
            themes_dir_override,
            themes_catalog,
            theme_notice: None,
            theme_builder: None,
            collision: None,
            scale: Scale::Percent(100),
            inbox: Inbox::default(),
            notice: None,
            zoom: 100,
            missing: HashSet::new(),
            expanded_commands: HashSet::new(),
            left_canvas: HashSet::new(),
            changes: HashMap::new(),
            revision: 0,
            resumed,
            found: Vec::new(),
            _subscriptions: subscriptions,
        };
        shell.apply_appearance(window, cx);
        shell.start_theme_watcher(cx);
        shell
    }

    fn watch_shortcuts(window: &Window, cx: &mut Context<Self>) -> Subscription {
        orbist_trace::skip!("Only dispatch shortcuts belonging to this window");
        let id = window.window_handle();
        let shortcut = cx.listener(Self::shortcut);
        cx.intercept_keystrokes(move |event, window, cx| {
            if window.window_handle() == id {
                shortcut(event, window, cx);
            }
        })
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
                self.run_card_reply(window, cx);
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
            Scale::clamped(self.sources().appearance().scale),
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

    #[must_use]
    pub fn card_open_source(&self) -> crate::card_guard::OpenSource {
        orbist_trace::skip!("Reads how the active card overlay was opened from CardGuardState");
        self.card_guard.open_source()
    }

    #[must_use]
    pub fn card_is_focused(&self, window: &Window) -> bool {
        orbist_trace::skip!("Reads whether the card container itself holds focus");
        self.card_focus.is_focused(window)
    }

    #[must_use]
    pub fn waiting_announcement(&self) -> Option<&str> {
        orbist_trace::skip!("Reads the current polite screen-reader announcement");
        self.waiting_announcement
            .as_ref()
            .map(|(_, text)| text.as_str())
    }

    #[must_use]
    pub fn waiting_announcement_seq(&self) -> u64 {
        orbist_trace::skip!("Reads the sequence number of the latest waiting announcement");
        self.waiting_announcement_seq
    }

    #[must_use]
    pub fn approval_command_index(&self) -> usize {
        orbist_trace::skip!("Reads the current keyboard scroll line in an approval command");
        self.approval_cmd_index
    }

    #[must_use]
    pub fn card_now_ms(&self) -> u64 {
        orbist_trace::skip!("Reads monotonic card-settle clock plus additive test offset");
        u64::try_from(self.card_clock_start.elapsed().as_millis())
            .unwrap_or(u64::MAX)
            .saturating_add(self.card_clock_offset_ms)
    }

    #[cfg(any(test, debug_assertions, feature = "snapshot"))]
    pub fn advance_card_clock_for_test(&mut self, delta_ms: u64) {
        orbist_trace::skip!("Advances monotonic card-settle clock without freezing it");
        self.card_clock_offset_ms = self.card_clock_offset_ms.saturating_add(delta_ms);
    }

    #[cfg(any(test, debug_assertions, feature = "snapshot"))]
    pub fn focus_root_for_test(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        orbist_trace::skip!("Moves focus to the window root for card auto-open tests");
        self.root_focus.focus(window, cx);
        cx.notify();
    }

    #[cfg(any(test, debug_assertions, feature = "snapshot"))]
    pub fn set_composer_composing_for_test(
        &mut self,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        orbist_trace::skip!("Sets an active IME composition on the composer for safety testing");
        self.composer.update(cx, |input, cx| {
            gpui::EntityInputHandler::replace_and_mark_text_in_range(
                input, None, text, None, window, cx,
            );
        });
    }

    pub(crate) fn expand_approval_command(
        &mut self,
        fp: &crate::card_guard::CardFingerprint,
        cx: &mut Context<Self>,
    ) {
        orbist_trace::event!("desktop.approval_command_expanded", "card": &fp.id);
        if let Some((shown, _, expanded)) = &mut self.approval_preview
            && shown == fp
        {
            *expanded = true;
            self.approval_cmd_scroll.scroll_to_bottom();
            cx.notify();
        }
    }

    #[must_use]
    pub fn is_card_armed(&self, card: &Card) -> bool {
        orbist_trace::skip!("Checks whether an exact card id and revision is currently armed");
        let fp = crate::card_guard::card_fingerprint(card);
        self.card_guard.arm_state(&fp) == crate::card_guard::ArmState::Armed
    }

    pub(crate) fn arm_active_card(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        orbist_trace::skip!("Arms the currently shown card and starts grace from arming");
        let now = self.card_now_ms();
        if let Some(card) = self.active_card() {
            let fp = crate::card_guard::card_fingerprint(&card);
            self.card_guard.observe_shown(Some(fp.clone()), now);
            self.card_guard.arm_current(&fp, now);
            self.card_focus.focus(window, cx);
        }
        cx.notify();
    }

    fn on_window_activation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        orbist_trace::skip!("Disarms armed cards and restarts settle window on focus regain");
        if window.is_window_active() {
            let now = self.card_now_ms();
            self.card_guard.reset_for_reactivation(now);
            cx.notify();
        }
    }

    fn any_field_focused(window: &Window) -> bool {
        orbist_trace::skip!("Asks GPUI whether any text input holds focus via key context");
        window
            .context_stack()
            .iter()
            .any(|context| crate::card_guard::is_text_input_context(&format!("{context:?}")))
    }

    fn is_ime_composing(&self, cx: &App) -> bool {
        orbist_trace::skip!("Checks whether any active text input has an IME composition");
        self.composer.read(cx).is_composing()
            || self.reply.read(cx).is_composing()
            || self.query.read(cx).is_composing()
            || self.steering.read(cx).is_composing()
            || self.browser_field.read(cx).is_composing()
            || self.browser_password.read(cx).is_composing()
            || self.joining.link.read(cx).is_composing()
            || self.new_folder.read(cx).is_composing()
            || self.new_goal.read(cx).is_composing()
            || self.wording.read(cx).is_composing()
            || self.forms.is_composing(cx)
            || self.dictation.is_composing(cx)
    }

    fn field_state(&self, window: &Window, cx: &App) -> crate::card_guard::FieldState {
        orbist_trace::skip!("Classifies current keyboard field and IME composition state");
        if self.is_ime_composing(cx) {
            crate::card_guard::FieldState::Composing
        } else if self.any_field_focused_safe(window, cx) {
            crate::card_guard::FieldState::Focused
        } else {
            crate::card_guard::FieldState::Clear
        }
    }

    fn any_field_focused_safe(&self, window: &Window, cx: &App) -> bool {
        orbist_trace::skip!("Avoids GPUI context_stack panic before the first rendered frame");
        if self.rendered_once.get() {
            return Self::any_field_focused(window);
        }
        [
            &self.composer,
            &self.reply,
            &self.query,
            &self.steering,
            &self.browser_field,
            &self.browser_password,
            &self.joining.link,
            &self.new_folder,
            &self.new_goal,
            &self.wording,
        ]
        .into_iter()
        .any(|field| field.focus_handle(cx).is_focused(window))
            || self.forms.any_focused(window, cx)
    }

    fn draft_state(&self, cx: &App) -> crate::card_guard::DraftState {
        orbist_trace::skip!("Checks whether the active composer holds an unsent draft");
        if !self.composer.read(cx).value().is_empty() || !self.session.draft().is_empty() {
            crate::card_guard::DraftState::Present
        } else {
            crate::card_guard::DraftState::Empty
        }
    }

    fn open_decision(
        &self,
        open_source: crate::card_guard::OpenSource,
        card: Option<&Card>,
        window: &Window,
        cx: &App,
    ) -> crate::card_guard::CardOpenDecision {
        orbist_trace::skip!("Evaluates the pure card opening safety guard");
        let card_kind = card.map_or(
            crate::card_guard::GuardCardKind::Other,
            crate::card_guard::card_kind_of,
        );
        crate::card_guard::decide_card_open(crate::card_guard::CardOpenInput {
            open_source,
            field_state: self.field_state(window, cx),
            draft_state: self.draft_state(cx),
            card_kind,
        })
    }

    pub fn open_overlay(&mut self, overlay: Overlay, window: &mut Window, cx: &mut Context<Self>) {
        orbist_trace::skip!("Delegates to open_overlay_from, which traces overlay opening");
        self.open_overlay_from(
            overlay,
            crate::card_guard::OpenSource::UserOpened,
            window,
            cx,
        );
    }

    pub fn open_overlay_from(
        &mut self,
        overlay: Overlay,
        open_source: crate::card_guard::OpenSource,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.session.in_first_run() {
            return;
        }
        let now = self.card_now_ms();
        match &overlay {
            Overlay::Search => {
                self.selected_result = 0;
                self.query
                    .update(cx, |query, cx| query.set_value("", window, cx));
            }
            Overlay::Cards => {
                self.approval_cmd_index = 0;
                self.waiting_announcement = None;
                let cards = self.cards();
                let visible = self.deck.visible(&cards);
                let mut position = None;
                while let Some(wanted) = self.waiting_cards.pop_front() {
                    if let Some(found) =
                        visible
                            .iter()
                            .position(|card| card.id == wanted)
                            .or_else(|| {
                                visible
                                    .iter()
                                    .position(|card| card.task.as_deref() == Some(wanted.as_str()))
                            })
                    {
                        position = Some(found);
                        break;
                    }
                }
                let position = position.unwrap_or_else(|| self.deck.position(&cards));
                self.deck.select(&cards, position);
                self.load_reply(window, cx);
                let current = self.deck.current(&cards);
                if let Some(card) = current {
                    self.announced_waiting.insert(card.id.clone());
                }
                let fp = current.map(crate::card_guard::card_fingerprint);
                if open_source == crate::card_guard::OpenSource::Automatic {
                    self.card_guard.open_automatic(fp, now);
                } else {
                    self.card_guard.open_by_user(fp, now);
                }
            }
            Overlay::Settings => {
                self.fill_dictation(window, cx);
                self.pages.tab = SettingsTab::General;
            }
            Overlay::TaskDetail(key) => {
                self.approval_cmd_index = 0;
                let fp = self
                    .detail_card(key)
                    .as_ref()
                    .map(crate::card_guard::card_fingerprint);
                if open_source == crate::card_guard::OpenSource::Automatic {
                    self.card_guard.open_automatic(fp, now);
                } else {
                    self.card_guard.open_by_user(fp, now);
                }
            }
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

    pub fn dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
        self.pages.cloud.exported_kit = None;
        self.forms
            .recovery_kit
            .update(cx, |input, cx| input.set_value("", window, cx));
        if self.pages.menu.take().is_some() {
            cx.notify();
            return;
        }
        if let Some(overlay) = self.session.overlay() {
            orbist_trace::event!(
                "desktop.overlay_dismissed",
                "overlay": overlay.as_ref()
            );
        }
        self.card_guard.disarm();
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

    pub fn sync_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        orbist_trace::skip!(
            "Restores keyboard focus after navigation without changing the session"
        );
        if self.session.in_first_run() {
            if !self.joining.link.focus_handle(cx).is_focused(window) {
                self.root_focus.focus(window, cx);
            }
        } else {
            match (self.session.focus(), self.session.overlay()) {
                (_, Some(Overlay::Search)) => self.query.focus_handle(cx).focus(window, cx),
                (_, Some(Overlay::Connect)) => self.joining.link.focus_handle(cx).focus(window, cx),
                (_, Some(Overlay::Cards)) if matches!(self.session.stage(), Stage::Viewer(_)) => {
                    self.root_focus.focus(window, cx);
                }
                (_, Some(Overlay::Cards)) => self.card_focus.focus(window, cx),
                (Focus::Composer, _) => self.composer.focus_handle(cx).focus(window, cx),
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

    pub fn tray(&mut self, action: TrayAction, window: &mut Window, cx: &mut Context<Self>) {
        orbist_trace::event!("desktop.tray_action", "action": action.id());
        match action {
            TrayAction::Open => {
                window.activate_window();
                cx.activate(true);
            }
            TrayAction::PauseAll => self.run_setting(&Intent::PauseAll, window, cx),
            TrayAction::ResumeAll => self.run_setting(&Intent::ResumeAll, window, cx),
            TrayAction::Quit => cx.quit(),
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
        self.set_notice(Some(failure.text), cx);
    }

    pub fn retry_service(&mut self, cx: &mut Context<Self>) {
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
        if let Some(unsent) = self.workspace.unsent() {
            self.workspace.discard(&unsent.key);
            cx.notify();
        }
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

    fn click_age(&self, now: u64) -> u64 {
        orbist_trace::skip!("Require both the card and its action positions to have settled");
        self.card_guard
            .visible_ms(now)
            .min(now.saturating_sub(self.press_state.moved_at))
    }

    pub(crate) fn record_card_press(
        &mut self,
        key: String,
        card: crate::card_guard::CardFingerprint,
        position: gpui::Point<gpui::Pixels>,
    ) {
        orbist_trace::skip!("Record which settled card revision a pointer press started on");
        let now = self.card_now_ms();
        let age = self.click_age(now);
        let bounds = self.press_state.button_bounds.get(&key).copied();
        self.press_state.pending_press = Some(CardPress {
            key,
            card,
            position,
            bounds,
            at_ms: now,
            age_at_down_ms: age,
            settled_at_down: age >= crate::card_guard::CARD_SETTLE_MS,
        });
    }

    pub(crate) fn click_route_for(
        &mut self,
        event: &gpui::ClickEvent,
        pointer: crate::card_guard::ActionRoute,
        key: &str,
        card: &crate::card_guard::CardFingerprint,
    ) -> Option<crate::card_guard::ActionRoute> {
        orbist_trace::skip!("Accept pointer clicks only if the press started on this settled card");
        let press = self.press_state.pending_press.take();
        let route = crate::card_guard::click_route(event, pointer);
        if !route.is_click() {
            return Some(route);
        }
        let current_bounds = self.press_state.button_bounds.get(key).copied();
        let moved = press.as_ref().is_some_and(|p| {
            self.press_state.moved_at > p.at_ms
                || current_bounds != p.bounds
                || p.bounds.is_some_and(|b| !b.contains(&p.position))
        });
        let record = press.as_ref().map(|p| crate::card_guard::CardPressRecord {
            button_key: p.key.clone(),
            card: p.card.clone(),
            age_at_down_ms: p.age_at_down_ms,
            settled_at_down: p.settled_at_down,
        });
        if crate::card_guard::press_permits_click(record.as_ref(), key, card, moved) {
            Some(route)
        } else {
            orbist_trace::event!(
                "desktop.card_action_blocked",
                "card": &card.id,
                "route": format!("{pointer:?}"),
                "reason": "press_mismatch_or_settling"
            );
            None
        }
    }

    fn decision_button(
        &self,
        spec: DecisionButton,
        button: gpui::Stateful<gpui::Div>,
        on_click: impl Fn(&mut Self, crate::card_guard::ActionRoute, &mut Window, &mut Context<Self>)
        + 'static,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        orbist_trace::skip!(
            "Dim settling buttons, bind pointer-down, and mark disabled to assistive tools"
        );
        let DecisionButton {
            key,
            card,
            route: pointer_route,
            disabled: caller_disabled,
        } = spec;
        let entity = cx.weak_entity();
        let now = self.card_now_ms();
        let age = self.click_age(now);
        let settling = age < crate::card_guard::CARD_SETTLE_MS;
        if settling {
            let origin = now.saturating_sub(age);
            if self.press_state.settle_timer_origin.get() != Some(origin) {
                self.press_state.settle_timer_origin.set(Some(origin));
                let delay =
                    std::time::Duration::from_millis(crate::card_guard::CARD_SETTLE_MS - age);
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(delay).await;
                    let _updated = this.update(cx, |shell, cx| {
                        if shell.press_state.settle_timer_origin.get() == Some(origin) {
                            shell.press_state.settle_timer_origin.set(None);
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
        }
        let opacity = if settling { SETTLING_OPACITY } else { 1.0 };
        let down_key = key.clone();
        let down_card = card.clone();
        let bounds_key = key.clone();
        let mut inner = button
            .when(settling, |b| b.opacity(opacity).cursor_not_allowed())
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(move |shell, event: &gpui::MouseDownEvent, _, _| {
                    shell.record_card_press(down_key.clone(), down_card.clone(), event.position);
                }),
            )
            .child(
                gpui::canvas(
                    move |bounds, _, cx| {
                        let _updated = entity.update(cx, |shell, cx| {
                            if shell
                                .press_state
                                .button_bounds
                                .insert(bounds_key.clone(), bounds)
                                .is_some_and(|old| old != bounds)
                            {
                                shell.press_state.moved_at = shell.card_now_ms();
                                cx.notify();
                            }
                        });
                    },
                    |_, (), _, _| {},
                )
                .absolute()
                .inset_0(),
            );
        if !settling {
            let click_key = key.clone();
            let click_card = card;
            inner = gpui::StatefulInteractiveElement::on_click(
                inner,
                cx.listener(move |shell, event, window, cx| {
                    cx.stop_propagation();
                    if let Some(route) =
                        shell.click_route_for(event, pointer_route, &click_key, &click_card)
                    {
                        on_click(shell, route, window, cx);
                    }
                }),
            );
        }
        GuardedButton {
            inner,
            key,
            opacity,
            disabled: settling || caller_disabled,
            a11y_disabled: std::cell::Cell::new(false),
        }
        .into_any_element()
    }

    fn observe_active_card(&mut self) {
        orbist_trace::skip!(
            "Reconcile the current card revision and reset stale command measurements"
        );
        let active_fp = self
            .active_card()
            .as_ref()
            .map(crate::card_guard::card_fingerprint);
        let active_fp = if self.session.overlay() == Some(&Overlay::Settings)
            && self.pages.tab == SettingsTab::Devices
        {
            let requests = self.sources().devices().requests;
            let selected = requests
                .iter()
                .map(crate::card_guard::desktop_consent_fingerprint)
                .find(|fp| self.card_guard.shown() == Some(fp));
            selected.or_else(|| {
                requests
                    .first()
                    .map(crate::card_guard::desktop_consent_fingerprint)
            })
        } else {
            active_fp
        };
        if self
            .approval_preview
            .as_ref()
            .is_some_and(|(fp, _, _)| Some(fp) != active_fp.as_ref())
        {
            self.approval_preview = None;
            self.approval_cmd_scroll = ScrollHandle::new();
            self.approval_cmd_index = 0;
        }
        if self.card_guard.shown() != active_fp.as_ref() {
            self.press_state.pending_press = None;
            self.press_state.button_bounds.clear();
            self.press_state.settle_timer_origin.set(None);
        }
        self.card_guard.observe_shown(active_fp, self.card_now_ms());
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
                crate::card::Chip::RequiredAction
                    | crate::card::Chip::Decision
                    | crate::card::Chip::Merge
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

    fn handle_fresh_notice(
        &mut self,
        notice: &Notice,
        active_mate: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        orbist_trace::skip!("Routes a newly arrived notice through the single open policy");
        if let Some(task) = notice.id.strip_prefix("done/") {
            self.left_canvas.insert(task.to_owned());
        }
        if self.workspace.notice_mate(&notice.id).as_deref() != Some(active_mate) {
            return;
        }
        let cards = self.cards();
        let wanted = notice.id.strip_prefix("done/").unwrap_or(&notice.id);
        let index = cards
            .iter()
            .position(|known| known.id == wanted)
            .or_else(|| {
                cards
                    .iter()
                    .position(|known| known.task.as_deref() == Some(wanted))
            });
        let target_card = index.and_then(|i| cards.get(i));
        let decision = self.open_decision(
            crate::card_guard::OpenSource::Automatic,
            target_card,
            window,
            cx,
        );
        match decision.open {
            crate::card_guard::OpenPolicy::DeferWithCount => {
                if self.announced_waiting.insert(notice.id.clone()) {
                    let wanted = notice.id.strip_prefix("done/").unwrap_or(&notice.id);
                    if !self.waiting_cards.iter().any(|id| id == wanted) {
                        self.waiting_cards.push_back(wanted.to_owned());
                    }
                    let count = self.waiting_count().max(1);
                    let text = if count == 1 {
                        tr!("1 decision waiting").to_owned()
                    } else {
                        tr!("{a0} decisions waiting", a0 = count).to_owned()
                    };
                    self.waiting_announcement_seq = self.waiting_announcement_seq.wrapping_add(1);
                    self.waiting_announcement = Some((self.waiting_announcement_seq, text));
                }
                cx.notify();
            }
            crate::card_guard::OpenPolicy::OpenCardFocused => {
                self.open_overlay_from(
                    Overlay::Cards,
                    crate::card_guard::OpenSource::Automatic,
                    window,
                    cx,
                );
                if let Some(index) = index {
                    self.select_card(index, window, cx);
                    let selected_fp = self
                        .current_card()
                        .as_ref()
                        .map(crate::card_guard::card_fingerprint);
                    self.card_guard
                        .open_automatic(selected_fp, self.card_now_ms());
                }
                self.card_focus.focus(window, cx);
            }
            crate::card_guard::OpenPolicy::OpenInteractive => {}
        }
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
                    let active_ids: HashSet<String> =
                        latest.iter().map(|notice| notice.id.clone()).collect();
                    shell.announced_waiting.retain(|id| active_ids.contains(id));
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
                            shell.handle_fresh_notice(notice, &active_mate, window, cx);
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
            let selected_fp = self
                .current_card()
                .as_ref()
                .map(crate::card_guard::card_fingerprint);
            self.card_guard
                .open_by_user(selected_fp, self.card_now_ms());
        }
        self.refresh(window, cx);
    }

    fn record(&mut self, card: &Card, proof: &crate::card_guard::AuthorizedCardAction<Answer>) {
        orbist_trace::skip!("workspace.decide traces the submitted decision outcome");
        let Some(answer) = self.deck.answer(&card.id) else {
            return;
        };
        if !proof.permits(&crate::card_guard::card_fingerprint(card), &answer) {
            orbist_trace::event!("desktop.card_action_blocked","reason":"authorization_mismatch");
            return;
        }
        let decision = match answer {
            Answer::Choice(choice) => crate::card::DecisionAnswer::Choice(
                card.choices.get(choice).cloned().unwrap_or_default(),
            ),
            Answer::Action(action) => match card.actions.get(action) {
                Some(chosen) => match chosen.kind {
                    crate::card_guard::CardActionKind::AllowOnce => {
                        crate::card::DecisionAnswer::ApproveOnce
                    }
                    crate::card_guard::CardActionKind::AlwaysForProject => {
                        crate::card::DecisionAnswer::ApproveAlways
                    }
                    crate::card_guard::CardActionKind::Deny => {
                        crate::card::DecisionAnswer::Deny { message: None }
                    }
                    crate::card_guard::CardActionKind::FreeReply => {
                        crate::card::DecisionAnswer::FreeReply(self.deck.draft(&card.id).to_owned())
                    }
                    crate::card_guard::CardActionKind::Other => {
                        crate::card::DecisionAnswer::Action(chosen.label.clone())
                    }
                },
                None => return,
            },
            Answer::Free => {
                let text = self.deck.draft(&card.id).to_owned();
                if approval::is_approval(card) {
                    crate::card::DecisionAnswer::Deny {
                        message: Some(text),
                    }
                } else {
                    crate::card::DecisionAnswer::FreeReply(text)
                }
            }
        };
        if let Err(error) = self.workspace.decide(card, &decision) {
            self.notice = Some(tr!("That card has changed: {error}", error = error));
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
            self.press_card_hotkey(
                crate::card_guard::ActionRoute::Enter,
                Hotkey::Enter,
                false,
                window,
                cx,
            );
            return;
        } else if self.session.overlay().is_none()
            && let Focus::Crew(key) = self.session.focus().clone()
        {
            self.open_overlay_from(
                Overlay::TaskDetail(key),
                crate::card_guard::OpenSource::UserOpened,
                window,
                cx,
            );
            return;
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
        self.notice = Some(
            match self.workspace.save_artifact(self.session.active(), &name) {
                Ok(path) => tr!("Saved to {path}", path = path.display()),
                Err(error) => error,
            },
        );
        cx.notify();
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
        orbist_trace::skip!("Cycles cards within the open overlay without deciding them");
        if self.session.overlay() != Some(&Overlay::Cards) {
            return;
        }
        let cards = self.cards();
        let typing = self.reply.focus_handle(cx).is_focused(window);
        self.deck.turn(&cards, delta);
        let fp = self
            .deck
            .current(&cards)
            .map(crate::card_guard::card_fingerprint);
        self.card_guard.open_automatic(fp, self.card_now_ms());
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
        let next_fp = self
            .deck
            .current(&cards)
            .map(crate::card_guard::card_fingerprint);
        self.card_guard.observe_shown(next_fp, self.card_now_ms());
        self.load_reply(window, cx);
        self.root_focus.focus(window, cx);
        cx.notify();
    }

    fn card_gate_inputs(
        &self,
        card: &Card,
    ) -> (
        crate::card_guard::CommandState,
        crate::card_guard::LocationState,
        crate::card_guard::CommandVisibility,
        crate::card_guard::Rememberable,
    ) {
        orbist_trace::skip!("Computes real card safety inputs for every route through the gate");
        (
            approval::command_state(card),
            approval::location_state(card),
            approval::command_visibility(self, card),
            if card.rememberable {
                crate::card_guard::Rememberable::Yes
            } else {
                crate::card_guard::Rememberable::No
            },
        )
    }

    fn evaluate_card_gate(
        &mut self,
        card: &Card,
        route: crate::card_guard::ActionRoute,
        answer: Answer,
        action_kind: crate::card_guard::CardActionKind,
        is_held: bool,
        field_state: crate::card_guard::FieldState,
    ) -> Result<crate::card_guard::AuthorizedCardAction<Answer>, crate::card_guard::CardActionBlock>
    {
        orbist_trace::skip!("Single runtime entry point calling policy authorize_card_action");
        let now = self.card_now_ms();
        let fp = crate::card_guard::card_fingerprint(card);
        self.card_guard.observe_shown(Some(fp.clone()), now);
        let (command_state, location_state, command_visibility, rememberable) =
            self.card_gate_inputs(card);
        let decision = crate::card_guard::authorize_card_action(
            &fp,
            answer,
            crate::card_guard::CardActionInput {
                route,
                card_kind: crate::card_guard::card_kind_of(card),
                action_kind,
                armed: self.card_guard.arm_state(&fp),
                age_ms: if route.is_click() {
                    self.click_age(now)
                } else {
                    self.card_guard.age_ms(now)
                },
                repeat: if is_held {
                    crate::card_guard::RepeatState::Held
                } else {
                    crate::card_guard::RepeatState::Fresh
                },
                field_state,
                command_state,
                location_state,
                command_visibility,
                rememberable,
            },
        );
        if let Err(reason) = decision {
            orbist_trace::event!(
                "desktop.card_action_blocked",
                "card": &fp.id,
                "route": format!("{route:?}"),
                "reason": format!("{reason:?}")
            );
        }
        decision
    }

    pub(crate) fn decide_desktop_guarded(
        &mut self,
        route: crate::card_guard::ActionRoute,
        request: orbist_protocol::DesktopRequest,
        allow: bool,
        is_held: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        orbist_trace::skip!("Routes desktop-control consent through the same single armed gate");
        let now = self.card_now_ms();
        if !self.sources().devices().requests.contains(&request) {
            orbist_trace::event!("desktop.card_action_blocked", "reason": "request_changed");
            return;
        }
        let fp = crate::card_guard::desktop_consent_fingerprint(&request);
        self.card_guard.observe_shown(Some(fp.clone()), now);
        let field_state = self.field_state(window, cx);
        let action_kind = if allow {
            crate::card_guard::CardActionKind::AllowOnce
        } else {
            crate::card_guard::CardActionKind::Deny
        };
        let decision = crate::card_guard::authorize_card_action(
            &fp,
            allow,
            crate::card_guard::CardActionInput {
                route,
                card_kind: crate::card_guard::GuardCardKind::DesktopConsent,
                action_kind,
                armed: self.card_guard.arm_state(&fp),
                age_ms: if route.is_click() {
                    self.click_age(now)
                } else {
                    self.card_guard.age_ms(now)
                },
                repeat: if is_held {
                    crate::card_guard::RepeatState::Held
                } else {
                    crate::card_guard::RepeatState::Fresh
                },
                field_state,
                command_state: crate::card_guard::CommandState::Present,
                location_state: crate::card_guard::LocationState::Complete,
                command_visibility: crate::card_guard::CommandVisibility::AllVisible,
                rememberable: crate::card_guard::Rememberable::No,
            },
        );
        match decision {
            Ok(_proof) => {
                self.card_guard.disarm();
                self.desktop_request.set(None);
                self.run_setting(&Intent::DecideDesktop(request, allow), window, cx);
            }
            Err(err @ crate::card_guard::CardActionBlock::Unarmed)
                if self.card_guard.age_ms(now) >= crate::card_guard::CARD_SETTLE_MS =>
            {
                orbist_trace::event!(
                    "desktop.card_action_blocked",
                    "card": &fp.id,
                    "route": format!("{route:?}"),
                    "reason": format!("{err:?}")
                );
                self.card_guard.arm_current(&fp, now);
                cx.notify();
            }
            Err(reason) => {
                orbist_trace::event!(
                    "desktop.card_action_blocked",
                    "card": &fp.id,
                    "route": format!("{route:?}"),
                    "reason": format!("{reason:?}")
                );
            }
        }
    }

    fn run_card_reply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        orbist_trace::skip!("Single guarded gate for free-text card reply submission");
        let Some(card) = self.current_card() else {
            return;
        };
        let field_state = if self.is_ime_composing(cx) {
            crate::card_guard::FieldState::Composing
        } else {
            crate::card_guard::FieldState::Clear
        };
        let action_kind = if approval::is_approval(&card) {
            crate::card_guard::CardActionKind::Deny
        } else {
            crate::card_guard::CardActionKind::FreeReply
        };
        let decision = self.evaluate_card_gate(
            &card,
            crate::card_guard::ActionRoute::Enter,
            Answer::Free,
            action_kind,
            false,
            field_state,
        );
        if let Ok(proof) = decision
            && self.deck.reply(&card)
        {
            self.card_guard.disarm();
            self.record(&card, &proof);
            let next_fp = self
                .active_card()
                .as_ref()
                .map(crate::card_guard::card_fingerprint);
            self.card_guard.observe_shown(next_fp, self.card_now_ms());
            self.root_focus.focus(window, cx);
        }
        cx.notify();
    }

    pub(crate) fn run_card_choice(
        &mut self,
        route: crate::card_guard::ActionRoute,
        choice: usize,
        is_held: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        orbist_trace::skip!("Single guarded gate for card choice selection");
        let Some(card) = self.current_card() else {
            return;
        };
        let field_state = self.field_state(window, cx);
        let decision = self.evaluate_card_gate(
            &card,
            route,
            Answer::Choice(choice),
            crate::card_guard::CardActionKind::Other,
            is_held,
            field_state,
        );
        if let Ok(proof) = decision {
            self.card_guard.disarm();
            if self.deck.choose(&card, choice) {
                self.record(&card, &proof);
            }
            let next_fp = self
                .active_card()
                .as_ref()
                .map(crate::card_guard::card_fingerprint);
            self.card_guard.observe_shown(next_fp, self.card_now_ms());
        }
        cx.notify();
    }

    pub(crate) fn run_card_action(
        &mut self,
        route: crate::card_guard::ActionRoute,
        action: usize,
        is_held: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        orbist_trace::skip!("Single guarded gate for every card action route");
        let Some(card) = self.active_card() else {
            return;
        };
        let Some(chosen) = card.actions.get(action) else {
            return;
        };
        let field_state = self.field_state(window, cx);
        let decision = self.evaluate_card_gate(
            &card,
            route,
            if chosen.primary && matches!(chosen.label.as_str(), "Answer" | "Choose") {
                Answer::Free
            } else {
                Answer::Action(action)
            },
            chosen.kind,
            is_held,
            field_state,
        );
        if let Ok(proof) = decision {
            self.apply_card_action(&card, action, &proof, window, cx);
        }
    }

    fn apply_card_action(
        &mut self,
        card: &Card,
        action: usize,
        proof: &crate::card_guard::AuthorizedCardAction<Answer>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(chosen) = card.actions.get(action) else {
            return;
        };
        orbist_trace::event!(
            "desktop.card_action",
            "card": &card.id,
            "action": chosen.label,
            "primary": chosen.primary
        );
        self.card_guard.disarm();
        if chosen.hotkey == Hotkey::Escape {
            self.dismiss(window, cx);
        } else if chosen.primary && !card.evidence.is_empty() {
            self.show_stage(Stage::Viewer(0), window, cx);
        } else if chosen.primary && matches!(chosen.label.as_ref(), "Answer" | "Choose") {
            if self.deck.reply(card) {
                self.record(card, proof);
            } else {
                self.focus_reply(window, cx);
            }
        } else if self.deck.act(card, action) {
            if matches!(chosen.label.as_str(), "Pin to canvas" | "Dismiss")
                && let Some(task) = &card.task
            {
                self.left_canvas.insert(task.clone());
            }
            self.record(card, proof);
            self.refresh(window, cx);
        }
        let next_fp = self
            .active_card()
            .as_ref()
            .map(crate::card_guard::card_fingerprint);
        self.card_guard.observe_shown(next_fp, self.card_now_ms());
        cx.notify();
    }

    fn press_card_hotkey(
        &mut self,
        route: crate::card_guard::ActionRoute,
        hotkey: Hotkey,
        is_held: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        orbist_trace::skip!("Dispatches card hotkey through run_card_action");
        let action = self.active_card().and_then(|card| {
            card.actions
                .iter()
                .position(|action| action.hotkey == hotkey)
        });
        if let Some(action) = action {
            self.run_card_action(route, action, is_held, window, cx);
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
        let next_fp = self
            .active_card()
            .as_ref()
            .map(crate::card_guard::card_fingerprint);
        self.card_guard.observe_shown(next_fp, self.card_now_ms());
        self.load_reply(window, cx);
        cx.notify();
    }

    pub fn restore_card(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        orbist_trace::event!("desktop.card_restored", "card": id);
        self.deck.restore(id);
        let next_fp = self
            .active_card()
            .as_ref()
            .map(crate::card_guard::card_fingerprint);
        self.card_guard.observe_shown(next_fp, self.card_now_ms());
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
            Err(reason) => self.set_notice(Some(reason), cx),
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

    pub fn set_notice(&mut self, notice: Option<String>, cx: &mut Context<Self>) {
        self.notice = notice;
        cx.notify();
    }

    pub fn receive(&mut self, event: Event, cx: &mut Context<Self>) {
        self.inbox.receive(event);
        cx.notify();
    }

    pub fn set_scale(&mut self, scale: Scale, window: &mut Window, cx: &mut Context<Self>) {
        self.scale = scale;
        let size = px(16.0 * scale.factor());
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
        self.collision = outcome
            .err()
            .map(|other| (command, keystroke.to_owned(), Some(other)));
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
                self.pages.recovery_guide = !self.pages.recovery_guide;
                cx.notify();
                true
            }
            Intent::General(choice) => {
                if let Err(error) = self.workspace.sources().set_general(*choice) {
                    self.set_notice(Some(error), cx);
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
                        self.set_notice(Some(tr!("Task data purged.").to_owned()), cx);
                    }
                    Err(error) => self.set_notice(Some(error), cx),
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
                        Err(error) => self.set_notice(Some(error.to_string()), cx),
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
                        self.set_notice(Some(tr!("Local data deleted.").to_owned()), cx);
                    }
                    Err(error) => self.set_notice(Some(error), cx),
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
                self.pages.mcp_result = output;
                self.pages.menu = None;
            }
            Err(error) => self.pages.settings_error = Some(error),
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

    pub(crate) fn run_setting(
        &mut self,
        intent: &Intent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        orbist_trace::event!("desktop.setting_action", "action": intent.as_ref());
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
        if matches!(intent, Intent::Open(_)) {
            self.recording = None;
            self.key_test_mode = false;
            self.key_test_result = None;
            self.collision = None;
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
        self.set_scale(Scale::clamped(current.scale), window, cx);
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

    fn scroll_approval_command(&mut self, stroke: &str, cx: &mut Context<Self>) {
        orbist_trace::skip!("Keyboard scrolling through an approval command preview");
        let Some(card) = self.active_card().filter(approval::is_approval) else {
            return;
        };
        let lines = approval::command_lines(&card);
        let max_index = lines.len().saturating_sub(1);
        let next = match stroke {
            "up" => self.approval_cmd_index.saturating_sub(1),
            "down" => (self.approval_cmd_index + 1).min(max_index),
            "pageup" => self
                .approval_cmd_index
                .saturating_sub(approval::VISIBLE_LINES),
            "pagedown" => (self.approval_cmd_index + approval::VISIBLE_LINES).min(max_index),
            "home" => 0,
            "end" => max_index,
            _ => return,
        };
        self.approval_cmd_index = next;
        if stroke == "end" {
            self.approval_cmd_scroll.scroll_to_bottom();
        } else {
            self.approval_cmd_scroll.scroll_to_item(next);
        }
        cx.notify();
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        orbist_trace::skip!("Key dispatch leaves scale tracing to run_setting");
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
            if spelled(keystroke) == primary_keystroke("s") {
                self.save_viewed(cx);
                return;
            }
            match keystroke.key.as_str() {
                "+" | "=" => self.zoom = (self.zoom + 25).min(400),
                "-" => self.zoom = self.zoom.saturating_sub(25).max(25),
                "0" | "1" => self.zoom = 100,
                _ => return,
            }
            cx.notify();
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
            if matches!(stroke.as_str(), "tab" | "shift-tab") {
                if keystroke.modifiers.shift {
                    window.focus_prev(cx);
                } else {
                    window.focus_next(cx);
                }
                cx.stop_propagation();
                return;
            }
            if self.pages.tab == SettingsTab::Devices
                && matches!(stroke.as_str(), ALLOW_DESKTOP_KEY | REFUSE_DESKTOP_KEY)
            {
                if let Some(request) = self.desktop_request.get_mut().clone() {
                    self.decide_desktop_guarded(
                        crate::card_guard::ActionRoute::DesktopConsent,
                        request,
                        stroke == ALLOW_DESKTOP_KEY,
                        event.is_held,
                        window,
                        cx,
                    );
                }
                return;
            }
            match self.invite_intent(&stroke) {
                Some(intent) => self.run_setting(&intent, window, cx),
                None => self.settings_key(&keystroke.key, window, cx),
            }
            return;
        }
        if !matches!(
            self.session.overlay(),
            Some(Overlay::Cards | Overlay::TaskDetail(_))
        ) {
            return;
        }
        self.card_key_down(event, &stroke, window, cx);
    }

    fn card_key_down(
        &mut self,
        event: &KeyDownEvent,
        stroke: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        orbist_trace::skip!("Routes every card keyboard input through the single armed gate");
        if let Ok(number @ 1..=4) = stroke.parse::<usize>()
            && self
                .active_card()
                .is_some_and(|card| !card.choices.is_empty())
        {
            self.run_card_choice(
                crate::card_guard::ActionRoute::Digit,
                number - 1,
                event.is_held,
                window,
                cx,
            );
            return;
        }
        if matches!(stroke, "tab" | "shift-tab")
            && self.card_open_source() == crate::card_guard::OpenSource::Automatic
        {
            self.arm_active_card(window, cx);
            return;
        }
        if matches!(
            stroke,
            "up" | "down" | "pageup" | "pagedown" | "home" | "end"
        ) && self
            .active_card()
            .is_some_and(|card| approval::is_approval(&card))
        {
            self.scroll_approval_command(stroke, cx);
            return;
        }
        let route = match stroke {
            "enter" | "return" => {
                self.press_card_hotkey(
                    crate::card_guard::ActionRoute::Enter,
                    Hotkey::Enter,
                    event.is_held,
                    window,
                    cx,
                );
                return;
            }
            "space" => {
                if let Some(card) = self.active_card() {
                    let field_state = self.field_state(window, cx);
                    let decision = self.evaluate_card_gate(
                        &card,
                        crate::card_guard::ActionRoute::Space,
                        Answer::Free,
                        crate::card_guard::CardActionKind::Other,
                        event.is_held,
                        field_state,
                    );
                    if decision.is_err() {
                        cx.stop_propagation();
                    }
                }
                return;
            }
            _ => crate::card_guard::ActionRoute::PrimaryShortcut,
        };
        let active = self.active_card();
        for number in 1..=4_usize {
            if stroke == primary_keystroke(&number.to_string()) {
                if active.is_some_and(|card| !card.choices.is_empty()) {
                    self.run_card_choice(route, number - 1, event.is_held, window, cx);
                } else {
                    self.press_primary_key(stroke, event.is_held, window, cx);
                }
                return;
            }
        }
        self.press_primary_key(stroke, event.is_held, window, cx);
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

    fn handle_key_test(&mut self, stroke: &str, is_modifier: bool, cx: &mut Context<Self>) -> bool {
        orbist_trace::skip!("Handles shortcut test mode without executing commands");
        if !self.key_test_mode {
            return false;
        }
        self.key_test_mode = false;
        if self.session.overlay() != Some(&Overlay::Settings)
            || self.pages.tab != SettingsTab::Keyboard
        {
            return false;
        }
        cx.stop_propagation();
        if is_modifier {
            self.key_test_mode = true;
            return true;
        }
        let action = reserved_action(stroke)
            .map(crate::locale::shown)
            .or_else(|| {
                Command::ALL
                    .into_iter()
                    .find(|&command| self.keymap.matches(command, stroke))
                    .map(Command::name)
            });
        orbist_trace::event!("desktop.shortcut_test", "matched": action.is_some());
        self.key_test_result = Some(action.map_or_else(
            || tr!("No action assigned").to_owned(),
            |name| tr!("Would run: {name}", name = name),
        ));
        cx.notify();
        true
    }

    fn shortcut(
        &mut self,
        event: &gpui::KeystrokeEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        orbist_trace::skip!("Shortcut dispatch must not record input or recalled text");
        if !event
            .context_stack
            .iter()
            .any(|context| context.contains(ROOT))
            && !self.regain_settings_focus(window, cx)
        {
            return;
        }
        let stroke = spelled(&event.keystroke);
        if self.handle_key_test(&stroke, event.keystroke.is_modifier_key(), cx) {
            return;
        }
        if let Some(command) = self.recording {
            cx.stop_propagation();
            if !event.keystroke.is_modifier_key() {
                if reserved_action(&stroke).is_some() {
                    self.recording = None;
                    self.collision = Some((command, stroke, None));
                    cx.notify();
                } else {
                    let _collision_is_shown = self.record_key(command, &stroke, window, cx);
                }
            }
            return;
        }
        if event.input_preference == gpui::InputPreference::CharacterInput {
            return;
        }
        if matches!(stroke.as_str(), "up" | "down") {
            let older = stroke == "up";
            if self.query.focus_handle(cx).is_focused(window) {
                self.move_result(if older { -1 } else { 1 }, cx);
                cx.stop_propagation();
                return;
            }
            if self.composer_is_focused(window, cx) {
                self.recall_message(older, window, cx);
                cx.stop_propagation();
                return;
            }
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
            .any(|context| crate::card_guard::is_text_input_context(&format!("{context:?}")))
            && !keymap.while_typing(command)
        {
            return;
        }
        if command == Command::Open
            && (self.is_ime_composing(cx)
                || matches!(
                    self.session.overlay(),
                    Some(Overlay::Cards | Overlay::TaskDetail(_))
                ))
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
            Command::FindInCard | Command::PointAt => {
                if self.session.overlay() != Some(&Overlay::Cards) {
                    return;
                }
                self.set_notice(Some(command.name().to_owned()), cx);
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

    fn press_primary_key(
        &mut self,
        stroke: &str,
        is_held: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        orbist_trace::skip!("Dispatches primary card hotkey through run_card_action");
        let pressed = self.active_card().and_then(|card| {
            card.actions.iter().position(|action| match action.hotkey {
                Hotkey::Primary(key) => primary_keystroke(key) == stroke,
                Hotkey::PrimaryEnter => primary_keystroke("enter") == stroke,
                Hotkey::None | Hotkey::Enter | Hotkey::Escape => false,
            })
        });
        if let Some(action) = pressed {
            self.run_card_action(
                crate::card_guard::ActionRoute::PrimaryShortcut,
                action,
                is_held,
                window,
                cx,
            );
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

    fn modifiers_changed(
        &mut self,
        event: &ModifiersChangedEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        orbist_trace::skip!("Releasing Shift during steering leaves focus and draft text private");
        if !event.modifiers.modified() && !self.steering.focus_handle(cx).is_focused(window) {
            self.session.end_switch();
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
        match self.workspace.choose_login(self.session.active(), mode) {
            Ok(()) => {
                if let Some(account) = account {
                    self.workspace
                        .sources()
                        .change_account(account, AccountChange::FirstMate);
                }
            }
            Err(error) => self.set_notice(Some(error), cx),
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
            self.set_notice(Some(tr!("Copied {command}", command = address)), cx);
            return;
        }
        self.composer.focus_handle(cx).focus(window, cx);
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
        self.observe_active_card();
        let body = if let Some(recovery) = self.workspace.store_recovery() {
            views::store_recovery(self, &recovery, cx)
        } else if self.session.in_first_run() {
            first_run::view(self, cx)
        } else if self.session.overlay() == Some(&Overlay::Settings) {
            settings_page::view(self, window, cx)
        } else {
            chrome::main_view(self, window, cx)
        };
        let overlay = match self.session.overlay() {
            Some(Overlay::Search) => Some(search_panel::view(self, cx)),
            Some(Overlay::Cards) if matches!(self.session.stage(), Stage::Viewer(_)) => None,
            Some(Overlay::Cards) => Some(cards::stack(self, window.viewport_size(), cx)),
            Some(Overlay::TaskDetail(key)) => Some(cards::detail(self, &key.clone(), cx)),
            Some(Overlay::Connect) => Some(first_run::connect_overlay(self, cx)),
            Some(Overlay::Settings) | None => None,
        };
        let entity = cx.weak_entity();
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
            .child(
                gpui::canvas(
                    move |_, _, cx| {
                        let _updated = entity.update(cx, |shell, _| {
                            shell.rendered_once.set(true);
                        });
                    },
                    |_, (), _, _| {},
                )
                .absolute()
                .w(px(0.0))
                .h(px(0.0)),
            )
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
            .children(views::notices(self, cx))
            .children(self.waiting_announcement.as_ref().map(|(seq, text)| {
                common::control(
                    gpui::SharedString::from(format!("waiting-live-region-{seq}")),
                    gpui::Role::Status,
                    text.clone(),
                )
                .absolute()
                .w(px(1.0))
                .h(px(1.0))
                .overflow_hidden()
                .opacity(0.0)
            }))
            .children(self.toolbar_popup(cx))
    }
}

const SETTLING_OPACITY: f32 = 0.65;

#[derive(Default)]
struct CardPressState {
    button_bounds: std::collections::HashMap<String, gpui::Bounds<gpui::Pixels>>,
    pending_press: Option<CardPress>,
    settle_timer_origin: std::cell::Cell<Option<u64>>,
    moved_at: u64,
}

struct DecisionButton {
    key: String,
    card: crate::card_guard::CardFingerprint,
    route: crate::card_guard::ActionRoute,
    disabled: bool,
}

#[derive(Clone, Debug, PartialEq)]
struct CardPress {
    key: String,
    card: crate::card_guard::CardFingerprint,
    position: gpui::Point<gpui::Pixels>,
    bounds: Option<gpui::Bounds<gpui::Pixels>>,
    at_ms: u64,
    age_at_down_ms: u64,
    settled_at_down: bool,
}

struct GuardedButton {
    inner: gpui::Stateful<gpui::Div>,
    key: String,
    opacity: f32,
    disabled: bool,
    a11y_disabled: std::cell::Cell<bool>,
}

impl gpui::Element for GuardedButton {
    type RequestLayoutState = <gpui::Stateful<gpui::Div> as gpui::Element>::RequestLayoutState;
    type PrepaintState = <gpui::Stateful<gpui::Div> as gpui::Element>::PrepaintState;

    fn id(&self) -> Option<gpui::ElementId> {
        orbist_trace::skip!("Delegate element id to wrapped button");
        <gpui::Stateful<gpui::Div> as gpui::Element>::id(&self.inner)
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        orbist_trace::skip!("Delegate source location to wrapped button");
        self.inner.source_location()
    }

    fn a11y_role(&self) -> Option<gpui::Role> {
        orbist_trace::skip!("Delegate accessibility role to wrapped button");
        self.inner.a11y_role()
    }

    fn write_a11y_info(&self, node: &mut gpui::accesskit::Node) {
        orbist_trace::skip!("Expose settling or blocked decision buttons as disabled");
        self.inner.write_a11y_info(node);
        if self.disabled {
            node.set_disabled();
        }
        self.a11y_disabled.set(node.is_disabled());
    }

    fn request_layout(
        &mut self,
        id: Option<&gpui::GlobalElementId>,
        inspector_id: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (gpui::LayoutId, Self::RequestLayoutState) {
        orbist_trace::skip!("Delegate layout to wrapped button");
        self.inner.request_layout(id, inspector_id, window, cx)
    }

    fn prepaint(
        &mut self,
        id: Option<&gpui::GlobalElementId>,
        inspector_id: Option<&gpui::InspectorElementId>,
        bounds: gpui::Bounds<gpui::Pixels>,
        request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        orbist_trace::skip!("Delegate prepaint to wrapped button");
        self.inner
            .prepaint(id, inspector_id, bounds, request_layout, window, cx)
    }

    fn paint(
        &mut self,
        id: Option<&gpui::GlobalElementId>,
        inspector_id: Option<&gpui::InspectorElementId>,
        bounds: gpui::Bounds<gpui::Pixels>,
        request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        orbist_trace::skip!("Delegate paint and record dimming state for probes");
        probe::note_decision_button(
            &self.key,
            self.opacity,
            self.disabled,
            self.a11y_disabled.get(),
        );
        self.inner.paint(
            id,
            inspector_id,
            bounds,
            request_layout,
            prepaint,
            window,
            cx,
        );
    }
}

#[cfg(test)]
mod settling_contrast_tests {
    use super::SETTLING_OPACITY;
    use crate::themes::{DARK_PALETTE, LIGHT_PALETTE, MIN_TEXT_CONTRAST};

    fn channel(value: f32) -> f32 {
        let s = value / 255.0;
        if s <= 0.03928 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    }

    fn luminance([r, g, b]: [f32; 3]) -> f32 {
        0.2126 * channel(r.round()) + 0.7152 * channel(g.round()) + 0.0722 * channel(b.round())
    }

    fn unpack(rgb: u32) -> [f32; 3] {
        [
            f32::from(((rgb >> 16) & 0xff) as u8),
            f32::from(((rgb >> 8) & 0xff) as u8),
            f32::from((rgb & 0xff) as u8),
        ]
    }

    fn blend(fg: [f32; 3], bg: [f32; 3], alpha: f32) -> [f32; 3] {
        [
            fg[0] * alpha + bg[0] * (1.0 - alpha),
            fg[1] * alpha + bg[1] * (1.0 - alpha),
            fg[2] * alpha + bg[2] * (1.0 - alpha),
        ]
    }

    fn contrast(a: [f32; 3], b: [f32; 3]) -> f32 {
        let l1 = luminance(a);
        let l2 = luminance(b);
        (l1.max(l2) + 0.05) / (l1.min(l2) + 0.05)
    }

    #[test]
    fn settling_button_dimming_keeps_readable_contrast() {
        for (name, palette) in [("dark", DARK_PALETTE), ("light", LIGHT_PALETTE)] {
            let wash_alpha = f32::from((palette.accent_wash & 0xff) as u8) / 255.0;
            let bg = blend(
                unpack(palette.accent_wash >> 8),
                unpack(palette.raised),
                wash_alpha,
            );
            let fg = blend(unpack(palette.text), bg, SETTLING_OPACITY);
            let ratio = contrast(fg, bg);
            assert!(ratio >= MIN_TEXT_CONTRAST, "{name}:{ratio:.2}");
        }
    }
}
