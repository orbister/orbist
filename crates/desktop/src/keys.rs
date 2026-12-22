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
    Open,
    Dismiss,
}

impl Command {
    pub const ALL: [Self; 19] = [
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

impl<'de> serde::Deserialize<'de> for Keymap {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        orbist_trace::skip!("Local shortcut preferences may contain typed keys");
        let values = <serde_json::Value as serde::Deserialize>::deserialize(deserializer)?;
        let mut map = Self::default();
        if let Some(entries) = values.as_object() {
            for (name, value) in entries {
                let Ok(command) = serde_json::from_value(serde_json::Value::String(name.clone()))
                else {
                    continue;
                };
                if matches!(command, Command::Talk | Command::Abandon) {
                    continue;
                }
                match value {
                    serde_json::Value::Null => map.remove(command),
                    serde_json::Value::String(key)
                        if !key.is_empty() && !is_reserved_stroke(key) =>
                    {
                        map.changes.insert(command, Some(key.clone()));
                    }
                    _ => {}
                }
            }
        }
        Ok(map)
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
        if let Some(reserved) = reserved_command(keystroke) {
            return Some(reserved);
        }
        if is_card_pick_key(keystroke) {
            return Some(Command::Cards);
        }
        if matches!(command, Command::Talk | Command::Abandon) {
            return Some(command);
        }
        Command::ALL
            .into_iter()
            .find(|other| *other != command && self.matches(*other, keystroke))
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

pub(crate) fn reserved_command(stroke: &str) -> Option<Command> {
    orbist_trace::skip!("Static voice bindings, no shortcut logging");
    [Command::Talk, Command::Abandon]
        .into_iter()
        .find(|command| command.default_keystroke() == stroke)
}

pub(crate) fn is_card_pick_key(stroke: &str) -> bool {
    orbist_trace::skip!("Static reserved card pick chords");
    matches!(
        stroke,
        "alt-1" | "alt-2" | "alt-3" | "alt-4" | "alt-5" | "alt-6" | "alt-7" | "alt-8" | "alt-9"
    )
}

pub(crate) fn is_reserved_stroke(stroke: &str) -> bool {
    orbist_trace::skip!("Static reserved voice and card pick chords");
    reserved_command(stroke).is_some() || is_card_pick_key(stroke)
}

pub(crate) fn reserved_action(stroke: &str) -> Option<&'static str> {
    orbist_trace::skip!("Static voice and card bindings, no shortcut logging");
    match reserved_command(stroke) {
        Some(Command::Talk) => Some("Talk to your first mate"),
        Some(Command::Abandon) => Some("Abandon"),
        _ if is_card_pick_key(stroke) => Some("Card selection"),
        _ => None,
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

#[cfg(kani)]
#[kani::proof]
fn key_conflict_blocks_reserved_and_voice_commands() {
    orbist_trace::skip!("Bounded conflict decision proof does not process user input");
    let key: u8 = kani::any();
    kani::assume(key.is_ascii_digit() || matches!(key, b'm' | b'b' | b'y'));
    let mut stroke = *b"alt-0";
    stroke[4] = key;
    let Ok(text) = std::str::from_utf8(&stroke) else {
        return;
    };
    let map = Keymap::default();
    let expected_reserved = matches!(key, b'm' | b'b') || matches!(key, b'1'..=b'9');
    assert_eq!(is_reserved_stroke(text), expected_reserved);
    if expected_reserved {
        assert!(map.conflict(Command::Search, text).is_some());
    } else {
        assert_eq!(map.conflict(Command::Search, text), None);
    }
    assert_eq!(
        map.conflict(Command::Talk, text),
        match key {
            b'b' => Some(Command::Abandon),
            b'1'..=b'9' => Some(Command::Cards),
            _ => Some(Command::Talk),
        }
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keycap_and_label_format_both_platforms() {
        assert_eq!(keycap_for_platform("alt-b", false), "Alt+B");
        assert_eq!(keycap_for_platform("alt-m", false), "Alt+M");
        assert_eq!(keycap_for_platform("alt-b", true), "⌥B");
        assert_eq!(keycap_for_platform("alt-m", true), "⌥M");
        assert_eq!(
            labelled("Abandon recording", &keycap_for_platform("alt-b", false)),
            "Abandon recording, Alt+B"
        );
        assert_eq!(
            labelled("Abandon recording", &keycap_for_platform("alt-b", true)),
            "Abandon recording, ⌥B"
        );
        assert_eq!(
            labelled("Talk", &keycap_for_platform("alt-m", false)),
            "Talk, Alt+M"
        );
        assert_eq!(
            labelled("Talk", &keycap_for_platform("alt-m", true)),
            "Talk, ⌥M"
        );
    }

    #[test]
    fn reserved_keys_are_rejected_and_cleaned_on_load() {
        let mut map = Keymap::default();
        assert_eq!(map.record(Command::Search, "alt-m"), Err(Command::Talk));
        assert_eq!(map.record(Command::Search, "alt-b"), Err(Command::Abandon));
        for digit in 1..=9 {
            let stroke = format!("alt-{digit}");
            assert!(is_reserved_stroke(&stroke), "{stroke}");
            assert_eq!(map.record(Command::Search, &stroke), Err(Command::Cards));
        }
        assert!(!is_reserved_stroke("alt-0"));

        let saved = r#"{
            "Search": "alt-m",
            "Board": "alt-b",
            "Cards": "alt-1",
            "Settings": "alt-9",
            "FindTask": "alt-y",
            "Talk": null,
            "Abandon": "alt-z"
        }"#;
        let loaded: Keymap = serde_json::from_str(saved).expect("valid saved keymap");
        assert_eq!(
            loaded.keystroke(Command::Search).as_deref(),
            Some(Command::Search.default_keystroke())
        );
        assert_eq!(
            loaded.keystroke(Command::Board).as_deref(),
            Some(Command::Board.default_keystroke())
        );
        assert_eq!(
            loaded.keystroke(Command::Cards).as_deref(),
            Some(Command::Cards.default_keystroke())
        );
        assert_eq!(
            loaded.keystroke(Command::Settings).as_deref(),
            Some(Command::Settings.default_keystroke())
        );
        assert_eq!(
            loaded.keystroke(Command::FindTask).as_deref(),
            Some("alt-y")
        );
        assert_eq!(
            loaded.keystroke(Command::Talk).as_deref(),
            Some(Command::Talk.default_keystroke())
        );
        assert_eq!(
            loaded.keystroke(Command::Abandon).as_deref(),
            Some(Command::Abandon.default_keystroke())
        );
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
