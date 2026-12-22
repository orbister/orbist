use serde::{Deserialize, Serialize};

use crate::sources::{Appearance, PanelEntry, default_panels};

#[derive(Debug, Serialize, Deserialize)]
#[serde(default)]
#[allow(clippy::struct_excessive_bools)]
pub struct Prefs {
    #[serde(default)]
    pub scaled_rem: bool,
    pub collapsed_sides: [bool; 2],
    pub keymap: crate::keys::Keymap,
    #[serde(skip)]
    pub keymap_notice: Option<String>,
    pub first_run_done: bool,
    pub updates: crate::updates::Preferences,
    pub recent: Vec<String>,
    pub appearance: Appearance,
    pub muted: bool,
    pub music: bool,
    pub volume: u8,
    #[serde(default)]
    pub panel_version: u8,
    pub panels: Vec<PanelEntry>,
    pub projects_home: String,
    pub task_key: String,
    pub paused: bool,
    pub routing_mode: usize,
    pub summarize: usize,
    pub reporting: bool,
    pub observe: bool,
    pub start_at_login: bool,
    pub notify: bool,
    pub show_in_dock: bool,
    pub keep_files: bool,
    pub keep_days: u32,
    pub confirm_before_retry: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        orbist_trace::skip!("Default local preferences contain no user actions");
        Self {
            scaled_rem: true,
            collapsed_sides: [false; 2],
            keymap: crate::keys::Keymap::default(),
            keymap_notice: None,
            first_run_done: false,
            updates: crate::updates::Preferences::default(),
            recent: Vec::new(),
            appearance: Appearance {
                theme: 0,
                custom_theme: None,
                language: "English".to_owned(),
                scale: 100,
                reduced_motion: false,
                wash: 40,
                volume: 60,
                crew_model_names: true,
                side_by_side: true,
                keep_maximized: false,
                pause_when_away: true,
                notice_sound: true,
                card_size: 0,
                group_crew: true,
                app_font: 0,
                reading_font: 0,
                code_font: 0,
                style: 0,
            },
            muted: false,
            music: false,
            volume: 60,
            panel_version: 1,
            panels: default_panels(),
            projects_home: "~".into(),
            task_key: "ORB".to_owned(),
            paused: false,
            routing_mode: 0,
            summarize: 0,
            reporting: false,
            observe: crate::flows::current_build() != crate::flows::Build::Normal,
            start_at_login: false,
            notify: true,
            show_in_dock: false,
            keep_files: true,
            keep_days: 0,
            confirm_before_retry: true,
        }
    }
}

impl Prefs {
    pub fn from_saved_value(value: serde_json::Value) -> Result<(Self, bool), serde_json::Error> {
        let cleaned = value.get("keymap").map(crate::keys::Keymap::clean_json);
        let mut prefs: Self = serde_json::from_value(value)?;
        let mut changed = false;
        if let Some((keymap, entries)) = cleaned {
            prefs.keymap = keymap;
            if !entries.is_empty() {
                changed = true;
                orbist_trace::event!("desktop.keymap_cleaned", "count": entries.len());
                prefs.keymap_notice = Some(
                    tr!("Some saved shortcuts conflicted or used reserved keys and were cleared.")
                        .to_owned(),
                );
            }
        }
        Ok((prefs, changed))
    }

    pub fn upgrade_scale(&mut self) {
        if !self.scaled_rem {
            let from = self.appearance.scale;
            self.appearance.scale = orbist_policy::desktop::upgrade_scale(self.scaled_rem, from);
            self.scaled_rem = true;
            orbist_trace::event!(
                "desktop.scale_migrated",
                "from": from,
                "to": self.appearance.scale
            );
        }
    }

    pub fn upgrade_panels(&mut self) {
        orbist_trace::skip!("Backfill newly introduced panels in older local preferences");
        if self.panel_version == 0 {
            for panel in default_panels() {
                if matches!(panel.name.as_str(), "Automation" | "Batches")
                    && !self
                        .panels
                        .iter()
                        .any(|existing| existing.name == panel.name)
                {
                    self.panels.push(panel);
                }
            }
            self.panel_version = 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Prefs;

    #[test]
    fn custom_zoom_migrates_once() -> serde_json::Result<()> {
        for (old, new) in [(80, 64), (90, 72), (100, 100), (125, 100), (150, 120)] {
            let mut prefs = Prefs::default();
            prefs.appearance.scale = old;
            let mut saved = serde_json::to_value(prefs)?;
            if let Some(map) = saved.as_object_mut() {
                map.remove("scaled_rem");
            }
            let mut prefs: Prefs = serde_json::from_value(saved)?;
            prefs.upgrade_scale();
            let mut restarted: Prefs = serde_json::from_value(serde_json::to_value(prefs)?)?;
            restarted.upgrade_scale();
            assert_eq!(restarted.appearance.scale, new);
        }
        Ok(())
    }
    use crate::keys::Command;

    #[test]
    fn older_panels_gain_batches_once() -> serde_json::Result<()> {
        orbist_trace::skip!("Check panel migration preserves later user removals");
        let mut prefs: Prefs = serde_json::from_str(r#"{"panels":[]}"#)?;
        prefs.upgrade_panels();
        assert!(prefs.panels.iter().any(|entry| entry.name == "Batches"));
        prefs.panels.clear();
        prefs.upgrade_panels();
        assert_eq!(prefs.panels, Vec::new());
        Ok(())
    }

    #[test]
    fn older_preferences_get_general_defaults_that_change_nothing() -> serde_json::Result<()> {
        orbist_trace::skip!("Preference migration test");
        let old: Prefs = serde_json::from_str(r#"{"volume":21}"#)?;
        assert!(!old.start_at_login && !old.show_in_dock);
        assert!(old.notify && old.keep_files && old.confirm_before_retry);
        assert_eq!(old.keep_days, 0);
        let saved: Prefs = serde_json::from_str(&serde_json::to_string(&Prefs {
            start_at_login: true,
            keep_days: 30,
            confirm_before_retry: false,
            ..Prefs::default()
        })?)?;
        assert!(saved.start_at_login);
        assert_eq!(saved.keep_days, 30);
        assert!(!saved.confirm_before_retry);
        Ok(())
    }

    #[test]
    fn older_preferences_keep_unrelated_settings() -> serde_json::Result<()> {
        let old: Prefs = serde_json::from_str(r#"{"volume":21}"#)?;
        assert_eq!(old.volume, 21);
        assert!(!old.keymap.changed(Command::Search));
        let saved: Prefs = serde_json::from_str(
            r#"{"volume":22,"keymap":{"Future":null,"Search":"alt-y","Board":null,"Cards":42}}"#,
        )?;
        assert_eq!(saved.volume, 22);
        assert_eq!(
            saved.keymap.keystroke(Command::Search).as_deref(),
            Some("alt-y")
        );
        assert_eq!(saved.keymap.keystroke(Command::Board), None);
        assert!(!saved.keymap.changed(Command::Cards));
        Ok(())
    }
}
