import Foundation

/// Pure presentation helpers for real task-backed phone cards (#351, #347).
/// Kept in `InfinitaryKit` so unit tests cover missing, zero, future times,
/// long commands, risk classification, and VoiceOver ordering without UIKit.
public enum PhoneCardDetails {
    /// Canonical risk classification for read-only approval display.
    public enum Risk: Equatable, Sendable {
        case readOnly
        case writes
        case network
        case secrets
        case unknown

        public var isUrgent: Bool {
            switch self {
            case .network, .secrets: return true
            case .readOnly, .writes, .unknown: return false
            }
        }
    }

    /// Normalized risk class from wire string.
    public static func risk(of raw: String?) -> Risk {
        switch raw?.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() {
        case "read-only": return .readOnly
        case "writes": return .writes
        case "network": return .network
        case "secrets": return .secrets
        default: return .unknown
        }
    }

    /// English fallback for risk labels (app UI passes localized strings).
    public static func riskLabel(_ risk: Risk) -> String {
        switch risk {
        case .readOnly: return "Reads only"
        case .writes: return "Writes files"
        case .network: return "Uses the network"
        case .secrets: return "Reads secrets"
        case .unknown: return "Risk unknown"
        }
    }

    /// Returns the command text to display, or `fallback` when absent/blank.
    /// Long commands are never truncated here; the UI renders them in a scrollable box.
    public static func commandText(_ raw: String?, fallback: String = "Command not provided") -> String {
        guard let raw, !raw.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            return fallback
        }
        return raw
    }

    /// Returns the computer name from the card, falling back to the paired session name.
    public static func computerName(_ card: PhoneCard, fallback: String) -> String {
        if let name = card.approvalComputer, !name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            return name
        }
        let trimmed = fallback.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.isEmpty ? "computer" : trimmed
    }

    /// Checked conversion from a JSON numeric Double to a strictly positive Int.
    /// Returns nil for missing, zero, negative, non-finite, or overflowing values (such as 1e30).
    public static func positiveInt(_ raw: Double?) -> Int? {
        guard let raw, raw.isFinite, raw > 0 else { return nil }
        let whole = raw.rounded(.towardZero)
        guard whole > 0 else { return nil }
        return Int(exactly: whole)
    }

    /// Returns a valid epoch-millisecond timestamp for formatting, or nil for missing,
    /// zero, negative, or non-finite values.
    public static func validTimestampMs(_ raw: Double?) -> Double? {
        guard let raw, positiveInt(raw) != nil else { return nil }
        return raw
    }

    /// Effective timestamp for ordering cards: future timestamps are treated as `nowMs`
    /// so a future-dated card cannot stay pinned above newer real cards forever.
    public static func orderTimestampMs(_ atMs: Double?, nowMs: Double) -> Double {
        guard let valid = validTimestampMs(atMs) else { return 0 }
        return nowMs.isFinite ? min(valid, nowMs) : valid
    }

    /// Returns true when `atMs` lies strictly in the future relative to `nowMs`.
    public static func isFuture(_ atMs: Double, nowMs: Double) -> Bool {
        atMs.isFinite && nowMs.isFinite && atMs > nowMs
    }

    /// Formats relative age for past/present timestamps, or returns nil when the
    /// timestamp is missing, zero, negative, non-finite, or in the future.
    public static func relativeAge(
        atMs: Double?,
        nowMs: Double,
        justNow: String = "Just now",
        minutes: (Int) -> String = { "\($0)m ago" },
        hours: (Int) -> String = { "\($0)h ago" },
        days: (Int) -> String = { "\($0)d ago" }
    ) -> String? {
        guard let atMs = validTimestampMs(atMs), nowMs.isFinite, atMs <= nowMs else { return nil }
        let diffSeconds = (nowMs - atMs) / 1000
        if diffSeconds < 60 { return justNow }
        if diffSeconds < 3600, let count = Int(exactly: (diffSeconds / 60).rounded(.towardZero)) {
            return minutes(count)
        }
        if diffSeconds < 86_400, let count = Int(exactly: (diffSeconds / 3600).rounded(.towardZero)) {
            return hours(count)
        }
        guard let count = Int(exactly: (diffSeconds / 86_400).rounded(.towardZero)) else { return nil }
        return days(count)
    }

    /// Builds the VoiceOver label in strict order: task title, kind, and age.
    /// Omits age when unavailable (missing or zero time).
    public static func accessibilityLabel(
        taskTitle: String,
        kind: String,
        age: String?
    ) -> String {
        var parts: [String] = []
        let t = taskTitle.trimmingCharacters(in: .whitespacesAndNewlines)
        if !t.isEmpty { parts.append(t) }
        let k = kind.trimmingCharacters(in: .whitespacesAndNewlines)
        if !k.isEmpty { parts.append(k) }
        if let a = age?.trimmingCharacters(in: .whitespacesAndNewlines), !a.isEmpty {
            parts.append(a)
        }
        return parts.joined(separator: ", ")
    }

    /// Returns the primary task title for accessibility and headers.
    public static func displayTaskTitle(_ card: PhoneCard) -> String {
        card.taskTitle ?? card.title
    }
}
