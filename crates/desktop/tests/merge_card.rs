mod common;

use std::path::{Path, PathBuf};
use std::rc::Rc;

use common::{laid_out, open_cards, open_with, press, primary_key, seen};
use gpui::{Bounds, Entity, Size, TestAppContext, VisualTestContext, WindowBounds, WindowOptions, point, px, size};
use image::{Rgba, RgbaImage};
use orbist_desktop::card::Card;
use orbist_desktop::cases;
use orbist_desktop::fixture::FixtureWorkspace;
use orbist_desktop::flows::Scale;
use orbist_desktop::live::render_card;
use orbist_desktop::locale::{choose, shown};
use orbist_desktop::merge_card::{ComparisonImages, RiskProfile};
use orbist_desktop::model::Workspace;
use orbist_desktop::picture_viewer::decode_image_file;
use orbist_desktop::session::Stage;
use orbist_desktop::ui::{self, Motion, Shell};
use orbist_domain::{projects::ProjectId, tasks::TaskId};
use orbist_engine::execution::forge::live::{Release, Step};
use orbist_protocol::{CardKind, CardView, MergeCardView, MergeFileView};

fn write_solid_png(dir: &Path, name: &str, width: u32, height: u32, color: [u8; 4]) -> PathBuf {
    let path = dir.join(name);
    let image = RgbaImage::from_pixel(width, height, Rgba(color));
    image.save(&path).expect("save png");
    path
}

fn sample_release(files: Option<Vec<MergeFileView>>, checks: Option<(u32, u32)>) -> Release {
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
        checks_passed: checks.map(|(passed, _)| passed),
        checks_total: checks.map(|(_, total)| total),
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
        checks_passed: None,
        checks_total: None,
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
    cx.update(ui::init);
    let workspace: Rc<dyn Workspace> = Rc::new(FixtureWorkspace::with_cards(cards));
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            point(px(0.0), px(0.0)),
            size(px(width), px(height)),
        ))),
        ..WindowOptions::default()
    };
    let (shell, cx) = cx
        .add_window_with_options(options, |window, cx| {
            Shell::new(workspace, Motion::Frozen(0.0), window, cx)
        })
        .expect("open sized window");
    let handle = shell;
    let cx = cx;
    handle.update(cx, |shell, cx| shell.open_cards(cx));
    cx.run_until_parked();
    (handle, cx)
}

#[gpui::test]
fn full_delivery_record_renders_real_facts_and_no_invented_figures(cx: &mut TestAppContext) {
    let release = sample_release(
        Some(vec![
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
        ]),
        Some((11, 12)),
    );
    let row = release.card();
    let card = render_card(&row, "Fallback title", "task-pairing · codex");
    assert_eq!(card.title, "Merge \"Choose pairing scope\" into main?");
    let spoken = card.spoken().join("\n");
    assert!(spoken.contains("Files: 2"), "spoken={spoken}");
    assert!(spoken.contains("Lines: +50 -7"), "spoken={spoken}");
    assert!(spoken.contains("Checks: 11 / 12"), "spoken={spoken}");
    assert!(spoken.contains("Target: main"), "spoken={spoken}");
    assert!(spoken.contains("Revision: abcdef1234567890"), "spoken={spoken}");
    assert!(
        spoken.contains("Commit author: Ada Lovelace <ada@example.com>"),
        "spoken={spoken}"
    );
    assert!(
        spoken.contains("Reviewer: acct-reviewer · abcdef1234567890"),
        "spoken={spoken}"
    );

    let (_, cx) = open_cards(cx, vec![card]);
    let items = laid_out(cx);
    assert!(seen(cx, "Merge \"Choose pairing scope\" into main?"));
    assert!(seen(cx, "Files: 2"));
    assert!(seen(cx, "Lines: +50 -7"));
    assert!(seen(cx, "Checks: 11 / 12"));
    assert!(seen(cx, "Target: main"));
    assert!(
        !items.iter().any(|(label, _)| label.contains("Risk radar")),
        "missing risk must not draw a radar"
    );
    assert!(
        !items.iter().any(|(label, _)| label == "Before" || label == "After"),
        "missing images must not draw before/after"
    );
}

#[gpui::test]
fn partial_delivery_record_marks_missing_fields_not_reported(cx: &mut TestAppContext) {
    let mut release = sample_release(
        Some(vec![MergeFileView {
            path: "src/lib.rs".to_owned(),
            added: Some(7),
            removed: Some(1),
        }]),
        None,
    );
    release.target_branch.clear();
    release.reviewer.clear();
    release.review_revision.clear();
    release.pr.clear();
    let card = render_card(&release.card(), "Fallback", "task-pairing");
    assert_eq!(card.title, "Merge \"Choose pairing scope\"?");
    let spoken = card.spoken().join("\n");
    assert!(spoken.contains("Files: 1"), "spoken={spoken}");
    assert!(spoken.contains("Lines: +7 -1"), "spoken={spoken}");
    assert!(spoken.contains("Checks: Not reported"), "spoken={spoken}");
    assert!(spoken.contains("Target: Not reported"), "spoken={spoken}");
    assert!(spoken.contains("Reviewer: Not reported"), "spoken={spoken}");

    let (_, cx) = open_cards(cx, vec![card]);
    assert!(seen(cx, "Checks: Not reported"));
    assert!(seen(cx, "Target: Not reported"));
    assert!(seen(cx, "Reviewer: Not reported"));
    assert!(!seen(cx, "Risk radar"));
}

#[gpui::test]
fn empty_merge_card_shows_not_reported_everywhere_and_no_figures(cx: &mut TestAppContext) {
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

    let (_, cx) = open_cards(cx, vec![card]);
    let items = laid_out(cx);
    assert!(seen(cx, "Files: Not reported"));
    assert!(seen(cx, "Lines: Not reported"));
    assert!(seen(cx, "Checks: Not reported"));
    assert!(seen(cx, "Target: Not reported"));
    assert!(!items.iter().any(|(label, _)| label.contains("Risk radar")));
    assert!(!items.iter().any(|(label, _)| label == "Before" || label == "After"));

    let bare = CardView {
        id: "merge/none".to_owned(),
        task: "t".to_owned(),
        kind: CardKind::Merge,
        lead: "Ready".to_owned(),
        update: "u".to_owned(),
        risk: None,
        command: None,
        merge: Some(MergeCardView::default()),
    };
    let rendered = render_card(&bare, "Bare", "t");
    assert!(rendered.spoken().join("\n").contains("Not reported"));
}

#[gpui::test]
fn radar_renders_only_when_every_axis_is_reported(cx: &mut TestAppContext) {
    assert!(RiskProfile::validated("Codex", [Some(0.2), Some(0.4), None, Some(0.6), Some(0.8)]).is_none());
    assert!(RiskProfile::validated("", [Some(0.2); 5]).is_none());
    assert!(RiskProfile::validated("Codex", [Some(1.2), Some(0.2), Some(0.2), Some(0.2), Some(0.2)]).is_none());
    assert!(RiskProfile::validated("Codex", [Some(f32::NAN), Some(0.2), Some(0.2), Some(0.2), Some(0.2)]).is_none());

    let mut card = cases::merge();
    let merge = card.merge.as_mut().expect("fixture merge data");
    merge.risk = RiskProfile::validated("Codex", [Some(0.2), Some(0.4), Some(0.3), Some(0.7), Some(0.1)]);
    assert!(merge.risk.is_some());

    let (_, cx) = open_cards(cx, vec![card]);
    let items = laid_out(cx);
    assert!(
        items
            .iter()
            .any(|(label, _)| label.contains("Reported by Codex")),
        "expected radar labelled Reported by Codex; got {:?}",
        items.iter().map(|(l, _)| l).collect::<Vec<_>>()
    );
}

#[gpui::test]
fn comparison_renders_only_with_two_valid_images(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("tempdir");
    let before = write_solid_png(dir.path(), "before.png", 32, 24, [20, 40, 200, 255]);
    let after = write_solid_png(dir.path(), "after.png", 32, 24, [20, 180, 60, 255]);
    let corrupt = dir.path().join("corrupt.png");
    std::fs::write(&corrupt, b"not a valid png").expect("write corrupt");

    // Corrupt second image => omitted
    let mut bad = cases::merge();
    bad.merge.as_mut().expect("merge").comparison = Some(ComparisonImages {
        before: before.clone(),
        after: corrupt,
    });
    let (_, cx_bad) = open_cards(cx, vec![bad]);
    assert!(!seen(cx_bad, "Before"));
    assert!(!seen(cx_bad, "After"));

    // Valid pair => rendered
    let mut good = cases::merge();
    good.merge.as_mut().expect("merge").comparison = Some(ComparisonImages { before, after });
    let (_, cx_good) = open_cards(cx, vec![good]);
    assert!(seen(cx_good, "Before"));
    assert!(seen(cx_good, "After"));
}

#[test]
fn card_figures_require_card_values_source_guard() {
    let figures = include_str!("../src/ui/figures.rs");
    let stages = include_str!("../src/ui/stages.rs");
    let cards = include_str!("../src/ui/cards.rs");
    assert!(
        figures.contains("pub fn radar(profile: &RiskProfile)"),
        "radar must require a validated RiskProfile"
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
        !cards.contains("figures::radar(card)"),
        "cards.rs must not call radar unconditionally on Chip::Merge"
    );
    assert!(
        !cards.contains("figures::before_after()"),
        "cards.rs must not call before_after() without real images"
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
    fn computer(&self) -> &'static str {
        self.inner.computer()
    }
    fn cards(&self, mate: &str) -> Vec<Card> {
        self.inner.cards(mate)
    }
    fn artifact_path(&self, _mate: &str, name: &str) -> Option<PathBuf> {
        let candidate = self.dir.join(name);
        candidate.is_file().then_some(candidate)
    }
    fn sources(&self) -> &dyn orbist_desktop::sources::Sources {
        self.inner.sources()
    }
}

#[gpui::test]
fn viewer_decodes_seeded_png_and_falls_back_for_corrupt_file(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("tempdir");
    let png = write_solid_png(dir.path(), "real.png", 16, 12, [220, 60, 40, 255]);
    let decoded = decode_image_file(&png).expect("decode valid png");
    assert_eq!((decoded.width, decoded.height), (16, 12));
    // GPUI RenderImage stores BGRA; red=220 should be at byte offset 2, blue=40 at offset 0.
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
    shell.update(cx, |shell, cx| {
        shell.show_stage(Stage::Viewer(0), cx.window_mut(), cx);
    });
    cx.run_until_parked();
    assert!(!seen(cx, "Signing material untouched"));
    assert!(!seen(cx, "Preview not available"));
    assert!(seen(cx, "16 × 12"));

    // Fit and Actual size must set distinct zoom modes.
    common::click(cx, &format!("Fit, 0"));
    shell.read_with(cx, |shell, _| assert_eq!(shell.zoom(), 0));
    common::click(cx, &format!("Actual size, 1"));
    shell.read_with(cx, |shell, _| assert_eq!(shell.zoom(), 100));

    // Switch to corrupt file => explicit fallback with Open file.
    shell.update(cx, |shell, cx| {
        shell.show_stage(Stage::Viewer(1), cx.window_mut(), cx);
    });
    cx.run_until_parked();
    assert!(seen(cx, "Preview not available"));
    assert!(seen(cx, "Open file"));
    assert!(!seen(cx, "Signing material untouched"));
}

#[gpui::test]
fn merge_card_stays_within_bounds_across_scales_locales_and_sizes(cx: &mut TestAppContext) {
    let original = orbist_desktop::locale::current();
    for language in ["English", "Deutsch", "العربية"] {
        choose(language);
        for (width, height) in [(1440.0, 900.0), (1000.0, 700.0)] {
            for scale in [100_u16, 150_u16] {
                let mut card = cases::merge();
                card.merge.as_mut().expect("merge").risk = RiskProfile::validated(
                    "Codex",
                    [Some(0.2), Some(0.5), Some(0.3), Some(0.8), Some(0.1)],
                );
                let (shell, cx) = open_sized(cx, vec![card], width, height);
                shell.update(cx, |shell, cx| {
                    shell.set_scale(Scale::Percent(scale), cx.window_mut(), cx);
                });
                cx.run_until_parked();
                let items = laid_out(cx);
                let container = items
                    .iter()
                    .find(|(label, _)| label == shown("Cards, stack view"))
                    .or_else(|| items.iter().find(|(label, _)| label.starts_with("Cards,")))
                    .map(|(_, bounds)| *bounds)
                    .expect("card dialog bounds");
                let escaping = common::escaping(&items, container);
                assert!(
                    escaping.is_empty(),
                    "{language} {width}x{height} @{scale}% escaped: {escaping:?}"
                );
            }
        }
    }
    choose(original);
}
