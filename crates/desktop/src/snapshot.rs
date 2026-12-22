use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use anyhow::{Context as _, bail};
use gpui::{AppContext, Context, HeadlessAppContext, Window, px, size};
use gpui_component::Root;

use crate::assets::{Assets, load_fonts};
use crate::card::Card;
use crate::cases;
use crate::deck::CardView;
use crate::fixture::FixtureWorkspace;
use crate::keys::Command;
use crate::model::{ServiceNotice, Workspace};
use crate::pages::{Intent, SettingsTab};
use crate::session::{Overlay, Panel, Stage};
use crate::sources::AppearanceSource;
use crate::ui::{self, Motion, Shell};

type Prepare = fn(&mut Shell, &mut Window, &mut Context<Shell>);

struct State {
    workspace: FixtureWorkspace,
    motion: Motion,
    reduce_motion: bool,
    overlay: Option<Overlay>,
    prepare: Option<Prepare>,
    tab: Option<SettingsTab>,
}

fn main_state() -> State {
    State {
        workspace: FixtureWorkspace::every_state(),
        motion: Motion::Frozen(0.35),
        reduce_motion: false,
        overlay: None,
        prepare: None,
        tab: None,
    }
}

fn open(overlay: Overlay) -> State {
    State {
        overlay: Some(overlay),
        ..main_state()
    }
}

fn cards(cards: Vec<Card>, prepare: Option<Prepare>) -> State {
    State {
        workspace: FixtureWorkspace::with_cards(cards),
        prepare,
        ..open(Overlay::Cards)
    }
}

fn prepared(prepare: Prepare) -> State {
    State {
        prepare: Some(prepare),
        ..main_state()
    }
}

fn light(shell: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) {
    shell.run_setting(&Intent::Theme(1), window, cx);
}

fn card_state(name: &str) -> Option<State> {
    Some(match name {
        "stack-open" => open(Overlay::Cards),
        "cards-list" => State {
            prepare: Some(|shell, window, cx| {
                shell.put_aside(window, cx);
                shell.show_cards_as(CardView::List, window, cx);
            }),
            ..open(Overlay::Cards)
        },
        "cards-conversation" => State {
            prepare: Some(|shell, window, cx| {
                shell.choose(0, cx);
                shell.show_cards_as(CardView::Conversation, window, cx);
            }),
            ..open(Overlay::Cards)
        },
        "card-attention" => cards(vec![cases::allowance(), cases::sign_in()], None),
        "card-attention-sign-in" => cards(vec![cases::sign_in()], None),
        "card-attention-error" => cards(vec![cases::turn_failed()], None),
        "card-attention-stalled" => cards(vec![cases::stalled()], None),
        "card-action" => cards(vec![cases::required_action(), cases::consent()], None),
        "card-merge" => cards(vec![cases::merge()], None),
        "card-guide" => cards(vec![cases::questions()], None),
        "card-tradeoff" => cards(vec![cases::tradeoff()], None),
        "card-preview" => cards(vec![cases::prototype()], None),
        "card-note" => cards(cases::notes(), None),
        _ => return None,
    })
}

fn settings_tab(name: &str) -> Option<SettingsTab> {
    orbist_trace::skip!("Maps a snapshot name to a settings page");
    Some(match name {
        "settings-appearance" => SettingsTab::Appearance,
        "settings-panels" => SettingsTab::Panels,
        "settings-projects" => SettingsTab::Projects,
        "settings-project-page" => SettingsTab::ProjectPage(2),
        "settings-custom-api"
        | "settings-custom-api-error"
        | "settings-intelligence"
        | "settings-intelligence-long"
        | "settings-intelligence-150"
        | "settings-intelligence-disconnect"
        | "settings-intelligence-identity-changed"
        | "settings-intelligence-models" => SettingsTab::Intelligence,
        "settings-models" | "settings-models-system1" => SettingsTab::Models,
        "settings-usage"
        | "settings-usage-savings"
        | "settings-usage-drill"
        | "settings-usage-long"
        | "settings-usage-150"
        | "settings-usage-token-split"
        | "settings-usage-date-unknown"
        | "settings-usage-duplicate-accounts" => SettingsTab::Usage,
        "settings-runbooks" => SettingsTab::Runbooks,
        "settings-automation" => SettingsTab::Automation,
        "settings-automation-rule" => SettingsTab::AutomationRule(0),
        "settings-integrations" => SettingsTab::Integrations,
        "settings-secrets" => SettingsTab::Secrets,
        "settings-devices" | "settings-devices-long" => SettingsTab::Devices,
        "settings-personal-cloud" => SettingsTab::PersonalCloud,
        "settings-device-health" => SettingsTab::DeviceHealth(1),
        "settings-phone-detail" => SettingsTab::DeviceHealth(4),
        "settings-limits-long" => SettingsTab::Limits,
        "card-machine-setup" => SettingsTab::MachineSetup(1),
        "settings-observe" => SettingsTab::Observe,
        _ => return None,
    })
}

fn as_drawn(tab: SettingsTab) -> Option<Intent> {
    orbist_trace::skip!("Selects the open menu for a snapshot");
    Some(match tab {
        SettingsTab::Intelligence => Intent::Menu("menu Codex · Work".to_owned()),
        SettingsTab::Integrations => Intent::ShowActions("GitHub".to_owned()),
        _ => return None,
    })
}

fn desktop_state(name: &str) -> Option<State> {
    const KEY: &str = "8EFWkwRUSVi7RgBFS1yFCW4IYc7WecS4kVEHjiuVShA";
    if name == "connect-desktop" {
        let mut workspace = FixtureWorkspace::first_run();
        workspace.desktop_key = Some(KEY.to_owned());
        return Some(State {
            workspace,
            prepare: Some(|shell, window, cx| shell.move_item(1, window, cx)),
            ..main_state()
        });
    }
    if name == "allow-desktop" {
        let state = open(Overlay::Settings);
        state
            .workspace
            .settings_data
            .devices
            .borrow_mut()
            .requests
            .push(orbist_protocol::DesktopRequest {
                id: "sample".to_owned(),
                fingerprint: KEY.to_owned(),
                role: orbist_protocol::Role::Worker,
            });
        return Some(State {
            prepare: Some(|shell, window, cx| {
                shell.show_settings(SettingsTab::Devices, window, cx);
            }),
            ..state
        });
    }
    None
}

fn record_state(name: &str) -> State {
    let mut state = prepared(|shell, window, cx| {
        shell.show_stage(Stage::Record("ORB-26".to_owned()), window, cx);
    });
    if name == "stage-recovery" {
        state.workspace.recovery = Some(orbist_protocol::RecoveryView {
            confirmed_at: Some(1_900_000_000_000),
            behind_ms: 0,
            lag_ms: Some(12_000),
            misses: 1,
            restored_from: Some(1_899_999_940_000),
        });
    }
    state
}

fn preview_skill(shell: &mut Shell, window: &mut Window, cx: &mut Context<Shell>, german: bool) {
    orbist_trace::skip!("Prepares a static workflow preview for offscreen rendering");
    shell.show_settings(SettingsTab::Runbooks, window, cx);
    shell.run_setting(&Intent::NewSkill, window, cx);
    shell.forms.skill_name.update(cx, |input, cx| {
        input.set_value(
            if german {
                "Freigabe prüfen"
            } else {
                "Release verification"
            },
            window,
            cx,
        );
    });
    shell.forms.skill_body.update(cx, |input, cx| {
        input.set_value(
            if german {
                "1. {{input}} lesen\n2. git push origin main"
            } else {
                "1. Read {{input}}\n2. git push origin main"
            },
            window,
            cx,
        );
    });
    shell.forms.skill_sample.update(cx, |input, cx| {
        input.set_value("PR #42", window, cx);
    });
    shell.run_setting(&Intent::PreviewSkill, window, cx);
}

fn appearance_or_general_state(name: &str) -> Option<State> {
    orbist_trace::skip!("Builds theme, builder, locale and scale snapshot states");
    let (tab, prepare): (SettingsTab, Prepare) = match name {
        "settings-appearance-light" => (SettingsTab::Appearance, light),
        "settings-appearance-tokyo-night" => (SettingsTab::Appearance, |shell, window, cx| {
            shell.run_setting(&Intent::Theme(2), window, cx);
        }),
        "settings-appearance-dracula" => (SettingsTab::Appearance, |shell, window, cx| {
            shell.run_setting(&Intent::Theme(3), window, cx);
        }),
        "settings-appearance-catppuccin-mocha" => (SettingsTab::Appearance, |shell, window, cx| {
            shell.run_setting(&Intent::Theme(4), window, cx);
        }),
        "settings-appearance-builder" => {
            let mut state = open(Overlay::Settings);
            state.tab = Some(SettingsTab::Appearance);
            let dir =
                std::env::temp_dir().join(format!("orbist-snapshot-themes-{}", std::process::id()));
            let seed = crate::themes::seed_from_palette(
                "Harbor Slate",
                crate::themes::TOKYO_NIGHT_PALETTE,
            );
            drop(crate::themes::save_theme(&dir, "Harbor Slate", &seed));
            state.workspace.settings_data.set_themes_dir(dir);
            state.prepare = Some(|shell, window, cx| {
                shell.run_setting(&Intent::Theme(2), window, cx);
                shell.run_setting(
                    &Intent::OpenThemeBuilder(Some("harbor-slate".to_owned())),
                    window,
                    cx,
                );
            });
            return Some(state);
        }
        "settings-appearance-long" => {
            let mut state = open(Overlay::Settings);
            state.tab = Some(SettingsTab::Appearance);
            let mut appearance = state.workspace.settings_data.appearance();
            "Deutsch".clone_into(&mut appearance.language);
            state.workspace.settings_data.set_appearance(appearance);
            return Some(state);
        }
        "settings-appearance-150" => (SettingsTab::Appearance, |shell, window, cx| {
            shell.run_setting(&Intent::Size(150), window, cx);
        }),
        "settings-general-long" => {
            let mut state = open(Overlay::Settings);
            state.tab = Some(SettingsTab::General);
            let mut appearance = state.workspace.settings_data.appearance();
            "Deutsch".clone_into(&mut appearance.language);
            state.workspace.settings_data.set_appearance(appearance);
            return Some(state);
        }
        "settings-general-150" => (SettingsTab::General, |shell, window, cx| {
            shell.run_setting(&Intent::Size(150), window, cx);
        }),
        _ => return None,
    };
    Some(State {
        tab: Some(tab),
        prepare: Some(prepare),
        ..open(Overlay::Settings)
    })
}

#[allow(clippy::too_many_lines)]
fn settings_state(name: &str) -> Option<State> {
    orbist_trace::skip!("Builds a static settings snapshot state");
    if let Some(state) = appearance_or_general_state(name) {
        return Some(state);
    }
    if matches!(name, "settings-panels-de" | "settings-keyboard-de") {
        return Some(State {
            tab: Some(if name == "settings-panels-de" {
                SettingsTab::Panels
            } else {
                SettingsTab::Keyboard
            }),
            prepare: Some(|shell, window, cx| shell.run_setting(&Intent::Size(150), window, cx)),
            ..open(Overlay::Settings)
        });
    }
    if name == "settings-devices-invite" {
        return Some(State {
            prepare: Some(|shell, window, cx| {
                shell.show_settings(SettingsTab::Devices, window, cx);
                shell.run_setting(&Intent::InvitePhone, window, cx);
            }),
            ..open(Overlay::Settings)
        });
    }
    if matches!(
        name,
        "settings-skills-preview" | "settings-skills-long" | "settings-skills-copy"
    ) {
        let mut state = open(Overlay::Settings);
        state.prepare = Some(match name {
            "settings-skills-long" => {
                state.workspace = FixtureWorkspace::crowded();
                let mut appearance = state.workspace.settings_data.appearance();
                "Deutsch".clone_into(&mut appearance.language);
                state.workspace.settings_data.set_appearance(appearance);
                |shell, window, cx| preview_skill(shell, window, cx, true)
            }
            "settings-skills-copy" => |shell, window, cx| {
                shell.show_settings(SettingsTab::Runbooks, window, cx);
                shell.run_setting(
                    &Intent::CopyRunbook("Delivery judgment".to_owned()),
                    window,
                    cx,
                );
            },
            _ => |shell, window, cx| preview_skill(shell, window, cx, false),
        });
        return Some(state);
    }
    if name == "settings-projects-150" {
        return Some(State {
            workspace: FixtureWorkspace::every_state(),
            prepare: Some(|shell, window, cx| {
                shell.set_scale(crate::flows::Scale::Percent(150), window, cx);
                shell.show_settings(SettingsTab::ProjectPage(0), window, cx);
                shell.run_setting(&Intent::ValidateProject(0), window, cx);
            }),
            ..open(Overlay::Settings)
        });
    }
    if matches!(
        name,
        "settings-schedule-preview" | "settings-schedule-preview-long"
    ) {
        return Some(State {
            workspace: FixtureWorkspace::crowded(),
            prepare: Some(|shell, window, cx| {
                shell.show_settings(SettingsTab::AutomationRule(0), window, cx);
                shell.run_setting(&Intent::PreviewRule(0), window, cx);
            }),
            ..open(Overlay::Settings)
        });
    }
    if let Some(tab) = settings_tab(name) {
        let mut state = open(Overlay::Settings);
        state.tab = Some(tab);
        match tab {
            SettingsTab::PersonalCloud => state.workspace = FixtureWorkspace::managed(),
            SettingsTab::DeviceHealth(_) | SettingsTab::MachineSetup(_) => {
                state.workspace = FixtureWorkspace::sample();
            }
            _ => {}
        }
        if name == "settings-custom-api" {
            state.workspace = FixtureWorkspace::sample();
            state.prepare = Some(|shell, window, cx| {
                shell.show_settings(SettingsTab::Intelligence, window, cx);
                shell.run_setting(&Intent::CustomEndpoint(None), window, cx);
            });
            state.tab = None;
        }
        if name == "settings-custom-api-error" {
            state.workspace = FixtureWorkspace::sample();
            state.prepare = Some(|shell, window, cx| {
                shell.show_settings(SettingsTab::Intelligence, window, cx);
                shell.run_setting(&Intent::CustomEndpoint(None), window, cx);
                shell.run_setting(&Intent::ConnectEndpoint, window, cx);
            });
            state.tab = None;
        }
        if name == "settings-intelligence-disconnect" {
            let ws = FixtureWorkspace::sample();
            ws.set_account_running_tasks("Claude · Personal", vec!["ORB-10".to_owned()]);
            state.workspace = ws;
            state.prepare = Some(|shell, window, cx| {
                shell.show_settings(SettingsTab::Intelligence, window, cx);
                shell.run_setting(
                    &Intent::Menu("advanced-Claude · Personal".to_owned()),
                    window,
                    cx,
                );
                shell.run_setting(
                    &Intent::PromptDisconnect("Claude · Personal".to_owned()),
                    window,
                    cx,
                );
            });
            state.tab = None;
        }
        if name == "settings-intelligence-identity-changed" {
            let ws = FixtureWorkspace::sample();
            ws.set_account_identity_changed("Antigravity · Personal", true);
            state.workspace = ws;
            state.prepare = Some(|shell, window, cx| {
                shell.show_settings(SettingsTab::Intelligence, window, cx);
            });
            state.tab = None;
        }
        if name == "settings-intelligence-models" {
            let ws = FixtureWorkspace::sample();
            ws.set_account_models_general("Claude · Personal", true);
            state.workspace = ws;
            state.prepare = Some(|shell, window, cx| {
                shell.show_settings(SettingsTab::Intelligence, window, cx);
                shell.run_setting(
                    &Intent::InspectModels("Claude · Personal".to_owned()),
                    window,
                    cx,
                );
            });
            state.tab = None;
        }
        if name == "settings-usage-token-split" {
            let ws = FixtureWorkspace::sample();
            ws.push_extra_spend(crate::usage_projection::UsageSpendRow {
                key: "FM3K-131".to_owned(),
                title: "Unknown billing spend".to_owned(),
                provider: "Claude".to_owned(),
                account_id: "unknown-acct".to_owned(),
                account_label: "Unknown account".to_owned(),
                model: "Unknown model".to_owned(),
                computer: "this computer".to_owned(),
                work_id: Some("orbist".to_owned()),
                work_name: Some("orbist".to_owned()),
                tokens: 150_000,
                money_micros: None,
                cost_kind: crate::sources::CostKind::Unknown,
                billing: crate::usage_projection::BillingKind::Unknown,
                at_ms: Some(20_000_u64.saturating_mul(crate::usage_projection::DAY_MS)),
                token_parts: [75_000, 15_000, 50_000, 10_000],
                tone: crate::sources::Tone::Fine,
            });
            state.workspace = ws;
        }
        if name == "settings-usage-date-unknown" {
            let ws = FixtureWorkspace::sample();
            ws.push_extra_spend(crate::usage_projection::UsageSpendRow {
                key: "FM3K-132".to_owned(),
                title: "Undated spend".to_owned(),
                provider: "Codex".to_owned(),
                account_id: "Codex · Work".to_owned(),
                account_label: "Work".to_owned(),
                model: "gpt-5.5-codex".to_owned(),
                computer: "this computer".to_owned(),
                work_id: Some("orbist".to_owned()),
                work_name: Some("orbist".to_owned()),
                tokens: 240_000,
                money_micros: Some(800_000),
                cost_kind: crate::sources::CostKind::Estimated,
                billing: crate::usage_projection::BillingKind::Subscription,
                at_ms: None,
                token_parts: [120_000, 24_000, 80_000, 16_000],
                tone: crate::sources::Tone::Fine,
            });
            state.workspace = ws;
        }
        if name == "settings-usage-duplicate-accounts" {
            let ws = FixtureWorkspace::sample();
            ws.add_duplicate_label_account();
            state.workspace = ws;
            state.prepare = Some(|shell, window, cx| {
                shell.show_settings(SettingsTab::Usage, window, cx);
                shell.run_setting(&Intent::Menu("dropdown-Account".to_owned()), window, cx);
            });
            state.tab = None;
        }
        if name == "settings-usage-savings" {
            state.workspace = FixtureWorkspace::sample();
            state.prepare = Some(|shell, window, cx| {
                shell.show_settings(SettingsTab::Usage, window, cx);
                shell.run_setting(&Intent::SavingsSource(2), window, cx);
            });
            state.tab = None;
        }
        if name == "settings-usage-drill" {
            state.workspace = FixtureWorkspace::sample();
            state.prepare = Some(|shell, window, cx| {
                shell.show_settings(SettingsTab::Usage, window, cx);
                shell.run_setting(&Intent::UsageAccount(4), window, cx);
                shell.run_setting(&Intent::UsageTask(Some(0)), window, cx);
            });
            state.tab = None;
        }
        if name.ends_with("-long") {
            state.workspace = FixtureWorkspace::crowded();
            if matches!(tab, SettingsTab::Intelligence | SettingsTab::Usage) {
                state.prepare = Some(if tab == SettingsTab::Intelligence {
                    |shell, window, cx| {
                        crate::locale::choose("Deutsch");
                        shell.show_settings(SettingsTab::Intelligence, window, cx);
                    }
                } else {
                    |shell, window, cx| {
                        crate::locale::choose("Deutsch");
                        shell.show_settings(SettingsTab::Usage, window, cx);
                    }
                });
            }
        }
        if name.ends_with("-150") {
            state.prepare = Some(if tab == SettingsTab::Intelligence {
                |shell, window, cx| {
                    shell.run_setting(&Intent::Size(150), window, cx);
                    shell.show_settings(SettingsTab::Intelligence, window, cx);
                }
            } else {
                |shell, window, cx| {
                    shell.run_setting(&Intent::Size(150), window, cx);
                    shell.show_settings(SettingsTab::Usage, window, cx);
                }
            });
        }
        return Some(state);
    }
    None
}

fn state(name: &str) -> anyhow::Result<State> {
    orbist_trace::skip!("Selects a static snapshot fixture without network access");
    if let Some(state) = card_state(name)
        .or_else(|| desktop_state(name))
        .or_else(|| settings_state(name))
    {
        return Ok(state);
    }
    Ok(match name {
        "main-rest" => main_state(),
        "top-bar" => prepared(|shell, window, cx| {
            shell.open_toolbar(crate::ui::top_bar::Menu::Mates, window, cx);
        }),
        "update-available" => prepared(|shell, _, _| shell.preview_update()),
        "main-rest-light" => prepared(light),
        "service-notice" => State {
            workspace: FixtureWorkspace::every_state().with_service(ServiceNotice {
                text: tr!(
                    "Could not join your tailnet: {reason}. Running on this computer only.",
                    reason = "tailscale is logged out"
                )
                .to_owned(),
                retry: true,
                reconnect: false,
                pauses: Vec::new(),
            }),
            ..main_state()
        },
        "service-retry-confirm" => State {
            workspace: FixtureWorkspace::every_state().with_service(ServiceNotice {
                text: String::new(),
                retry: true,
                reconnect: false,
                pauses: vec!["payments-api".to_owned(), "release-notes".to_owned()],
            }),
            prepare: Some(|shell, _, cx| shell.retry_service(cx)),
            ..main_state()
        },
        "main-reduced-motion" => State {
            motion: Motion::Live,
            reduce_motion: true,
            ..main_state()
        },
        "search-open" => open(Overlay::Search),
        "search-refused" => State {
            workspace: FixtureWorkspace::greeting(),
            prepare: Some(|shell, window, cx| shell.search_for("stop", window, cx)),
            ..open(Overlay::Search)
        },
        "first-run" => State {
            workspace: FixtureWorkspace::first_run_reference(),
            ..main_state()
        },
        "sign-in" => State {
            workspace: FixtureWorkspace::first_run(),
            ..main_state()
        },
        "settings-general" => open(Overlay::Settings),
        "settings-keyboard" => State {
            prepare: Some(|shell, window, cx| {
                shell.show_keyboard_page(cx);
                let remapped = shell.record_key(Command::PutAside, "ctrl-shift-m", window, cx);
                debug_assert_eq!(remapped, Ok(()));
            }),
            ..open(Overlay::Settings)
        },
        "stage-board" => prepared(|shell, window, cx| shell.show_stage(Stage::Board, window, cx)),
        "stage-record" | "stage-recovery" => record_state(name),
        "stage-browser" => {
            prepared(|shell, window, cx| shell.show_stage(Stage::Browser, window, cx))
        }
        "stage-knowledge" => {
            prepared(|shell, window, cx| shell.show_stage(Stage::Knowledge, window, cx))
        }
        "stage-viewer" => cards(
            vec![cases::evidence_card()],
            Some(|shell, window, cx| shell.show_stage(Stage::Viewer(0), window, cx)),
        ),
        "greeting" => State {
            workspace: FixtureWorkspace::greeting(),
            ..main_state()
        },
        "panel-tasks" => prepared(|shell, _, cx| shell.toggle_panel(Panel::Tasks, cx)),
        "composer-placement-codex" => {
            prepared(|shell, _, cx| shell.select_cloud_provider(Some("Codex"), cx))
        }
        "composer-placement-vi" => {
            let state = prepared(|shell, _, cx| shell.select_cloud_provider(Some("Codex"), cx));
            let mut appearance = state.workspace.settings_data.appearance();
            "Tiếng Việt".clone_into(&mut appearance.language);
            state.workspace.settings_data.set_appearance(appearance);
            state
        }
        _ => bail!("unknown fixture state {name}"),
    })
}

pub fn capture(name: &str, output: &Path, width: f32, height: f32) -> anyhow::Result<()> {
    orbist_trace::skip!("Render an isolated offscreen fixture without live workspace data");
    let state = state(name)?;
    let platform = gpui_platform::current_platform(true);
    let mut cx = HeadlessAppContext::with_platform(
        platform.text_system(),
        Arc::new(Assets),
        gpui_platform::current_headless_renderer,
    );
    cx.update(|cx| {
        load_fonts(cx)?;
        ui::init(cx);
        cx.set_reduce_motion(state.reduce_motion);
        anyhow::Ok(())
    })?;
    if matches!(
        name,
        "settings-schedule-preview-long" | "settings-keyboard-de" | "settings-panels-de"
    ) {
        let sources = state.workspace.sources();
        let mut appearance = sources.appearance();
        "Deutsch".clone_into(&mut appearance.language);
        sources.set_appearance(appearance);
    }
    let window = cx.open_window(size(px(width), px(height)), |window, cx| {
        let view = cx.new(|cx| Shell::new(Rc::new(state.workspace), state.motion, window, cx));
        view.update(cx, |view, cx| {
            if let Some(overlay) = state.overlay {
                view.open_overlay(overlay, window, cx);
            } else {
                view.sync_focus(window, cx);
            }
            if let Some(prepare) = state.prepare {
                prepare(view, window, cx);
            }
            if let Some(tab) = state.tab {
                view.show_settings(tab, window, cx);
                if let Some(intent) = as_drawn(tab) {
                    view.run_setting(&intent, window, cx);
                }
            }
        });
        cx.new(|cx| Root::new(view, window, cx))
    })?;
    cx.run_until_parked();
    cx.update_window(window.into(), |_, window, cx| {
        window.activate_window();
        window.draw(cx).clear(cx);
    })?;
    cx.run_until_parked();
    let image = cx.capture_screenshot(window.into())?;
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("cannot create {}", parent.display()))?;
    }
    image
        .save(output)
        .with_context(|| format!("cannot write {}", output.display()))
}
