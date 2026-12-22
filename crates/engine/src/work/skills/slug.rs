#[must_use]
pub fn copy_skill_name(name: &str) -> String {
    orbist_trace::skip!("Pure copy name formatter for built-in skills");
    format!("My {name}")
}

#[must_use]
pub fn runbook_to_skill_slug(name: &str) -> String {
    orbist_trace::skip!("Pure slug derivation for skills and migrated runbooks");
    let mut slug = String::new();
    let mut last_dash = false;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            last_dash = false;
        } else if !slug.is_empty() && !last_dash {
            slug.push('-');
            last_dash = true;
        }
        if slug.len() >= 64 {
            break;
        }
    }
    let trimmed = slug.trim_matches('-').to_owned();
    if trimmed.is_empty() {
        "skill".to_owned()
    } else {
        trimmed
    }
}

pub(crate) fn is_windows_device_name(slug: &str) -> bool {
    orbist_trace::skip!("Rejects reserved Windows device names regardless of case or extension");
    let stem = slug.split('.').next().unwrap_or(slug).to_ascii_lowercase();
    matches!(
        stem.as_str(),
        "con"
            | "prn"
            | "aux"
            | "nul"
            | "com1"
            | "com2"
            | "com3"
            | "com4"
            | "com5"
            | "com6"
            | "com7"
            | "com8"
            | "com9"
            | "lpt1"
            | "lpt2"
            | "lpt3"
            | "lpt4"
            | "lpt5"
            | "lpt6"
            | "lpt7"
            | "lpt8"
            | "lpt9"
    )
}

#[must_use]
pub fn is_valid_skill_slug(slug: &str) -> bool {
    orbist_trace::skip!("Pure skill slug validation against reserved names and traversal");
    if slug.is_empty()
        || slug.len() > 100
        || slug == "orbist-config"
        || slug.ends_with('.')
        || is_windows_device_name(slug)
    {
        return false;
    }
    if slug.contains("..") || slug.starts_with('.') || slug.starts_with('-') {
        return false;
    }
    slug.bytes().all(slug_byte)
}

const fn slug_byte(byte: u8) -> bool {
    orbist_trace::skip!("Pure check of one byte allowed in a skill folder name");
    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.')
}

#[must_use]
pub fn is_safe_existing_skill_name(name: &str) -> bool {
    orbist_trace::skip!(
        "Allows listing and deleting pre-existing legacy skill names without traversal"
    );
    !name.is_empty()
        && name != "."
        && name != ".."
        && name != "orbist-config"
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains('\0')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_device_names_and_trailing_dot_are_rejected_for_new_slugs() {
        for bad in [
            "con",
            "CON",
            "prn",
            "aux",
            "nul",
            "com1",
            "COM9",
            "lpt1",
            "lpt9",
            "con.md",
            "foo.",
            "../escape",
            "a/b",
            "a\\b",
            "orbist-config",
            "",
        ] {
            assert!(!is_valid_skill_slug(bad), "{bad:?} must be rejected");
        }
    }

    #[test]
    fn existing_legacy_names_are_safe_while_traversal_is_rejected() {
        for legacy in ["aux", "con.md", "foo."] {
            assert!(
                is_safe_existing_skill_name(legacy),
                "{legacy:?} must remain listable/deletable"
            );
        }
        for bad in ["", ".", "..", "orbist-config", "a/b", "a\\b", "a\0b"] {
            assert!(
                !is_safe_existing_skill_name(bad),
                "{bad:?} must be rejected"
            );
        }
    }
}

#[cfg(kani)]
mod proofs {
    #![allow(non_snake_case)]
    use super::*;

    #[kani::proof]
    fn slug_byte__never_a_separator_control_or_shell_byte() {
        let byte: u8 = kani::any();
        let allowed = slug_byte(byte);
        if allowed {
            assert!(byte.is_ascii_graphic());
            assert!(byte != b'/' && byte != b'\\' && byte != b':' && byte != b'*');
            assert!(byte != b'$' && byte != b'~' && byte != b'%' && byte != b'"');
        }
        assert!(allowed | !byte.is_ascii_alphanumeric());
        kani::cover!(allowed);
        kani::cover!(!allowed);
    }
}
