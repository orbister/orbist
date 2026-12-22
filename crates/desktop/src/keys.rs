use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Command {
    Search,
    Cards,
    Board,
    FindTask,
    Settings,
    SwitchFirstMate,
    PreviousCrew,
    NextCrew,
    PreviousCard,
    NextCard,
    PutAside,
    PutAllAside,
    Maximize,
    Talk,
    Abandon,
    MainMessage,
    ZoomIn,
    ZoomOut,
    ResetZoom,
    Save,
    Open,
    Dismiss,
}

impl Command {
    pub const ALL: [Self; 20] = [
        Self::Search,
        Self::Cards,
        Self::Board,
        Self::FindTask,
        Self::Settings,
        Self::SwitchFirstMate,
        Self::PreviousCrew,
        Self::NextCrew,
        Self::PreviousCard,
        Self::NextCard,
        Self::PutAside,
        Self::PutAllAside,
        Self::Maximize,
        Self::MainMessage,
        Self::ZoomIn,
        Self::ZoomOut,
        Self::ResetZoom,
        Self::Save,
        Self::Open,
        Self::Dismiss,
    ];

    #[must_use]
    pub fn name(self) -> &'static str {
        orbist_trace::skip!("Static command label lookup");
        match self {
            Self::Talk => tr!("Talk"),
            Self::Abandon => tr!("Abandon"),
            Self::Search => tr!("Search"),
            Self::Cards => tr!("Open cards"),
            Self::Board => tr!("Task board"),
            Self::FindTask => tr!("Find a task"),
            Self::Settings => tr!("Settings"),
            Self::SwitchFirstMate => tr!("Switch first mate"),
            Self::PreviousCrew => tr!("Previous crewmate"),
            Self::NextCrew => tr!("Next crewmate"),
            Self::PreviousCard => tr!("Previous card"),
            Self::NextCard => tr!("Next card"),
            Self::PutAside => tr!("Put card aside"),
            Self::PutAllAside => tr!("Put every card aside"),
            Self::Maximize => tr!("Maximize the card"),
            Self::MainMessage => tr!("Main message"),
            Self::ZoomIn => tr!("Zoom in"),
            Self::ZoomOut => tr!("Zoom out"),
            Self::ResetZoom => tr!("Reset zoom"),
            Self::Save => tr!("Save"),
            Self::Open => tr!("Open"),
            Self::Dismiss => tr!("Close"),
        }
    }

    #[must_use]
    pub fn default_keystroke(self) -> &'static str {
        orbist_trace::skip!("Static platform key binding lookup");
        let mac = cfg!(target_os = "macos");
        let pick = |cmd, ctrl| if mac { cmd } else { ctrl };
        match self {
            Self::Talk => "alt-m",
            Self::Abandon => "alt-b",
            Self::Search => pick("cmd-k", "ctrl-k"),
            Self::Cards => pick("cmd-j", "ctrl-j"),
            Self::Board => pick("cmd-b", "ctrl-b"),
            Self::FindTask => pick("cmd-shift-f", "ctrl-shift-f"),
            Self::Settings => pick("cmd-,", "ctrl-,"),
            Self::SwitchFirstMate => "ctrl-tab",
            Self::PreviousCrew => "alt-left",
            Self::NextCrew => "alt-right",
            Self::PreviousCard => pick("cmd-shift-[", "ctrl-shift-["),
            Self::NextCard => pick("cmd-shift-]", "ctrl-shift-]"),
            Self::PutAside => pick("cmd-shift-x", "ctrl-shift-x"),
            Self::PutAllAside => pick("cmd-alt-x", "ctrl-alt-x"),
            Self::Maximize => pick("cmd-shift-e", "ctrl-shift-e"),
            Self::MainMessage => pick("cmd-l", "ctrl-l"),
            Self::ZoomIn => pick("cmd-=", "ctrl-="),
            Self::ZoomOut => pick("cmd--", "ctrl--"),
            Self::ResetZoom => pick("cmd-0", "ctrl-0"),
            Self::Save => pick("cmd-s", "ctrl-s"),
            Self::Open => "enter",
            Self::Dismiss => "escape",
        }
    }
}

#[must_use]
pub fn keycap_for_platform(keystroke: &str, mac: bool) -> String {
    orbist_trace::skip!("Formatting a keycap for display only");
    let keystroke = keystroke.replace("--", "-−");
    let parts: Vec<String> = keystroke
        .split('-')
        .map(|part| match part {
            "cmd" => "⌘".to_owned(),
            "ctrl" if mac && !keystroke.ends_with("tab") => "⌃".to_owned(),
            "ctrl" => tr!("Ctrl").to_owned(),
            "shift" if mac => "⇧".to_owned(),
            "shift" => tr!("Shift").to_owned(),
            "alt" if mac => "⌥".to_owned(),
            "alt" => tr!("Alt").to_owned(),
            "enter" => "⏎".to_owned(),
            "escape" => tr!("Esc").to_owned(),
            "tab" => tr!("Tab").to_owned(),
            "left" => "←".to_owned(),
            "right" => "→".to_owned(),
            other => other.to_uppercase(),
        })
        .collect();
    parts.join(if mac { "" } else { "+" })
}

#[must_use]
pub fn keycap_for(keystroke: &str) -> String {
    orbist_trace::skip!("Delegates to platform keycap formatter");
    keycap_for_platform(keystroke, cfg!(target_os = "macos"))
}

#[must_use]
pub fn primary_keystroke(key: &str) -> String {
    let modifier = if cfg!(target_os = "macos") {
        "cmd"
    } else {
        "ctrl"
    };
    format!("{modifier}-{key}")
}

#[must_use]
pub fn labelled(name: &str, keycap: &str) -> String {
    format!("{name}, {keycap}")
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
#[serde(transparent)]
pub struct Keymap {
    changes: HashMap<Command, Option<String>>,
}

impl Keymap {
    #[must_use]
    pub fn clean_json(values: &serde_json::Value) -> (Self, Vec<Command>) {
        orbist_trace::skip!("Clean saved shortcut preferences without logging typed keys");
        let mut map = Self::default();
        let mut cleaned = Vec::new();
        let mut explicit = std::collections::HashSet::new();
        let mut claimed = std::collections::HashSet::new();
        let Some(entries) = values.as_object() else {
            return (map, cleaned);
        };
        let mut parsed = HashMap::new();
        for (name, value) in entries {
            let Ok(command) =
                serde_json::from_value::<Command>(serde_json::Value::String(name.clone()))
            else {
                continue;
            };
            if matches!(command, Command::Talk | Command::Abandon) {
                cleaned.push(command);
                continue;
            }
            parsed.insert(command, value);
        }
        for command in Command::ALL {
            let Some(value) = parsed.get(&command) else {
                continue;
            };
            match value {
                serde_json::Value::Null => {
                    map.remove(command);
                    explicit.insert(command);
                }
                serde_json::Value::String(key) if !key.is_empty() && !is_reserved_stroke(key) => {
                    if claimed.contains(key.as_str()) {
                        map.remove(command);
                        explicit.insert(command);
                        cleaned.push(command);
                    } else {
                        claimed.insert(key.clone());
                        map.changes.insert(command, Some(key.clone()));
                        explicit.insert(command);
                    }
                }
                _ => {
                    cleaned.push(command);
                }
            }
        }
        for command in Command::ALL {
            if explicit.contains(&command) {
                continue;
            }
            let default = command.default_keystroke();
            if claimed.contains(default) {
                map.remove(command);
                if !cleaned.contains(&command) {
                    cleaned.push(command);
                }
            } else {
                claimed.insert(default.to_owned());
            }
        }
        (map, cleaned)
    }
}

impl<'de> serde::Deserialize<'de> for Keymap {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        orbist_trace::skip!("Local shortcut preferences may contain typed keys");
        let values = <serde_json::Value as serde::Deserialize>::deserialize(deserializer)?;
        Ok(Self::clean_json(&values).0)
    }
}

impl Keymap {
    pub(crate) fn while_typing(&self, command: Command) -> bool {
        orbist_trace::skip!("Static shortcut scope excludes field navigation and editing");
        let Some(key) = self.keystroke(command) else {
            return false;
        };
        command != Command::Open
            && (key == "escape"
                || (key.starts_with("alt-") || key.starts_with("ctrl-") || key.starts_with("cmd-"))
                    && !matches!(
                        key.strip_prefix("ctrl-")
                            .or_else(|| key.strip_prefix("cmd-")),
                        Some(
                            "a" | "c"
                                | "v"
                                | "x"
                                | "z"
                                | "shift-z"
                                | "backspace"
                                | "delete"
                                | "left"
                                | "right"
                        )
                    ))
    }

    #[must_use]
    pub fn keystroke(&self, command: Command) -> Option<String> {
        self.changes.get(&command).map_or_else(
            || Some(command.default_keystroke().to_owned()),
            Clone::clone,
        )
    }

    #[must_use]
    pub fn keycap(&self, command: Command) -> String {
        self.keystroke(command)
            .map_or_else(|| tr!("unbound").to_owned(), |stroke| keycap_for(&stroke))
    }

    #[must_use]
    pub fn label(&self, command: Command) -> String {
        orbist_trace::skip!("Accessible labels use the private effective shortcut");
        labelled(command.name(), &self.keycap(command))
    }

    pub(crate) fn matches(&self, command: Command, stroke: &str) -> bool {
        orbist_trace::skip!("Pure shortcut lookup without recording typed keys");
        let default = command.default_keystroke();
        let binding = self
            .changes
            .get(&command)
            .map_or(Some(default), Option::as_deref);
        binding == Some(stroke)
            || (command == Command::ZoomIn
                && binding == Some(default)
                && matches!(
                    stroke.strip_prefix(default.trim_end_matches('=')),
                    Some("shift-=" | "+" | "shift-+")
                ))
    }

    #[must_use]
    pub fn conflict(&self, command: Command, keystroke: &str) -> Option<Command> {
        orbist_trace::skip!("Check private chords without dispatching any action");
        let other = Command::ALL
            .into_iter()
            .find(|candidate| *candidate != command && self.matches(*candidate, keystroke));
        match orbist_policy::desktop::key_conflict(
            matches!(command, Command::Talk | Command::Abandon),
            keystroke,
            other.is_some(),
        )? {
            orbist_policy::desktop::ConflictOwner::Reserved(
                orbist_policy::desktop::ReservedKey::Talk,
            ) => Some(Command::Talk),
            orbist_policy::desktop::ConflictOwner::Reserved(
                orbist_policy::desktop::ReservedKey::Abandon,
            ) => Some(Command::Abandon),
            orbist_policy::desktop::ConflictOwner::Reserved(
                orbist_policy::desktop::ReservedKey::CardPick,
            ) => Some(Command::Cards),
            orbist_policy::desktop::ConflictOwner::SelfReserved => Some(command),
            orbist_policy::desktop::ConflictOwner::OtherCommand => other,
        }
    }

    pub fn record(&mut self, command: Command, keystroke: &str) -> Result<(), Command> {
        orbist_trace::skip!("Shortcut collision check and assignment exclude user input");
        if let Some(other) = self.conflict(command, keystroke) {
            return Err(other);
        }
        if keystroke == command.default_keystroke() {
            self.reset(command);
        } else {
            self.changes.insert(command, Some(keystroke.to_owned()));
        }
        Ok(())
    }

    pub fn remove(&mut self, command: Command) {
        self.changes.insert(command, None);
    }

    pub fn reset(&mut self, command: Command) {
        self.changes.remove(&command);
    }

    #[must_use]
    pub fn changed(&self, command: Command) -> bool {
        self.changes.contains_key(&command)
    }
}

pub(crate) fn is_reserved_stroke(stroke: &str) -> bool {
    orbist_trace::skip!("Static reserved voice and card pick chords");
    orbist_policy::desktop::is_reserved_stroke(stroke)
}

pub(crate) fn reserved_action(stroke: &str) -> Option<&'static str> {
    orbist_trace::skip!("Static voice and card bindings, no shortcut logging");
    match orbist_policy::desktop::reserved_key(stroke)? {
        orbist_policy::desktop::ReservedKey::Talk => Some("Talk to your first mate"),
        orbist_policy::desktop::ReservedKey::Abandon => Some("Abandon"),
        orbist_policy::desktop::ReservedKey::CardPick => Some("Card selection"),
    }
}

#[cfg(kani)]
#[kani::proof]
fn only_voice_shortcuts_are_reserved() {
    orbist_trace::skip!("Bounded shortcut proof does not process user input");
    let key: u8 = kani::any();
    kani::assume(key.is_ascii_lowercase());
    let mut stroke = *b"alt-a";
    stroke[4] = key;
    if let Ok(text) = std::str::from_utf8(&stroke) {
        assert_eq!(reserved_action(text).is_some(), matches!(key, b'm' | b'b'));
    }
}

pub(crate) fn editor_navigation(stroke: &str) -> bool {
    orbist_trace::skip!("Static recovery keys for the shortcut editor");
    matches!(stroke, "enter" | "escape" | "tab" | "shift-tab")
}

#[cfg(kani)]
#[kani::proof]
fn editor_navigation_preserves_modified_commands() {
    orbist_trace::skip!("Bounded editor navigation proof");
    let (plain, modified) = match kani::any::<u8>() {
        0 => ("enter", "alt-enter"),
        1 => ("escape", "shift-escape"),
        2 => ("tab", "ctrl-tab"),
        _ => ("shift-tab", "ctrl-shift-tab"),
    };
    assert!(editor_navigation(plain));
    assert!(!editor_navigation(modified));
}
