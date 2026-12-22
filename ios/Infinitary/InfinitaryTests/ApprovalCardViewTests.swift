import XCTest
@testable import Infinitary

@MainActor final class ApprovalCardViewTests: XCTestCase {
    func testConversationTimeHandlesMissingTimestamps() {
        XCTAssertEqual(PhoneConversationTime.pending(0), String(localized: "pending_time_unknown", table: "Workspace", bundle: .main))
        XCTAssertEqual(PhoneConversationTime.pending(1_735_000_000_000), PhoneConversationTime.when(1_735_000_000_000))
        XCTAssertNil(PhoneConversationTime.when(nil))
        XCTAssertNil(PhoneConversationTime.when(0))
        XCTAssertNotNil(PhoneConversationTime.when(1_735_000_000_000))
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
