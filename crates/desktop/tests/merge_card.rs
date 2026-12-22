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
        .filter_map(|(label, _)| label.strip_prefix("text:").map(str::to_owned))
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
            .any(|text| text == "Merge \"Choose pairing scope\" into main?")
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
    // 1. Failed check => shows failed count & name, hold banner above actions, Merge NOT primary.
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

    // 2. Earlier revision => marked "(for an earlier revision)", Merge NOT primary.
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

    // 3. No checks reported (empty rollup) => says "No checks", Merge NOT primary.
    let empty_checks = summarize_checks("abcdef1234567890", Vec::new());
    let no_checks_release = sample_release(None, Some(empty_checks));
    let no_checks_card = render_card(&no_checks_release.card(), "Fallback", "task-pairing");
    assert_eq!(no_checks_card.primary_action(), None);
    let (_, cx_none) = open_cards(cx, vec![no_checks_card]);
    assert!(drawn_texts(cx_none).iter().any(|t| t == "No checks"));
}

#[gpui::test]
fn empty_merge_card_and_file_cap_and_review_title(cx: &mut TestAppContext) {
    // Empty card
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

    // File cap (> MAX_MERGE_FILES) shows "and N more"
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

    // Independent review card must NOT ask "Merge ...?"
    let review_row = CardView {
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

#[gpui::test]
fn merge_card_stays_within_bounds_across_variants_scales_locales_and_sizes(
    cx: &mut TestAppContext,
) {
    let variants = [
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
    ];

    for language in ["English", "Deutsch", "العربية"] {
        choose(language);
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
            for (width, height) in [(1440.0, 900.0), (1000.0, 700.0)] {
                for scale in [100_u16, 150_u16] {
                    let (shell, cx) = open_sized(cx, vec![card.clone()], width, height);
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
                    let escaping: Vec<_> =
                        common::escaping(&items, container).into_iter().collect();
                    assert!(
                        escaping.is_empty(),
                        "{language} {variant} {width}x{height} @{scale}% escaped: {escaping:?}"
                    );
                    let unlabelled_outside: Vec<_> = items
                        .iter()
                        .filter(|(label, bounds)| {
                            label.starts_with("text:")
                                && container.contains(&bounds.origin)
                                && (bounds.right() > container.right() + px(1.0)
                                    || bounds.bottom() > container.bottom() + px(1.0))
                        })
                        .map(|(label, _)| label.clone())
                        .collect();
                    assert!(
                        unlabelled_outside.is_empty(),
                        "{language} {variant} {width}x{height} @{scale}% unlabelled text outside: {unlabelled_outside:?}"
                    );
                }
            }
        }
    }
    choose("English");
}
