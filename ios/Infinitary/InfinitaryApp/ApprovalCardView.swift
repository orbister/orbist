import InfinitaryKit
import SwiftUI

enum ApprovalCardStrings {
    static func title(_ card: PhoneCard, sessionComputer: String) -> String {
        let title = baseTitle(card, sessionComputer: sessionComputer)
        let field = (card.isApprovalOnlyOnComputer || card.cardKind == "outcome") && card.taskTitle != nil ? "taskTitle" : "title"
        guard let omitted = card.truncatedBytes(field) else { return title }
        return "\(title) · \(notice(omitted))"
    }

    static func notice(_ bytes: Int) -> String {
        String(format: String(localized: "approval_card_truncated_bytes", table: "Workspace"),
               bytes.formatted(.number.locale(PhoneFormats.locale)))
    }

    private static func baseTitle(_ card: PhoneCard, sessionComputer: String) -> String {
        if card.isApprovalOnlyOnComputer {
            let host = PhoneCardDetails.computerName(card, fallback: sessionComputer)
            if let task = card.taskTitle, !task.isEmpty {
                return String(
                    format: String(localized: "approval_card_title_with_task", table: "Workspace"),
                    host, task
                )
            }
            return String(
                format: String(localized: "approval_card_title_no_task", table: "Workspace"),
                host
            )
        }
        if card.cardKind == "outcome", let task = card.taskTitle, !task.isEmpty {
            switch card.outcome {
            case "done":
                return "\(task) · \(String(localized: "card_outcome_done", table: "Workspace"))"
            case "failed":
                return "\(task) · \(String(localized: "card_outcome_failed", table: "Workspace"))"
            default:
                return task
            }
        }
        return card.title
    }

    static func kindWord(_ card: PhoneCard) -> String {
        switch PhoneConversation.presentation(card) {
        case "attention": return PhoneMessages.uiCardKindAttention()
        case "decision": return PhoneMessages.uiCardKindDecision()
        default: return PhoneMessages.uiCardKindNote()
        }
    }

    static func riskLabel(_ risk: PhoneCardDetails.Risk) -> String {
        switch risk {
        case .readOnly: return String(localized: "approval_card_risk_read_only", table: "Workspace")
        case .writes: return String(localized: "approval_card_risk_writes", table: "Workspace")
        case .network: return String(localized: "approval_card_risk_network", table: "Workspace")
        case .secrets: return String(localized: "approval_card_risk_secrets", table: "Workspace")
        case .unknown: return String(localized: "approval_card_risk_unknown", table: "Workspace")
        }
    }

    static func ageText(_ atMs: Double?, nowMs: Double = Date().timeIntervalSince1970 * 1000) -> String? {
        guard let atMs = PhoneCardDetails.validTimestampMs(atMs) else { return nil }
        if PhoneCardDetails.isFuture(atMs, nowMs: nowMs) {
            let date = Date(timeIntervalSince1970: atMs / 1000)
            return PhoneFormats.dateTime(date)
        }
        return PhoneCardDetails.relativeAge(
            atMs: atMs,
            nowMs: nowMs,
            justNow: String(localized: "card_time_just_now", table: "Workspace"),
            minutes: { String(format: String(localized: "card_time_minutes_ago", table: "Workspace"), $0) },
            hours: { String(format: String(localized: "card_time_hours_ago", table: "Workspace"), $0) },
            days: { String(format: String(localized: "card_time_days_ago", table: "Workspace"), $0) }
        )
    }

    /// Strict VoiceOver order: task title, kind, and age.
    static func accessibilityLabel(_ card: PhoneCard, nowMs: Double = Date().timeIntervalSince1970 * 1000) -> String {
        PhoneCardDetails.accessibilityLabel(
            taskTitle: PhoneCardDetails.displayTaskTitle(card),
            kind: kindWord(card),
            age: ageText(card.createdAtMs, nowMs: nowMs)
        )
    }
}

/// Read-only approval body shown on phones (#351, #347).
/// Shows the command (or "Command not provided"), risk in words (with icon + warning tint
/// for network/secrets), computer name, folder, and the desktop-only explanation.
/// Never renders a reply input or approval button.
struct ApprovalOnlyBodyView: View {
    let card: PhoneCard
    let sessionComputer: String

    var body: some View {
        let risk = PhoneCardDetails.risk(of: card.approvalRisk)
        let riskText = ApprovalCardStrings.riskLabel(risk)
        let computer = PhoneCardDetails.computerName(card, fallback: sessionComputer)
        let command = PhoneCardDetails.commandText(
            card.approvalCommand,
            fallback: String(localized: "approval_card_command_missing", table: "Workspace")
        )
        VStack(alignment: .leading, spacing: PhoneTheme.space3) {
            if let lead = card.approvalLead {
                Text(lead).font(PhoneFont.callout).foregroundStyle(PhoneTheme.text)
            }
            ForEach(["lead", "computer", "risk"], id: \.self) { field in
                if let hidden = card.truncatedBytes(field) {
                    Text(ApprovalCardStrings.notice(hidden))
                        .font(PhoneFont.caption)
                        .foregroundStyle(PhoneTheme.warning)
                        .accessibilityIdentifier("approval-\(field)-truncated")
                }
            }
            ScrollView {
                Text(command)
                    .font(PhoneFont.mono)
                    .foregroundStyle(PhoneTheme.text)
                    .textSelection(.enabled)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(PhoneTheme.space3)
            }
            .frame(maxHeight: 180)
            .background(PhoneTheme.surface, in: RoundedRectangle(cornerRadius: PhoneTheme.controlRadius, style: .continuous))
            .overlay {
                RoundedRectangle(cornerRadius: PhoneTheme.controlRadius, style: .continuous)
                    .strokeBorder(PhoneTheme.line, lineWidth: 1)
            }
            .accessibilityIdentifier("approval-command-box")

            if let hidden = card.approvalCommandTruncatedBytes {
                Text(String(
                    format: String(localized: "approval_card_truncated_bytes", table: "Workspace"),
                    hidden.formatted(.number.locale(PhoneFormats.locale))
                ))
                .font(PhoneFont.caption)
                .foregroundStyle(PhoneTheme.warning)
                .accessibilityIdentifier("approval-command-truncated")
            }

            PhoneFlowRow(spacing: PhoneTheme.space2) {
                HStack(spacing: 4) {
                    if risk.isUrgent {
                        Image(systemName: "exclamationmark.triangle")
                            .font(.system(size: 12, weight: .semibold))
                            .foregroundStyle(PhoneTheme.warning)
                    }
                    Text(riskText)
                        .font(PhoneFont.caption)
                        .foregroundStyle(risk.isUrgent ? PhoneTheme.warning : PhoneTheme.secondary)
                }
                Text("· \u{2068}\(computer)\u{2069}")
                    .font(PhoneFont.caption)
                    .foregroundStyle(PhoneTheme.secondary)
                if let folder = card.approvalFolder, !folder.isEmpty {
                    Text("· \u{2068}\(folder)\u{2069}")
                        .font(PhoneFont.caption)
                        .foregroundStyle(PhoneTheme.secondary)
                }
            }
            .accessibilityIdentifier("approval-meta-line")

            if let hidden = card.approvalFolderTruncatedBytes {
                Text(String(
                    format: String(localized: "approval_card_truncated_bytes", table: "Workspace"),
                    hidden.formatted(.number.locale(PhoneFormats.locale))
                ))
                .font(PhoneFont.caption)
                .foregroundStyle(PhoneTheme.warning)
                .accessibilityIdentifier("approval-folder-truncated")
            }

            Text(String(localized: "approval_card_desktop_only", table: "Workspace"))
                .font(PhoneFont.callout)
                .foregroundStyle(PhoneTheme.secondary)
                .accessibilityIdentifier("approval-desktop-only-note")
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("approval-readonly-body")
    }
}
