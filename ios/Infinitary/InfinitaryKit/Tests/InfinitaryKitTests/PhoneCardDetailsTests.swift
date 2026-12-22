import Foundation
import Testing
@testable import InfinitaryKit

struct PhoneCardDetailsTests {
    private func cardOf(_ json: String) throws -> PhoneCard {
        try JSONDecoder().decode(PhoneCard.self, from: Data(json.utf8))
    }

    @Test func missingZeroNegativeAndFutureTimesAreHandledSafely() throws {
        let missing = try cardOf(#"{"id":"c1","taskId":"t1","author":"firstmate","title":"Task","body":"<p>x</p>","actions":[]}"#)
        #expect(missing.createdAtMs == nil)
        #expect(PhoneCardDetails.validTimestampMs(nil) == nil)
        #expect(PhoneCardDetails.relativeAge(atMs: missing.createdAtMs, nowMs: 1_735_000_000_000) == nil)

        let zero = try cardOf(#"{"id":"c2","taskId":"t1","author":"firstmate","title":"Task","body":"<p>x</p>","createdAt":0,"actions":[]}"#)
        #expect(zero.createdAtMs == nil)
        #expect(PhoneCardDetails.validTimestampMs(0) == nil)
        #expect(PhoneCardDetails.relativeAge(atMs: zero.createdAtMs, nowMs: 1_735_000_000_000) == nil)

        let negative = try cardOf(#"{"id":"c3","taskId":"t1","author":"firstmate","title":"Task","body":"<p>x</p>","createdAt":-500,"actions":[]}"#)
        #expect(negative.createdAtMs == nil)
        #expect(PhoneCardDetails.validTimestampMs(.nan) == nil)
        #expect(PhoneCardDetails.validTimestampMs(.infinity) == nil)

        let now: Double = 1_735_000_000_000
        #expect(PhoneCardDetails.relativeAge(atMs: now - 20_000, nowMs: now) == "Just now")
        #expect(PhoneCardDetails.relativeAge(atMs: now - 300_000, nowMs: now) == "5m ago")
        #expect(PhoneCardDetails.relativeAge(atMs: now - 7_200_000, nowMs: now) == "2h ago")
        #expect(PhoneCardDetails.relativeAge(atMs: now - 259_200_000, nowMs: now) == "3d ago")

        let futureMs = now + 86_400_000
        let future = try cardOf(#"{"id":"c4","taskId":"t1","author":"firstmate","title":"Task","body":"<p>x</p>","createdAt":\#(Int64(futureMs)),"actions":[]}"#)
        #expect(future.createdAtMs == futureMs)
        #expect(PhoneCardDetails.isFuture(futureMs, nowMs: now))
        #expect(PhoneCardDetails.relativeAge(atMs: futureMs, nowMs: now) == nil)
    }

    @Test func approvalCardDisablesRepliesReadsMetadataAndPreservesLongCommands() throws {
        let escaped = (1...200).map { "echo line-\($0)" }.joined(separator: "\\n")
        let expected = (1...200).map { "echo line-\($0)" }.joined(separator: "\n")
        let approval = try cardOf("""
        {
          "id": "t1/approval/0-abc",
          "taskId": "t1",
          "taskKey": "global-t1",
          "projectId": "global",
          "taskTitle": "Choose pairing scope",
          "cardKind": "approval",
          "author": "firstmate",
          "title": "Approve on Studio: Choose pairing scope",
          "body": "<p>Run command</p>",
          "createdAt": 1735000000000,
          "actions": [],
          "replies": false,
          "approvalOnlyOnComputer": true,
          "computer": "Studio",
          "command": "\(escaped)",
          "risk": "network",
          "folder": "/work/orbist"
        }
        """)
        #expect(approval.isApprovalOnlyOnComputer)
        #expect(!approval.takesReplies)
        #expect(PhoneConversation.presentation(approval) == "attention")
        #expect(approval.taskKey == "global-t1")
        #expect(approval.taskTitle == "Choose pairing scope")
        #expect(PhoneCardDetails.computerName(approval, fallback: "Laptop") == "Studio")
        #expect(PhoneCardDetails.commandText(approval.approvalCommand) == expected)
        #expect(approval.approvalFolder == "/work/orbist")

        let risk = PhoneCardDetails.risk(of: approval.approvalRisk)
        #expect(risk == .network)
        #expect(risk.isUrgent)
        #expect(PhoneCardDetails.riskLabel(risk) == "Uses the network")
    }

    @Test func legacyApprovalWithoutCardKindStillBlocksRepliesAndShowsMissingFallbacks() throws {
        let legacy = try cardOf(#"{"id":"c-old","taskId":"t1","author":"firstmate","title":"Approval","body":"<p>wait</p>","createdAt":0,"actions":[]}"#)
        #expect(legacy.isApprovalOnlyOnComputer)
        #expect(!legacy.takesReplies)
        #expect(legacy.createdAtMs == nil)
        #expect(PhoneConversation.presentation(legacy) == "attention")
        #expect(PhoneCardDetails.commandText(legacy.approvalCommand) == "Command not provided")
        #expect(PhoneCardDetails.riskLabel(PhoneCardDetails.risk(of: legacy.approvalRisk)) == "Risk unknown")
        #expect(PhoneCardDetails.computerName(legacy, fallback: "Studio") == "Studio")
    }

    @Test func riskClassificationAndAccessibilityOrder() {
        #expect(!PhoneCardDetails.risk(of: "read-only").isUrgent)
        #expect(!PhoneCardDetails.risk(of: "writes").isUrgent)
        #expect(PhoneCardDetails.risk(of: "network").isUrgent)
        #expect(PhoneCardDetails.risk(of: "secrets").isUrgent)
        #expect(!PhoneCardDetails.risk(of: nil).isUrgent)

        #expect(
            PhoneCardDetails.accessibilityLabel(taskTitle: "Choose pairing scope", kind: "Attention", age: "5m ago")
                == "Choose pairing scope, Attention, 5m ago"
        )
        #expect(
            PhoneCardDetails.accessibilityLabel(taskTitle: "Choose pairing scope", kind: "Attention", age: nil)
                == "Choose pairing scope, Attention"
        )
    }

    @Test func cardKindDrivesPresentationEvenWithEmptyActions() throws {
        let question = try cardOf(#"{"id":"q1","taskId":"t1","cardKind":"question","taskTitle":"Pick color","author":"firstmate","title":"Pick color","body":"<p>Blue or green?</p>","createdAt":1735000000000,"actions":[]}"#)
        #expect(PhoneConversation.presentation(question) == "decision")
        #expect(question.takesReplies)

        let outcome = try cardOf(#"{"id":"o1","taskId":"t2","cardKind":"outcome","outcome":"done","taskTitle":"Restore tab history","author":"firstmate","title":"Restore tab history · Done","body":"<p>Done</p>","createdAt":1735000000000,"actions":[]}"#)
        #expect(PhoneConversation.presentation(outcome) == "note")
        #expect(outcome.outcome == "done")
    }

    @Test func truncatedCommandAndFolderCountsAreReadWithoutHiding() throws {
        let truncated = try cardOf("""
        {
          "id": "t9/approval/0",
          "taskId": "t9",
          "cardKind": "approval",
          "author": "firstmate",
          "title": "Approve on Studio: Large script",
          "body": "<p>big</p>",
          "createdAt": 1735000000000,
          "actions": [],
          "replies": false,
          "approvalOnlyOnComputer": true,
          "command": "echo start",
          "commandTruncatedBytes": 1015808,
          "folder": "/work/very-long",
          "folderTruncatedBytes": 512
        }
        """)
        #expect(truncated.approvalCommandTruncatedBytes == 1_015_808)
        #expect(truncated.approvalFolderTruncatedBytes == 512)

        let untrimmed = try cardOf(#"{"id":"t9/approval/1","taskId":"t9","cardKind":"approval","author":"firstmate","title":"Approval","body":"<p>x</p>","createdAt":0,"actions":[],"commandTruncatedBytes":0,"folderTruncatedBytes":-5}"#)
        #expect(untrimmed.approvalCommandTruncatedBytes == nil)
        #expect(untrimmed.approvalFolderTruncatedBytes == nil)
    }

    @Test func overflowingNumbersUseCheckedConversionWithoutCrashing() throws {
        let overflow = try cardOf("""
        {
          "id": "t9/approval/overflow",
          "taskId": "t9",
          "cardKind": "approval",
          "author": "firstmate",
          "title": "Approval",
          "body": "<p>x</p>",
          "createdAt": 1e30,
          "actions": [],
          "commandTruncatedBytes": 1e30,
          "folderTruncatedBytes": 1e308,
          "asked": {"at": 1735000000000, "text": "q", "through": 1e30}
        }
        """)
        #expect(overflow.createdAtMs == nil)
        #expect(overflow.approvalCommandTruncatedBytes == nil)
        #expect(overflow.approvalFolderTruncatedBytes == nil)
        #expect(overflow.asked?.through == nil)
        #expect(PhoneCardDetails.positiveInt(1e30) == nil)
        #expect(PhoneCardDetails.positiveInt(Double(Int.max)) == nil)
        #expect(PhoneCardDetails.positiveInt(.nan) == nil)
        #expect(PhoneCardDetails.positiveInt(.infinity) == nil)
        #expect(PhoneCardDetails.positiveInt(0.5) == nil)
        #expect(PhoneCardDetails.positiveInt(42.0) == 42)
        #expect(PhoneCardDetails.relativeAge(atMs: 1, nowMs: 1e30) == nil)
    }

    @Test func futureDatedCardsAreTreatedAsNowForOrdering() throws {
        let now: Double = 1_735_000_000_000
        let future = try cardOf(#"{"id":"future","taskId":"t1","cardKind":"question","author":"firstmate","title":"Future","body":"<p>x</p>","createdAt":\#(Int64(now + 86_400_000)),"actions":[]}"#)
        let current = try cardOf(#"{"id":"now","taskId":"t1","cardKind":"question","author":"firstmate","title":"Now","body":"<p>x</p>","createdAt":\#(Int64(now)),"actions":[]}"#)
        let older = try cardOf(#"{"id":"older","taskId":"t1","cardKind":"question","author":"firstmate","title":"Older","body":"<p>x</p>","createdAt":\#(Int64(now - 60_000)),"actions":[]}"#)
        let ordered = PhoneConversation.waiting([future, older, current], nowMs: now)
        #expect(ordered.map(\.id) == ["now", "future", "older"])

        let taskJSON = """
        {"id":"t1","key":"global-t1","projectId":"global","parentId":null,"kind":"work","title":"Task","status":"open","createdAt":\(Int64(now)),"blockedBy":[]}
        """
        let task = try JSONDecoder().decode(PhoneTask.self, from: Data(taskJSON.utf8))
        #expect(PhoneBoard.opening(task, in: [future, current, older], canChange: false, nowMs: now) == .card("now"))
    }
}
