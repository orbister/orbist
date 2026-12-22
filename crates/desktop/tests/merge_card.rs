#![allow(clippy::expect_used, clippy::panic)]

mod common;

use std::path::{Path, PathBuf};
use std::rc::Rc;

use common::{laid_out, open_cards, open_with, press, primary_key, seen};
use gpui::{Entity, TestAppContext, VisualTestContext, px, size};
use image::{Rgba, RgbaImage};
use orbist_desktop::card::Card;
use orbist_desktop::cases;
use orbist_desktop::fixture::FixtureWorkspace;
use orbist_desktop::flows::Scale;
use orbist_desktop::live::render_card;
use orbist_desktop::locale::{choose, shown};
use orbist_desktop::merge_card::{ComparisonImages, MergeData};
use orbist_desktop::model::Workspace;
use orbist_desktop::picture_viewer::{decode_image_file, resolve_contained_path};
use orbist_desktop::session::Stage;
use orbist_desktop::ui::Shell;
use orbist_domain::{projects::ProjectId, tasks::TaskId};
use orbist_engine::execution::forge::live::{Release, Step, summarize_checks, summarize_files};
use orbist_protocol::{
    CardKind, CardView, CheckOutcome, MAX_MERGE_FILES, MergeCardView, MergeCheckView, MergeFileView,
};

fn write_solid_png(dir: &Path, name: &str, width: u32, height: u32, color: [u8; 4]) -> PathBuf {
    let path = dir.join(name);
    let image = RgbaImage::from_pixel(width, height, Rgba(color));
    image.save(&path).expect("save png");
    path
}

fn drawn_texts(cx: &mut VisualTestContext) -> Vec<String> {
    laid_out(cx)
        .into_iter()
        .map(|(label, _)| label.strip_prefix("text:").unwrap_or(&label).to_owned())
        .collect()
}

fn sample_release(
    files: Option<orbist_protocol::MergeFilesView>,
    checks: Option<orbist_protocol::MergeChecksView>,
) -> Release {
    Release {
        task: TaskId("task-pairing".to_owned()),
        project: ProjectId(1),
        mode: 0,
        head: "abcdef1234567890".to_owned(),
        base: "0123456789abcdef".to_owned(),
        target_branch: "main".to_owned(),
        task_title: "Choose pairing scope".to_owned(),
        author: "acct-author".to_owned(),
        commit_author: "Ada Lovelace <ada@example.com>".to_owned(),
        repo: "orbister/orbist".to_owned(),
        login: "datamonsterr".to_owned(),
        pr: "https://github.com/orbister/orbist/pull/42".to_owned(),
        reviewer: "acct-reviewer".to_owned(),
        review_revision: "abcdef1234567890".to_owned(),
        reviewing: String::new(),
        merged: String::new(),
        checks,
        files,
        whitespace_ok: None,
        step: Step::Merge,
        pending: false,
        approved: false,
        hold: String::new(),
        manual_merge: false,
        rigor: 1,
        version: 3,
    }
}

fn empty_release() -> Release {
    Release {
        task: TaskId("task-empty".to_owned()),
        project: ProjectId(1),
        mode: 0,
        head: String::new(),
        base: String::new(),
        target_branch: String::new(),
        task_title: String::new(),
        author: String::new(),
        commit_author: String::new(),
        repo: String::new(),
        login: String::new(),
        pr: String::new(),
        reviewer: String::new(),
        review_revision: String::new(),
        reviewing: String::new(),
        merged: String::new(),
        checks: None,
        files: None,
        whitespace_ok: None,
        step: Step::Open,
        pending: false,
        approved: false,
        hold: String::new(),
        manual_merge: false,
        rigor: 0,
        version: 1,
    }
}

fn open_sized(
    cx: &mut TestAppContext,
    cards: Vec<Card>,
    width: f32,
    height: f32,
) -> (Entity<Shell>, &mut VisualTestContext) {
    let (shell, cx) = open_cards(cx, cards);
    cx.simulate_resize(size(px(width), px(height)));
    cx.run_until_parked();
    (shell, cx)
}

#[gpui::test]
fn full_delivery_record_renders_real_facts_and_no_invented_figures(cx: &mut TestAppContext) {
    let files = summarize_files(
        "abcdef1234567890",
        vec![
            MergeFileView {
                path: "crates/a.rs".to_owned(),
                added: Some(40),
                removed: Some(5),
            },
            MergeFileView {
                path: "crates/b.rs".to_owned(),
                added: Some(10),
                removed: Some(2),
            },
            MergeFileView {
                path: "assets/icon.png".to_owned(),
                added: None,
                removed: None,
            },
        ],
    );
    let checks = summarize_checks(
        "abcdef1234567890",
        vec![
            MergeCheckView {
                name: "ci-linux".to_owned(),
                outcome: CheckOutcome::Passed,
            },
            MergeCheckView {
                name: "lint".to_owned(),
                outcome: CheckOutcome::Passed,
            },
        ],
    );
    let release = sample_release(Some(files), Some(checks));
    let row = release.card();
    assert!(
        !row.lead.contains("Checks passed"),
        "Release::card must never hard-code Checks passed"
    );
    let card = render_card(&row, "Fallback title", "task-pairing · codex");
    assert_eq!(card.title, "Merge \"Choose pairing scope\" into main?");
    assert_eq!(
        card.primary_action().map(|action| action.label.as_str()),
        Some("Merge")
    );
    let spoken = card.spoken().join("\n");
    assert!(spoken.contains("Files: 3"), "spoken={spoken}");
    assert!(spoken.contains("+50 -7 · 1 binary"), "spoken={spoken}");
    assert!(spoken.contains("Checks: 2 passed"), "spoken={spoken}");
    assert!(spoken.contains("Target: main"), "spoken={spoken}");
    assert!(
        spoken.contains("Revision: abcdef1234567890"),
        "spoken={spoken}"
    );
    assert!(
        spoken.contains("Commit author: Ada Lovelace <ada@example.com>"),
        "spoken={spoken}"
    );
    assert!(
        spoken.contains("Reviewer: acct-reviewer · abcdef1234567890"),
        "spoken={spoken}"
    );

    let (_, cx) = open_cards(cx, vec![card]);
    let texts = drawn_texts(cx);
    assert!(
        texts
            .iter()
            .any(|text| text.contains("Merge \"Choose pairing scope\" into main?")),
        "missing title in {texts:?}"
    );
    assert!(texts.iter().any(|text| text == "2 passed"));
    assert!(texts.iter().any(|text| text == "+50 -7 · 1 binary"));
    assert!(texts.iter().any(|text| text == "main"));
    let items = laid_out(cx);
    assert!(
        !items.iter().any(|(label, _)| label.contains("Risk radar")),
        "no radar may be drawn"
    );
    assert!(
        !items
            .iter()
            .any(|(label, _)| label == "Before" || label == "After"),
        "missing images must not draw before/after"
    );
}

#[gpui::test]
fn held_failed_pending_skipped_and_stale_cards_demote_merge(cx: &mut TestAppContext) {
    let failed_checks = summarize_checks(
        "abcdef1234567890",
        vec![
            MergeCheckView {
                name: "unit".to_owned(),
                outcome: CheckOutcome::Passed,
            },
            MergeCheckView {
                name: "ci-macos".to_owned(),
                outcome: CheckOutcome::Failed,
            },
            MergeCheckView {
                name: "e2e".to_owned(),
                outcome: CheckOutcome::Pending,
            },
            MergeCheckView {
                name: "docs".to_owned(),
                outcome: CheckOutcome::Skipped,
            },
        ],
    );
    let mut release = sample_release(None, Some(failed_checks));
    release.hold = "PR checks failed or cancelled".to_owned();
    let card = render_card(&release.card(), "Fallback", "task-pairing");
    assert_eq!(
        card.primary_action(),
        None,
        "held Merge must not be primary"
    );
    assert!(
        card.actions.iter().any(|a| a.label == "Check again"),
        "held Merge card must offer Check again"
    );
    assert!(
        !card.actions.iter().any(|a| a.label == "Merge"),
        "held Merge card must not offer Merge"
    );
    let (_, cx_failed) = open_cards(cx, vec![card]);
    let texts = drawn_texts(cx_failed);
    assert!(
        texts
            .iter()
            .any(|t| t.contains("Held: PR checks failed or cancelled")),
        "missing hold banner in {texts:?}"
    );
    assert!(
        texts.iter().any(|t| t.contains("Failed: ci-macos")),
        "missing failed check name in {texts:?}"
    );
    assert!(
        texts.iter().any(|t| t.contains("1 failed")),
        "missing failed count in {texts:?}"
    );
    assert!(
        texts.iter().any(|t| t.contains("1 pending")),
        "missing pending count in {texts:?}"
    );
    assert!(
        texts.iter().any(|t| t.contains("1 skipped")),
        "missing skipped count in {texts:?}"
    );

    let stale_checks = summarize_checks(
        "0000000000000000",
        vec![MergeCheckView {
            name: "unit".to_owned(),
            outcome: CheckOutcome::Passed,
        }],
    );
    let mut stale_release = sample_release(None, Some(stale_checks));
    stale_release.hold.clear();
    let stale_card = render_card(&stale_release.card(), "Fallback", "task-pairing");
    assert_eq!(
        stale_card.primary_action(),
        None,
        "stale checks must not make Merge primary"
    );
    let (_, cx_stale) = open_cards(cx, vec![stale_card]);
    assert!(
        drawn_texts(cx_stale)
            .iter()
            .any(|t| t.contains("for an earlier revision")),
        "stale check must say for an earlier revision"
    );

    let empty_checks = summarize_checks("abcdef1234567890", Vec::new());
    let no_checks_release = sample_release(None, Some(empty_checks));
    let no_checks_card = render_card(&no_checks_release.card(), "Fallback", "task-pairing");
    assert_eq!(no_checks_card.primary_action(), None);
    let (_, cx_none) = open_cards(cx, vec![no_checks_card]);
    assert!(drawn_texts(cx_none).iter().any(|t| t == "No checks"));
}

#[gpui::test]
fn empty_merge_card_and_file_cap_and_review_title(cx: &mut TestAppContext) {
    let row = empty_release().card();
    assert!(matches!(row.kind, CardKind::Merge));
    let card = render_card(&row, "Untitled change", "task-empty");
    let spoken = card.spoken().join("\n");
    for expected in [
        "Files: Not reported",
        "Lines: Not reported",
        "Checks: Not reported",
        "Target: Not reported",
        "Revision: Not reported",
        "Commit author: Not reported",
        "Reviewer: Not reported",
    ] {
        assert!(spoken.contains(expected), "missing {expected} in {spoken}");
    }
    let (_, cx_empty) = open_cards(cx, vec![card]);
    assert!(!drawn_texts(cx_empty).iter().any(|t| t.contains("into ")));

    let many_files = summarize_files(
        "rev1",
        (0..(MAX_MERGE_FILES + 4))
            .map(|i| MergeFileView {
                path: format!("src/file_{i}.rs"),
                added: Some(1),
                removed: Some(0),
            })
            .collect(),
    );
    assert_eq!(many_files.truncated, 4);
    let capped_row = CardView {
        reason_code: None,
        pool_switch: None,
        id: "delivery/capped".to_owned(),
        task: "t".to_owned(),
        kind: CardKind::Merge,
        lead: String::new(),
        update: "rev1:1:Merge".to_owned(),
        risk: None,
        command: None,
        merge: Some(MergeCardView {
            task_title: Some("Many files".to_owned()),
            revision: Some("rev1".to_owned()),
            files: Some(many_files),
            ..MergeCardView::default()
        }),
    };
    let capped_card = render_card(&capped_row, "Many files", "t");
    let (_, cx_cap) = open_cards(cx, vec![capped_card]);
    assert!(drawn_texts(cx_cap).iter().any(|t| t == "and 4 more"));

    let review_row = CardView {
        reason_code: None,
        pool_switch: None,
        id: "review/t1".to_owned(),
        task: "t1".to_owned(),
        kind: CardKind::Merge,
        lead: "Reviewer notes".to_owned(),
        update: "rev1".to_owned(),
        risk: None,
        command: None,
        merge: Some(MergeCardView {
            task_title: Some("Pairing scope".to_owned()),
            review_revision: Some("1".to_owned()),
            ..MergeCardView::default()
        }),
    };
    let review_card = render_card(&review_row, "Pairing scope", "t1");
    assert!(
        !review_card.title.starts_with("Merge"),
        "review card must not ask Merge ...?, got {:?}",
        review_card.title
    );
    assert!(review_card.title.contains("Independent review"));
    assert_eq!(
        review_card.primary_action().map(|a| a.label.as_str()),
        Some("Acknowledge")
    );
}

#[gpui::test]
fn comparison_renders_only_with_two_valid_images(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("tempdir");
    let before = write_solid_png(dir.path(), "before.png", 32, 24, [20, 40, 200, 255]);
    let after = write_solid_png(dir.path(), "after.png", 32, 24, [20, 180, 60, 255]);
    let corrupt = dir.path().join("corrupt.png");
    std::fs::write(&corrupt, b"not a valid png").expect("write corrupt");

    let mut bad = cases::merge();
    bad.merge.as_mut().expect("merge").comparison = Some(ComparisonImages {
        before: before.clone(),
        after: corrupt,
    });
    let (_, cx_bad) = open_cards(cx, vec![bad]);
    assert!(!seen(cx_bad, "Before"));
    assert!(!seen(cx_bad, "After"));

    let mut good = cases::merge();
    good.merge.as_mut().expect("merge").comparison = Some(ComparisonImages { before, after });
    let (_, cx_good) = open_cards(cx, vec![good]);
    assert!(seen(cx_good, "Before"));
    assert!(seen(cx_good, "After"));
}

#[test]
fn card_figures_require_card_values_and_no_radar_remains() {
    let figures = include_str!("../src/ui/figures.rs");
    let stages = include_str!("../src/ui/stages.rs");
    let cards = include_str!("../src/ui/cards.rs");
    let engine_live = include_str!("../../engine/src/execution/forge/live.rs");
    assert!(
        !figures.contains("pub fn radar"),
        "radar code must stay removed until live data produces it"
    );
    assert!(
        !figures.contains("[1.0, 0.8, 0.9, 0.55, 0.45]"),
        "hardcoded radar weights must stay removed"
    );
    assert!(
        figures.contains("pub fn before_after(images: &ComparisonImages)"),
        "before_after must require real ComparisonImages"
    );
    assert!(
        !stages.contains("wire_window"),
        "stages.rs must not draw fake wire_window checks for PNGs"
    );
    assert!(
        !cards.contains("figures::radar"),
        "cards.rs must not reference radar"
    );
    assert!(
        !cards.contains("figures::before_after()"),
        "cards.rs must not call before_after() without real images"
    );
    assert!(
        !engine_live.contains("Checks passed"),
        "Release::card must not hard-code Checks passed"
    );
}

#[cfg(unix)]
#[test]
fn artifact_path_refuses_symlink_escape() {
    let root = tempfile::tempdir().expect("root");
    let outside = tempfile::tempdir().expect("outside");
    let secret = write_solid_png(outside.path(), "outside.png", 4, 4, [10, 20, 30, 255]);
    let inside = write_solid_png(root.path(), "inside.png", 4, 4, [40, 50, 60, 255]);
    std::os::unix::fs::symlink(&secret, root.path().join("escape.png")).expect("symlink");

    assert!(resolve_contained_path(root.path(), "inside.png").is_some());
    assert!(resolve_contained_path(root.path(), "escape.png").is_none());
    assert!(resolve_contained_path(root.path(), "../outside/outside.png").is_none());
    assert_eq!(
        resolve_contained_path(root.path(), "inside.png"),
        Some(std::fs::canonicalize(inside).expect("canon"))
    );
}

#[test]
fn image_decoder_caches_by_path_and_mtime() {
    let dir = tempfile::tempdir().expect("dir");
    let png = write_solid_png(dir.path(), "cached.png", 8, 8, [100, 120, 140, 255]);
    let first = decode_image_file(&png).expect("decode first");
    let second = decode_image_file(&png).expect("decode cached");
    assert_eq!(
        first.render.id, second.render.id,
        "unchanged file must reuse cached RenderImage"
    );
}

struct SeededArtifactWorkspace {
    inner: FixtureWorkspace,
    dir: PathBuf,
}

impl Workspace for SeededArtifactWorkspace {
    fn first_mates(&self) -> &[orbist_desktop::model::FirstMate] {
        self.inner.first_mates()
    }
    fn quotas(&self) -> &[orbist_desktop::model::Quota] {
        self.inner.quotas()
    }
    fn computer(&self) -> &str {
        self.inner.computer()
    }
    fn needs_first_run(&self) -> bool {
        self.inner.needs_first_run()
    }
    fn artifact_path(&self, _mate: &str, name: &str) -> Option<PathBuf> {
        resolve_contained_path(&self.dir, name)
    }
    fn sources(&self) -> &dyn orbist_desktop::sources::SettingsSources {
        self.inner.sources()
    }
    fn deck(&self, id: &str) -> Vec<Card> {
        self.inner.deck(id)
    }
}

#[gpui::test]
fn viewer_decodes_seeded_png_and_falls_back_for_corrupt_file(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("tempdir");
    let png = write_solid_png(dir.path(), "real.png", 16, 12, [220, 60, 40, 255]);
    let decoded = decode_image_file(&png).expect("decode valid png");
    assert_eq!((decoded.width, decoded.height), (16, 12));
    let bytes = decoded.render.as_bytes(0).expect("frame bytes");
    assert_eq!(&bytes[..4], &[40, 60, 220, 255]);

    let corrupt = dir.path().join("broken.png");
    std::fs::write(&corrupt, b"corrupt png bytes").expect("write corrupt");
    assert!(decode_image_file(&corrupt).is_err());

    let card = Card::new("ev", orbist_desktop::card::Chip::Note, "Evidence", "t-1")
        .evidence(&["real.png", "broken.png"]);
    let ws = Rc::new(SeededArtifactWorkspace {
        inner: FixtureWorkspace::with_cards(vec![card]),
        dir: dir.path().to_path_buf(),
    });
    let (shell, cx) = open_with(cx, ws);
    press(cx, &primary_key("j"));
    cx.update(|window, cx| {
        shell.update(cx, |shell, cx| {
            shell.show_stage(Stage::Viewer(0), window, cx);
        });
    });
    cx.run_until_parked();
    assert!(!seen(cx, "Signing material untouched"));
    assert!(!seen(cx, "Preview not available"));
    assert!(seen(cx, "16 × 12"));

    common::click(cx, "Fit, 0");
    shell.read_with(cx, |shell, _| assert_eq!(shell.zoom(), 0));
    common::click(cx, "Actual size, 1");
    shell.read_with(cx, |shell, _| assert_eq!(shell.zoom(), 100));

    cx.update(|window, cx| {
        shell.update(cx, |shell, cx| {
            shell.show_stage(Stage::Viewer(1), window, cx);
        });
    });
    cx.run_until_parked();
    assert!(seen(cx, "Preview not available"));
    assert!(seen(cx, "Open file"));
    assert!(!seen(cx, "Signing material untouched"));
}

fn bounds_variants() -> Vec<(&'static str, MergeData)> {
    vec![
        ("empty", MergeData::default()),
        (
            "long-fields",
            MergeData {
                task_title: Some(
                    "Refactor coordinator lease renewal and reconciliation across every remote peer"
                        .to_owned(),
                ),
                target_branch: Some("release/2026-12-very-long-integration-branch".to_owned()),
                revision: Some("0123456789abcdef0123456789abcdef01234567".to_owned()),
                commit_author: Some(
                    "Alexandra Bartholomew-Smith <alexandra.bartholomew@example.org>".to_owned(),
                ),
                pr: Some("https://github.com/orbister/orbist/pull/12345".to_owned()),
                reviewer: Some(
                    "independent-reviewer-account-with-a-very-long-identifier".to_owned(),
                ),
                review_revision: Some("0123456789abcdef0123456789abcdef01234567".to_owned()),
                hold: Some("PR checks failed or cancelled while waiting for verification".to_owned()),
                local_merge: false,
                whitespace_ok: None,
                manual_merge: false,
                checks: Some(summarize_checks(
                    "0123456789abcdef0123456789abcdef01234567",
                    vec![
                        MergeCheckView {
                            name: "very-long-ci-check-name-linux-app-tests".to_owned(),
                            outcome: CheckOutcome::Failed,
                        },
                        MergeCheckView {
                            name: "pending-ios-simulator-suite".to_owned(),
                            outcome: CheckOutcome::Pending,
                        },
                    ],
                )),
                files: Some(summarize_files(
                    "0123456789abcdef0123456789abcdef01234567",
                    vec![MergeFileView {
                        path: "crates/desktop/src/very/deeply/nested/module/merge_card_presentation.rs"
                            .to_owned(),
                        added: Some(120),
                        removed: Some(45),
                    }],
                )),
                is_review: false,
                comparison: None,
            },
        ),
    ]
}

#[gpui::test]
fn merge_card_stays_within_bounds_across_variants_scales_locales_and_sizes(
    cx: &mut TestAppContext,
) {
    let variants = bounds_variants();

    for language in ["English", "Deutsch", "العربية"] {
        choose(language);
        for (width, height) in [(1440.0, 900.0), (1000.0, 700.0)] {
            for scale in [100_u16, 150_u16] {
                let (bg_shell, bg_cx) = open_sized(cx, Vec::new(), width, height);
                bg_cx.update(|window, cx| {
                    bg_shell.update(cx, |shell, cx| {
                        shell.set_scale(Scale::Percent(scale), window, cx);
                    });
                });
                bg_cx.run_until_parked();
                let counter = shown("{a0} cards").replace("{a0}", "1");
                let bg_labels: std::collections::HashSet<String> = laid_out(bg_cx)
                    .into_iter()
                    .filter(|(label, _)| {
                        !label.starts_with("Cards,")
                            && !label.starts_with("card-")
                            && !label.contains("view")
                    })
                    .map(|(label, _)| label)
                    .chain([counter])
                    .collect();

                for (variant, merge) in &variants {
                    let title = merge.title_for("Fallback");
                    let facts = merge.stats_facts();
                    let rows = merge.file_rows();
                    let mut card = Card::new(
                        "merge-bounds",
                        orbist_desktop::card::Chip::Merge,
                        &title,
                        "t1",
                    )
                    .facts(facts)
                    .merge_data(merge.clone());
                    if !rows.is_empty() {
                        card = card.rows("What changed", rows);
                    }
                    let (shell, cx) = open_sized(cx, vec![card], width, height);
                    cx.update(|window, cx| {
                        shell.update(cx, |shell, cx| {
                            shell.set_scale(Scale::Percent(scale), window, cx);
                        });
                    });
                    cx.run_until_parked();
                    let items = laid_out(cx);
                    let container = items
                        .iter()
                        .find(|(label, _)| label == shown("Cards, stack view"))
                        .or_else(|| items.iter().find(|(label, _)| label.starts_with("Cards,")))
                        .map(|(_, bounds)| *bounds)
                        .expect("card dialog bounds");
                    let escaping: Vec<_> = items
                        .iter()
                        .filter(|(label, bounds)| {
                            !bg_labels.contains(label)
                                && !label.starts_with("card-")
                                && label != "settings-column"
                                && !label.starts_with("Cards,")
                                && bounds.size.width > px(0.0)
                                && bounds.size.height > px(0.0)
                                && container.contains(&bounds.origin)
                                && (bounds.left() < container.left() - px(1.0)
                                    || bounds.right() > container.right() + px(1.0))
                        })
                        .map(|(label, bounds)| {
                            format!(
                                "{label} bounds=({:?},{:?})-({:?},{:?}) container=({:?},{:?})-({:?},{:?})",
                                bounds.left(),
                                bounds.top(),
                                bounds.right(),
                                bounds.bottom(),
                                container.left(),
                                container.top(),
                                container.right(),
                                container.bottom()
                            )
                        })
                        .collect();
                    assert!(
                        escaping.is_empty(),
                        "{language} {variant} {width}x{height} @{scale}% escaped: {escaping:?}"
                    );
                }
            }
        }
    }
    choose("English");
}

#[gpui::test]
fn local_merge_and_manual_merge_and_partial_files_render_accurately(cx: &mut TestAppContext) {
    let mut local = sample_release(None, None);
    local.mode = 1;
    local.whitespace_ok = Some(true);
    local.manual_merge = true;
    local.step = Step::Merge;
    let card = render_card(&local.card(), "Local task", "task-local");
    assert_eq!(
        card.primary_action().map(|a| a.label.as_str()),
        Some("Merge")
    );
    let spoken = card.spoken().join("\n");
    assert!(
        spoken.contains("Whitespace check passed"),
        "spoken={spoken}"
    );
    assert!(!spoken.contains("Checks:"), "spoken={spoken}");
    assert!(
        spoken.contains("Manual review before merge"),
        "spoken={spoken}"
    );
    let (_, vcx) = open_cards(cx, vec![card]);
    let texts = drawn_texts(vcx);
    assert!(
        texts.iter().any(|t| t == "Whitespace check passed"),
        "texts={texts:?}"
    );
    assert!(
        texts
            .iter()
            .any(|t| t.contains("Manual review before merge")),
        "texts={texts:?}"
    );
    assert!(texts.iter().any(|t| t == "Details"), "texts={texts:?}");
    assert!(!texts.iter().any(|t| t == "Why"));
    assert!(!texts.iter().any(|t| t.contains("Checks passed")));

    let mut ws_failed = local.clone();
    ws_failed.whitespace_ok = Some(false);
    assert_eq!(
        render_card(&ws_failed.card(), "Local task", "task-local").primary_action(),
        None
    );
    let mut ws_missing = local;
    ws_missing.whitespace_ok = None;
    assert_eq!(
        render_card(&ws_missing.card(), "Local task", "task-local").primary_action(),
        None
    );

    let hundred: Vec<_> = (0..100)
        .map(|i| MergeFileView {
            path: format!("src/p{i}.rs"),
            added: Some(1),
            removed: Some(0),
        })
        .collect();
    let partial_files = orbist_engine::execution::forge::live::summarize_files_with_total(
        "abcdef1234567890",
        hundred,
        Some(150),
    );
    assert!(partial_files.partial);
    let partial_release = sample_release(Some(partial_files), None);
    let partial_card = render_card(&partial_release.card(), "Partial PR", "task-partial");
    let (_, vcx_partial) = open_cards(cx, vec![partial_card]);
    let partial_texts = drawn_texts(vcx_partial);
    assert!(
        partial_texts.iter().any(|t| t == "150"),
        "expected changedFiles=150 in {partial_texts:?}"
    );
    assert!(
        partial_texts.iter().any(|t| t.contains("(partial)")),
        "expected partial line marker in {partial_texts:?}"
    );
    assert!(
        partial_texts
            .iter()
            .any(|t| t == "and 130 more (partial list)"),
        "expected partial list marker in {partial_texts:?}"
    );
}

#[test]
fn open_file_only_opens_verified_media_and_reveals_everything_else() {
    use orbist_desktop::picture_viewer::{OpenKind, classify_open_kind, open_command_spec};

    let dir = tempfile::tempdir().expect("tempdir");
    let valid_png = write_solid_png(dir.path(), "shot.png", 4, 4, [1, 2, 3, 255]);
    assert_eq!(classify_open_kind(&valid_png), OpenKind::OpenFile);

    let valid_pdf = dir.path().join("report.pdf");
    std::fs::write(&valid_pdf, b"%PDF-1.7\n%test\n").expect("pdf");
    assert_eq!(classify_open_kind(&valid_pdf), OpenKind::OpenFile);

    let valid_jpg = dir.path().join("photo.JPG");
    std::fs::write(&valid_jpg, [0xFF, 0xD8, 0xFF, 0xE0, 0, 16]).expect("jpg");
    assert_eq!(classify_open_kind(&valid_jpg), OpenKind::OpenFile);

    let valid_gif = dir.path().join("anim.gif");
    std::fs::write(&valid_gif, b"GIF89a\x01\x00\x01\x00").expect("gif");
    assert_eq!(classify_open_kind(&valid_gif), OpenKind::OpenFile);

    let valid_webp = dir.path().join("pic.webp");
    std::fs::write(&valid_webp, b"RIFF\x00\x00\x00\x00WEBPVP8 ").expect("webp");
    assert_eq!(classify_open_kind(&valid_webp), OpenKind::OpenFile);

    let fake_png = dir.path().join("script.png");
    std::fs::write(&fake_png, b"#!/bin/sh\necho pwned\n").expect("fake png");
    assert_eq!(classify_open_kind(&fake_png), OpenKind::RevealInFolder);

    let fake_pdf = dir.path().join("doc.pdf");
    std::fs::write(&fake_pdf, b"<script>alert(1)</script>").expect("fake pdf");
    assert_eq!(classify_open_kind(&fake_pdf), OpenKind::RevealInFolder);

    let png_named_sh = dir.path().join("evil.sh");
    std::fs::copy(&valid_png, &png_named_sh).expect("copy");
    assert_eq!(classify_open_kind(&png_named_sh), OpenKind::RevealInFolder);

    let svg = dir.path().join("icon.svg");
    std::fs::write(&svg, b"<svg onload='alert(1)'></svg>").expect("svg");
    assert_eq!(classify_open_kind(&svg), OpenKind::RevealInFolder);

    let html = dir.path().join("index.html");
    std::fs::write(&html, b"<html><body>hi</body></html>").expect("html");
    assert_eq!(classify_open_kind(&html), OpenKind::RevealInFolder);

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let exec_png = write_solid_png(dir.path(), "exec.png", 4, 4, [1, 2, 3, 255]);
        std::fs::set_permissions(&exec_png, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        assert_eq!(classify_open_kind(&exec_png), OpenKind::RevealInFolder);
    }

    let (program, args) = open_command_spec(&fake_png, OpenKind::RevealInFolder);
    #[cfg(target_os = "macos")]
    {
        assert_eq!(program, "open");
        assert_eq!(args.first().and_then(|s| s.to_str()), Some("-R"));
    }
    #[cfg(target_os = "windows")]
    {
        assert_eq!(program, "explorer");
        assert!(args[0].to_string_lossy().starts_with("/select,"));
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        assert!(program == "gdbus" || program == "xdg-open");
        if program == "gdbus" {
            assert!(
                args.iter()
                    .any(|a| a.to_string_lossy().contains("ShowItems"))
            );
        }
    }
}

#[test]
fn image_decoder_checks_dimensions_and_limits_before_decoding() {
    use orbist_desktop::picture_viewer::{MAX_IMAGE_EDGE, validate_dimensions};

    assert!(validate_dimensions(0, 10).is_err());
    assert!(validate_dimensions(10, 0).is_err());
    assert!(validate_dimensions(MAX_IMAGE_EDGE + 1, 10).is_err());
    assert!(validate_dimensions(10, MAX_IMAGE_EDGE + 1).is_err());
    assert!(validate_dimensions(8_000, 8_000).is_err());
    assert!(validate_dimensions(1024, 768).is_ok());

    let crc32 = |data: &[u8]| -> u32 {
        let mut crc = 0xFFFF_FFFF_u32;
        for &byte in data {
            crc ^= u32::from(byte);
            for _ in 0..8 {
                crc = if crc & 1 != 0 {
                    (crc >> 1) ^ 0xEDB8_8320
                } else {
                    crc >> 1
                };
            }
        }
        !crc
    };
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(b"IHDR");
    ihdr.extend_from_slice(&20_000_u32.to_be_bytes());
    ihdr.extend_from_slice(&20_000_u32.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    let mut bomb = Vec::from(&b"\x89PNG\r\n\x1a\n"[..]);
    bomb.extend_from_slice(&13_u32.to_be_bytes());
    bomb.extend_from_slice(&ihdr);
    bomb.extend_from_slice(&crc32(&ihdr).to_be_bytes());
    bomb.extend_from_slice(&0_u32.to_be_bytes());
    bomb.extend_from_slice(b"IEND");
    bomb.extend_from_slice(&crc32(b"IEND").to_be_bytes());

    let dir = tempfile::tempdir().expect("tempdir");
    let bomb_path = dir.path().join("bomb.png");
    std::fs::write(&bomb_path, &bomb).expect("write bomb");
    let Err(err) = decode_image_file(&bomb_path) else {
        panic!("oversized PNG must be rejected");
    };
    assert!(
        err.to_ascii_lowercase().contains("limit")
            || err.to_ascii_lowercase().contains("dimension")
            || err.to_ascii_lowercase().contains("bounds"),
        "expected dimension/limit error, got {err:?}"
    );
}

#[test]
fn risk_radar_key_removed_from_all_twelve_locales() {
    let locales_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("locales");
    let mut checked = 0;
    for entry in std::fs::read_dir(&locales_dir).expect("read locales") {
        let path = entry.expect("entry").path();
        if path.extension().and_then(|e| e.to_str()) == Some("yml") {
            let content = std::fs::read_to_string(&path).expect("read yml");
            assert!(
                !content.contains("Risk radar: {risk} risk"),
                "unused Risk radar key still present in {}",
                path.display()
            );
            checked += 1;
        }
    }
    assert_eq!(checked, 12);
}
