#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReservedKey {
    Talk,
    Abandon,
    CardPick,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConflictOwner {
    Reserved(ReservedKey),
    SelfReserved,
    OtherCommand,
}

#[must_use]
pub const fn upgrade_scale(scaled_rem: bool, scale: u16) -> u16 {
    orbist_trace::skip!("Pure saved-scale conversion; the settings load records the result");
    if scaled_rem || scale == 100 {
        scale
    } else {
        let clamped = if scale < 80 {
            80
        } else if scale > 150 {
            150
        } else {
            scale
        };
        clamped * 4 / 5
    }
}

#[must_use]
pub fn show_names(width: f32, rem: f32, collapsed: bool) -> bool {
    orbist_trace::skip!("Pure width threshold for project names");
    !collapsed && width >= rem * 57.0
}

#[must_use]
pub fn reserved_key(stroke: &str) -> Option<ReservedKey> {
    orbist_trace::skip!("Pure lookup of built-in shortcuts");
    match stroke {
        "alt-m" => Some(ReservedKey::Talk),
        "alt-b" => Some(ReservedKey::Abandon),
        "alt-1" | "alt-2" | "alt-3" | "alt-4" | "alt-5" | "alt-6" | "alt-7" | "alt-8" | "alt-9"
        | "ctrl-1" | "ctrl-2" | "ctrl-3" | "ctrl-4" | "cmd-1" | "cmd-2" | "cmd-3" | "cmd-4" => {
            Some(ReservedKey::CardPick)
        }
        _ => None,
    }
}

#[must_use]
pub fn is_reserved_stroke(stroke: &str) -> bool {
    orbist_trace::skip!("Pure lookup of built-in shortcuts");
    reserved_key(stroke).is_some()
}

#[must_use]
pub fn key_conflict(
    is_voice_command: bool,
    stroke: &str,
    matches_other: bool,
) -> Option<ConflictOwner> {
    orbist_trace::skip!("Pure conflict check; saving a shortcut records the change");
    if let Some(reserved) = reserved_key(stroke) {
        return Some(ConflictOwner::Reserved(reserved));
    }
    if is_voice_command {
        return Some(ConflictOwner::SelfReserved);
    }
    matches_other.then_some(ConflictOwner::OtherCommand)
}

#[cfg(kani)]
mod proofs {
    use super::*;
    #[kani::proof]
    #[kani::unwind(8)]
    fn reserved_key__card_range() {
        let stroke = if kani::any() { "ctrl-4" } else { "ctrl-5" };
        assert_eq!(
            reserved_key(stroke),
            (stroke == "ctrl-4").then_some(ReservedKey::CardPick)
        );
    }

    #[kani::proof]
    #[kani::unwind(8)]
    fn is_reserved_stroke__voice_keys() {
        assert!(is_reserved_stroke("alt-m"));
        assert!(is_reserved_stroke("alt-b"));
        assert!(!is_reserved_stroke("alt-y"));
    }

    #[kani::proof]
    #[kani::unwind(8)]
    fn upgrade_scale__is_bounded_and_idempotent() {
        let scale: u16 = kani::any();
        let scaled_rem: bool = kani::any();
        let after_first = upgrade_scale(scaled_rem, scale);
        if scaled_rem || scale == 100 {
            assert_eq!(after_first, scale);
        } else {
            assert!((64..=120).contains(&after_first));
            assert_eq!(after_first, scale.clamp(80, 150) * 4 / 5);
        }
        assert_eq!(upgrade_scale(true, after_first), after_first);
    }

    #[kani::proof]
    #[kani::unwind(8)]
    fn show_names__matches_57_rem_threshold() {
        let width: f32 = kani::any();
        let rem: f32 = kani::any();
        let collapsed: bool = kani::any();
        kani::assume(width.is_finite() && width >= 0.0 && width <= 10_000.0);
        kani::assume(rem.is_finite() && rem > 0.0 && rem <= 100.0);
        kani::cover!(!collapsed && width == rem * 57.0);
        let shown = show_names(width, rem, collapsed);
        if collapsed || width < rem * 57.0 {
            assert!(!shown);
        } else {
            assert!(shown);
        }
    }

    #[kani::proof]
    #[kani::unwind(8)]
    fn key_conflict__blocks_reserved_and_voice_commands() {
        let key: u8 = kani::any();
        kani::assume(key.is_ascii_digit() || matches!(key, b'm' | b'b' | b'y'));
        kani::cover!(key == b'm');
        let alt = [b'a', b'l', b't', b'-', key];
        if let Ok(text) = std::str::from_utf8(&alt) {
            let expected = match key {
                b'm' => Some(ReservedKey::Talk),
                b'b' => Some(ReservedKey::Abandon),
                b'1'..=b'9' => Some(ReservedKey::CardPick),
                _ => None,
            };
            assert_eq!(reserved_key(text), expected);
            assert_eq!(is_reserved_stroke(text), expected.is_some());
            assert_eq!(
                key_conflict(false, text, false),
                expected.map(ConflictOwner::Reserved)
            );
            assert_eq!(
                key_conflict(true, text, false),
                Some(expected.map_or(ConflictOwner::SelfReserved, ConflictOwner::Reserved))
            );
        }
        if key.is_ascii_digit() {
            let ctrl = [b'c', b't', b'r', b'l', b'-', key];
            let cmd = [b'c', b'm', b'd', b'-', key];
            let expected = matches!(key, b'1'..=b'4').then_some(ReservedKey::CardPick);
            if let Ok(text) = std::str::from_utf8(&ctrl) {
                assert_eq!(reserved_key(text), expected);
                assert_eq!(
                    key_conflict(false, text, false),
                    expected.map(ConflictOwner::Reserved)
                );
            }
            if let Ok(text) = std::str::from_utf8(&cmd) {
                assert_eq!(reserved_key(text), expected);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scale_upgrade_preserves_custom_size_once() {
        assert_eq!(upgrade_scale(false, 80), 64);
        assert_eq!(upgrade_scale(false, 100), 100);
        assert_eq!(upgrade_scale(false, 125), 100);
        assert_eq!(upgrade_scale(false, 150), 120);
        assert_eq!(upgrade_scale(true, 150), 150);
    }

    #[test]
    fn show_names_respects_collapsed_and_threshold() {
        assert!(show_names(1140.0, 20.0, false));
        assert!(!show_names(1139.0, 20.0, false));
        assert!(!show_names(1440.0, 20.0, true));
    }

    #[test]
    fn reserved_keys_cover_voice_and_card_chords() {
        assert_eq!(reserved_key("alt-m"), Some(ReservedKey::Talk));
        assert_eq!(reserved_key("alt-b"), Some(ReservedKey::Abandon));
        for digit in 1..=9 {
            assert_eq!(
                reserved_key(&format!("alt-{digit}")),
                Some(ReservedKey::CardPick)
            );
        }
        for digit in 1..=4 {
            assert_eq!(
                reserved_key(&format!("ctrl-{digit}")),
                Some(ReservedKey::CardPick)
            );
            assert_eq!(
                reserved_key(&format!("cmd-{digit}")),
                Some(ReservedKey::CardPick)
            );
        }
        assert_eq!(reserved_key("alt-0"), None);
        assert_eq!(reserved_key("ctrl-5"), None);
        assert_eq!(
            key_conflict(false, "alt-y", true),
            Some(ConflictOwner::OtherCommand)
        );
        assert_eq!(
            key_conflict(true, "alt-y", false),
            Some(ConflictOwner::SelfReserved)
        );
        assert_eq!(key_conflict(false, "alt-y", false), None);
    }
}
