import SwiftUI
import UIKit
import XCTest
@testable import Infinitary
@testable import InfinitaryKit

@MainActor final class ApprovalCardViewTests: XCTestCase {
    private func makeApprovalCard(id: String, createdAt: Double?) throws -> PhoneCard {
        var obj: [String: Any] = [
            "id": id,
            "taskId": "t42",
            "taskKey": "global-t42",
            "projectId": "global",
            "taskTitle": "Choose pairing scope",
            "cardKind": "approval",
            "author": "firstmate",
            "title": "Approve on Studio: Choose pairing scope",
            "body": "<p>Run command</p>",
            "actions": [] as [Any],
            "replies": false,
            "approvalOnlyOnComputer": true,
            "computer": "Studio",
            "lead": "Command revision changed. Always is unavailable",
            "leadTruncatedBytes": 123,
            "command": "git push",
            "risk": "secrets",
            "folder": "/work/orbist",
        ]
        if let createdAt { obj["createdAt"] = createdAt }
        return try JSONDecoder().decode(PhoneCard.self, from: JSONSerialization.data(withJSONObject: obj))
    }

    private func collectElements(from root: UIView) -> [(identifier: String?, label: String?, view: UIView?)] {
        var out: [(String?, String?, UIView?)] = []
        var visited = Set<ObjectIdentifier>()

        func walkObject(_ obj: Any) {
            guard let nsObj = obj as? NSObject else { return }
            guard visited.insert(ObjectIdentifier(nsObj)).inserted else { return }
            let identifier = (nsObj as? UIAccessibilityIdentification)?.accessibilityIdentifier
            let label = nsObj.accessibilityLabel
            out.append((identifier, label, nsObj as? UIView))
            if let view = nsObj as? UIView {
                for sub in view.subviews { walkObject(sub) }
            }
            if let children = nsObj.accessibilityElements {
                for child in children { walkObject(child) }
            }
        }

        walkObject(root)
        return out
    }

    private func hostInWindow<V: View>(_ view: V) async throws -> (UIWindow, UIView) {
        let scene = try XCTUnwrap(UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first)
        let window = UIWindow(windowScene: scene)
        window.frame = CGRect(x: 0, y: 0, width: 390, height: 844)
        let controller = UIHostingController(rootView: view)
        window.rootViewController = controller
        window.makeKeyAndVisible()
        let frames = DisplaySample(ticks: 3)
        let status = await frames.complete(within: 20)
        frames.stop()
        XCTAssertEqual(status, .completed)
        return (window, controller.view)
    }

    func testApprovalCardNodeAccessibilityOrderAndNoTextField() async throws {
        let session = ReadOnlySession(
            mac: JoinedMac(addresses: [], pin: "approval-a11y", deviceID: "approval-a11y", name: "Studio"),
            phone: try PhoneIdentity.loadOrCreate()
        )
        let fiveMinAgo = Date().timeIntervalSince1970 * 1000 - 310_000
        let card = try makeApprovalCard(id: "t42-approval-0", createdAt: fiveMinAgo)
        var side = PhoneCardSide()
        let pane = PhoneCardPane(
            card: card,
            session: session,
            bodies: nil,
            fill: .array([]),
            reply: .constant(""),
            notes: .constant([]),
            photos: .constant([]),
            onSeen: {},
            onRead: {},
            onHide: {},
            onSent: {},
            shown: true,
            visible: true,
            replyLeaves: false,
            row: PhoneCardRow(),
            onTask: { _ in },
            onDraft: { _ in },
            side: Binding(get: { side }, set: { side = $0 })
        )
        .environment(PhoneMessageContext())
        .environment(\.locale, Locale(identifier: "en"))

        let (window, root) = try await hostInWindow(pane)
        defer { window.isHidden = true; window.rootViewController = nil }

        let elements = collectElements(from: root)
        let title = try XCTUnwrap(
            elements.first { $0.identifier == "card-title" },
            "Expected card-title element in rendered approval card"
        )
        XCTAssertEqual(title.label, "Choose pairing scope, Attention, 5m ago")
        XCTAssertTrue(elements.contains { $0.label == "Command revision changed. Always is unavailable" })
        XCTAssertTrue(elements.contains { $0.identifier == "approval-lead-truncated" })
        XCTAssertTrue(elements.contains { $0.label == "· \u{2068}Studio\u{2069}" })
        XCTAssertTrue(elements.contains { $0.label == "· \u{2068}/work/orbist\u{2069}" })
        XCTAssertNil(elements.first { $0.identifier == "card-reply" }, "Approval card must not render reply input")
        XCTAssertTrue(
            elements.compactMap(\.view).allSatisfy { !($0 is UITextField) && !($0 is UITextView) },
            "Approval card must not contain UITextField or UITextView"
        )

        // Conversation tile exposes strict VoiceOver order on the real button node too.
        let tile = PhoneConversationTile(
            id: card.id,
            title: ApprovalCardStrings.title(card, sessionComputer: "Studio"),
            presentation: PhoneConversation.presentation(card),
            taskKey: card.taskKey,
            open: { _ in },
            accessibilityDescription: ApprovalCardStrings.accessibilityLabel(card)
        )
        .environment(\.locale, Locale(identifier: "en"))
        let (tileWindow, tileRoot) = try await hostInWindow(tile)
        defer { tileWindow.isHidden = true; tileWindow.rootViewController = nil }
        let tileElements = collectElements(from: tileRoot)
        let tileNode = try XCTUnwrap(tileElements.first { $0.identifier == "conversation-tile-\(card.id)" })
        XCTAssertEqual(tileNode.label, "Choose pairing scope, Attention, 5m ago")
    }

    func testApprovalCardWithoutTimeOmitsAgeOnRealNode() async throws {
        XCTAssertEqual(PhoneConversationTime.pending(0), String(localized: "pending_time_unknown", table: "Workspace", bundle: .main))
        XCTAssertEqual(PhoneConversationTime.pending(1_735_000_000_000), PhoneConversationTime.when(1_735_000_000_000))
        XCTAssertNil(PhoneConversationTime.when(nil))
        XCTAssertNil(PhoneConversationTime.when(0))
        XCTAssertNotNil(PhoneConversationTime.when(1_735_000_000_000))
        let session = ReadOnlySession(
            mac: JoinedMac(addresses: [], pin: "approval-notime", deviceID: "approval-notime", name: "Studio"),
            phone: try PhoneIdentity.loadOrCreate()
        )
        let card = try makeApprovalCard(id: "t42-approval-notime", createdAt: nil)
        var side = PhoneCardSide()
        let pane = PhoneCardPane(
            card: card,
            session: session,
            bodies: nil,
            fill: .array([]),
            reply: .constant(""),
            notes: .constant([]),
            photos: .constant([]),
            onSeen: {},
            onRead: {},
            onHide: {},
            onSent: {},
            shown: true,
            visible: true,
            replyLeaves: false,
            row: PhoneCardRow(),
            onTask: { _ in },
            onDraft: { _ in },
            side: Binding(get: { side }, set: { side = $0 })
        )
        .environment(PhoneMessageContext())
        .environment(\.locale, Locale(identifier: "en"))

        let (window, root) = try await hostInWindow(pane)
        defer { window.isHidden = true; window.rootViewController = nil }
        let elements = collectElements(from: root)
        let title = try XCTUnwrap(elements.first { $0.identifier == "card-title" })
        XCTAssertEqual(title.label, "Choose pairing scope, Attention")
    }

    func testArabicApprovalTitlesIsolateComputerNameAndTaskTitle() throws {
        let arPath = try XCTUnwrap(Bundle.main.path(forResource: "ar", ofType: "lproj"))
        let arBundle = try XCTUnwrap(Bundle(path: arPath))
        let withTaskTemplate = arBundle.localizedString(forKey: "approval_card_title_with_task", value: nil, table: "Workspace")
        let noTaskTemplate = arBundle.localizedString(forKey: "approval_card_title_no_task", value: nil, table: "Workspace")
        let withTask = String(format: withTaskTemplate, "Studio", "Fix bug")
        let noTask = String(format: noTaskTemplate, "Studio")
        XCTAssertTrue(withTask.contains("\u{2068}Studio\u{2069}"), "Missing FSI/PDI around computer: \(withTask)")
        XCTAssertTrue(withTask.contains("\u{2068}Fix bug\u{2069}"), "Missing FSI/PDI around task: \(withTask)")
        XCTAssertTrue(noTask.contains("\u{2068}Studio\u{2069}"), "Missing FSI/PDI around computer: \(noTask)")
    }
}
