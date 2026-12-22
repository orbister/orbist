use std::fs;
use std::path::Path;

const CHANNEL_SLACK: u8 = 24;

#[derive(Debug, PartialEq)]
enum Change {
    Same,
    New,
    Resized,
    Pixels(f64),
}

fn load(path: &Path) -> Result<image::RgbaImage, String> {
    image::open(path)
        .map(|image| image.to_rgba8())
        .map_err(|error| format!("{}: {error}", path.display()))
}

fn differing(main: &image::RgbaImage, branch: &image::RgbaImage) -> Change {
    if main.dimensions() != branch.dimensions() {
        return Change::Resized;
    }
    let changed = main
        .pixels()
        .zip(branch.pixels())
        .filter(|(one, other)| {
            one.0
                .iter()
                .zip(other.0)
                .any(|(one, other)| one.abs_diff(other) > CHANNEL_SLACK)
        })
        .count();
    if changed == 0 {
        return Change::Same;
    }
    let total = f64::from(main.width()) * f64::from(main.height());
    Change::Pixels(f64::from(u32::try_from(changed).unwrap_or(u32::MAX)) / total * 100.0)
}

fn change(main: &Path, branch: &Path) -> Result<Change, String> {
    if !main.is_file() {
        return Ok(Change::New);
    }
    let read = |path: &Path| fs::read(path).map_err(|error| format!("{}: {error}", path.display()));
    if read(main)? == read(branch)? {
        return Ok(Change::Same);
    }
    Ok(differing(&load(main)?, &load(branch)?))
}

fn report(changes: &[(String, Change)], reviewed: &[String]) -> String {
    let different: Vec<_> = changes
        .iter()
        .filter(|(_, change)| *change != Change::Same)
        .collect();
    let mut text = format!(
        "### Interface states changed since main\n\n{} of {} states look different.\n",
        different.len(),
        changes.len()
    );
    if different.is_empty() {
        return text;
    }
    text.push_str("\n| State | Pixels changed | Verdict on this branch |\n| --- | --- | --- |\n");
    for (name, change) in different {
        let size = match change {
            Change::New => "new state".to_owned(),
            Change::Resized => "size changed".to_owned(),
            Change::Pixels(share) if *share < 0.01 => "under 0.01%".to_owned(),
            Change::Pixels(share) => format!("{share:.2}%"),
            Change::Same => continue,
        };
        let verdict = if reviewed.contains(name) {
            "recorded"
        } else {
            "**not reviewed**"
        };
        text.extend(["| `", name, "` | ", &size, " | ", verdict, " |\n"]);
    }
    text
}

pub(super) fn compare(root: &Path, main: &Path, branch: &Path) -> Result<bool, String> {
    let output = root.join("target/visual/changed");
    let failed = |path: &Path, error: std::io::Error| format!("{}: {error}", path.display());
    let mut names: Vec<_> = fs::read_dir(branch)
        .map_err(|error| failed(branch, error))?
        .filter_map(|entry| Some(entry.ok()?.path().file_stem()?.to_str()?.to_owned()))
        .collect();
    names.sort_unstable();
    let mut changes = Vec::new();
    for name in names {
        let file = format!("{name}.png");
        let (before, after) = (main.join(&file), branch.join(&file));
        let change = change(&before, &after)?;
        if change != Change::Same {
            fs::create_dir_all(&output).map_err(|error| failed(&output, error))?;
            fs::copy(&after, output.join(&file)).map_err(|error| failed(&after, error))?;
            if before.is_file() {
                let copy = output.join(format!("{name}.main.png"));
                fs::copy(&before, copy).map_err(|error| failed(&before, error))?;
            }
        }
        changes.push((name, change));
    }
    print!("{}", report(&changes, &super::verdicts::current(root)?));
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(values: [u8; 4]) -> image::RgbaImage {
        image::RgbaImage::from_fn(2, 2, |x, y| {
            let value = values[(y * 2 + x) as usize];
            image::Rgba([value, value, value, 255])
        })
    }

    #[test]
    fn counts_only_visible_differences() {
        let main = picture([10, 20, 30, 40]);
        assert_eq!(differing(&main, &picture([12, 40, 30, 64])), Change::Same);
        assert_eq!(
            differing(&main, &picture([10, 20, 30, 65])),
            Change::Pixels(25.0)
        );
        assert_eq!(
            differing(&main, &image::RgbaImage::new(2, 3)),
            Change::Resized
        );
    }

    #[test]
    fn a_changed_state_without_a_new_verdict_is_listed() {
        let changes = [
            ("general".to_owned(), Change::Pixels(1.5)),
            ("limits".to_owned(), Change::Same),
            ("themes".to_owned(), Change::New),
        ];
        let text = report(&changes, &["themes".to_owned()]);
        assert!(text.contains("2 of 3 states look different."));
        assert!(text.contains("| `general` | 1.50% | **not reviewed** |"));
        assert!(text.contains("| `themes` | new state | recorded |"));
        assert!(!text.contains("limits"));
    }
}
