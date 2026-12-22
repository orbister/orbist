use serde::{Deserialize, Serialize};

pub const DEVICE_RESTART: &str = "device-restart";
pub const DEVICE_CONTROL: &str = "device-control";

fn default_true() -> bool {
    orbist_trace::skip!("Serde default helper for additive device control flags");
    true
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_true(value: &bool) -> bool {
    orbist_trace::skip!("Serde skip-serializing helper for additive device control flags");
    *value
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum DeviceControl {
    Restart,
    Probe,
    Configure { values: Values },
    Machine { values: MachineValues },
    SignInCodex,
    Update {
        version: String,
    },
    Reclaim {
        target: u64,
    },
    LimitConcurrency {
        limit: u32,
    },
    CleanSession {
        task: String,
        #[serde(default = "default_true", skip_serializing_if = "is_true")]
        stop_process: bool,
        #[serde(default = "default_true", skip_serializing_if = "is_true")]
        forget_session: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        attempt: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ControlOrder {
    pub id: u64,
    pub action: DeviceControl,
}

pub const PROBE: &str = "device-probe-v1";
pub const PROBE_BIT: u64 = 1 << 61;
pub const MACHINE_SETTINGS: &str = "machine-settings-v1";
pub const MACHINE_BIT: u64 = 1 << 62;
pub type MachineValues = std::collections::BTreeMap<String, String>;

#[must_use]
pub fn valid_machine_values(values: &MachineValues) -> bool {
    orbist_trace::skip!("Allow only bounded machine references and sandbox modes on the wire");
    !values.is_empty()
        && values.iter().all(|(key, value)| {
            !value.is_empty()
                && value.len() <= 256
                && value
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"._-:/@+".contains(&c))
                && match key.as_str() {
                    "Harness" | "Account" | "Skill" | "Version" => true,
                    "Credential" => {
                        value.starts_with("vault://")
                            || matches!(value.as_str(), "system" | "keyring" | "default")
                    }
                    "Environment" => !value.to_ascii_lowercase().contains("danger-full-access"),
                    _ => false,
                }
        })
}

pub const SETTINGS: &str = "device-settings-v3";
pub const DEFAULT_WORKER_SLOTS: u32 = 1;
pub const CONFIG_BIT: u64 = 1 << 63;
pub type Values = std::collections::BTreeMap<SettingKey, SettingValue>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub enum SettingKey {
    Preset,
    Cap,
    #[serde(rename = "worker_routing")]
    Routing,
    Permission,
    Mcp,
    Diagnostics,
    Reference,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub enum SettingValue {
    Balanced,
    Background,
    One,
    Two,
    Automatic,
    ExplicitOnly,
    Inherit,
    Ask,
    Configured,
    Disabled,
    Normal,
    Quiet,
    SystemCodex,
    SystemClaude,
    SystemAgy,
    Grok,
    OpenRouter,
    Kimi,
}

impl SettingValue {
    #[must_use]
    pub fn reference(self) -> Option<&'static str> {
        orbist_trace::skip!("Only built-in worker login references can select a profile");
        match self {
            Self::SystemCodex => Some("system-codex"),
            Self::SystemClaude => Some("system-claude"),
            Self::SystemAgy => Some("system-agy"),
            _ => None,
        }
    }

    #[must_use]
    pub fn pi_provider(self) -> Option<&'static str> {
        orbist_trace::skip!("Closed provider names bind Pi references to reviewed destinations");
        match self {
            Self::Grok => Some("Grok"),
            Self::OpenRouter => Some("OpenRouter"),
            Self::Kimi => Some("Kimi Code"),
            _ => None,
        }
    }
}

impl SettingKey {
    #[must_use]
    pub fn choices(self) -> &'static [SettingValue] {
        use SettingValue as V;
        orbist_trace::skip!("Static allowlist shared by picker and installer");
        match self {
            Self::Preset => &[V::Balanced, V::Background],
            Self::Cap => &[V::One, V::Two],
            Self::Routing => &[V::Automatic, V::ExplicitOnly],
            Self::Permission => &[V::Inherit, V::Ask],
            Self::Mcp => &[V::Configured, V::Disabled],
            Self::Diagnostics => &[V::Normal, V::Quiet],
            Self::Reference => &[
                V::Automatic,
                V::SystemCodex,
                V::SystemClaude,
                V::SystemAgy,
                V::Grok,
                V::OpenRouter,
                V::Kimi,
            ],
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceSettings {
    pub desired: u64,
    pub applied: u64,
    pub values: Values,
    pub installed: Values,
    pub failed: bool,
}
impl DeviceSettings {
    #[must_use]
    pub fn agent_cap(&self) -> Option<u32> {
        orbist_trace::skip!("Only verified concurrency settings constrain admission");
        match self.installed.get(&SettingKey::Cap) {
            Some(SettingValue::One) => Some(1),
            Some(SettingValue::Two) => Some(2),
            _ => None,
        }
    }

    #[must_use]
    pub fn pending(&self) -> bool {
        orbist_trace::skip!("Read-only receipt comparison");
        self.desired != self.applied
    }
}

#[cfg(kani)]
mod proofs {
    #![allow(non_snake_case)]

    use super::*;
    use SettingValue as V;

    #[kani::proof]
    fn setting_value_reference__only_machine_login_profiles() {
        let value: V = kani::any();
        let reference = value.reference();
        assert_eq!(
            reference.is_some(),
            matches!(value, V::SystemCodex | V::SystemClaude | V::SystemAgy)
        );
        if reference.is_some() {
            assert!(value.pi_provider().is_none());
        }
    }

    #[kani::proof]
    fn setting_value_pi_provider__only_reviewed_providers() {
        let value: V = kani::any();
        let provider = value.pi_provider();
        assert_eq!(
            provider.is_some(),
            matches!(value, V::Grok | V::OpenRouter | V::Kimi)
        );
        assert!(!provider.is_some_and(str::is_empty));
    }

    #[kani::proof]
    #[kani::unwind(8)]
    fn setting_key_choices__caps_and_login_references_are_separate() {
        let value: V = kani::any();
        let key: SettingKey = kani::any();
        let choices = key.choices();
        assert!(!choices.is_empty());
        assert_eq!(
            choices.iter().filter(|&&v| v == value).count(),
            usize::from(choices.contains(&value))
        );
        if value.reference().is_some() || value.pi_provider().is_some() {
            assert_eq!(choices.contains(&value), key == SettingKey::Reference);
        }
        if key == SettingKey::Cap {
            assert_eq!(choices.contains(&value), matches!(value, V::One | V::Two));
        }
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn device_settings_agent_cap__unapplied_changes_cannot_increase_capacity() {
        let mut settings = DeviceSettings::default();
        settings.values.insert(SettingKey::Cap, SettingValue::Two);
        assert_eq!(settings.agent_cap(), None);
        let value = kani::any();
        settings.installed.insert(SettingKey::Cap, value);
        let cap = settings.agent_cap();
        assert_eq!(cap == Some(1), value == V::One);
        assert_eq!(cap == Some(2), value == V::Two);
        assert!(matches!(cap, None | Some(1..=2)));
        std::mem::forget(settings);
    }

    #[kani::proof]
    #[kani::unwind(2)]
    fn device_settings_pending__both_older_and_newer_receipts_are_pending() {
        let settings = DeviceSettings {
            desired: kani::any(),
            applied: kani::any(),
            failed: kani::any(),
            ..Default::default()
        };
        assert_eq!(!settings.pending(), settings.applied == settings.desired);
        kani::cover!(settings.pending() && settings.applied > settings.desired);
        kani::cover!(settings.pending() && settings.applied < settings.desired);
        std::mem::forget(settings);
    }
}
