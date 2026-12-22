package com.orbist.kit

import kotlinx.serialization.json.Json
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class PhoneCardDetailsTest {
    private fun cardOf(json: String): PhoneCard =
        PhoneCard.read(Json.parseToJsonElement(json))

    @Test
    fun missingZeroNegativeAndFutureTimesAreHandledSafely() {
        val missing = cardOf("""{"id":"c1","taskId":"t1","author":"firstmate","title":"Task","body":"<p>x</p>","actions":[]}""")
        assertNull(missing.createdAtMs)
        assertNull(PhoneCardDetails.validTimestampMs(null))
        assertNull(PhoneCardDetails.relativeAge(missing.createdAtMs, nowMs = 1_735_000_000_000L))

        val zero = cardOf("""{"id":"c2","taskId":"t1","author":"firstmate","title":"Task","body":"<p>x</p>","createdAt":0,"actions":[]}""")
        assertNull(zero.createdAtMs)
        assertNull(PhoneCardDetails.validTimestampMs(0.0))
        assertNull(PhoneCardDetails.relativeAge(zero.createdAtMs, nowMs = 1_735_000_000_000L))

        val negative = cardOf("""{"id":"c3","taskId":"t1","author":"firstmate","title":"Task","body":"<p>x</p>","createdAt":-500,"actions":[]}""")
        assertNull(negative.createdAtMs)
        assertNull(PhoneCardDetails.validTimestampMs(Double.NaN))
        assertNull(PhoneCardDetails.validTimestampMs(Double.POSITIVE_INFINITY))

        val now = 1_735_000_000_000L
        assertEquals("Just now", PhoneCardDetails.relativeAge(now - 20_000L, now))
        assertEquals("5m ago", PhoneCardDetails.relativeAge(now - 300_000L, now))
        assertEquals("2h ago", PhoneCardDetails.relativeAge(now - 7_200_000L, now))
        assertEquals("3d ago", PhoneCardDetails.relativeAge(now - 259_200_000L, now))

        val futureMs = now + 86_400_000L
        val future = cardOf("""{"id":"c4","taskId":"t1","author":"firstmate","title":"Task","body":"<p>x</p>","createdAt":$futureMs,"actions":[]}""")
        assertEquals(futureMs, future.createdAtMs)
        assertTrue(PhoneCardDetails.isFuture(futureMs, now))
        assertNull(PhoneCardDetails.relativeAge(futureMs, now))
    }

    @Test
    fun approvalCardDisablesRepliesReadsMetadataAndPreservesLongCommands() {
        val longCommand = (1..200).joinToString("\\n") { "echo line-$it" }
        val expectedCommand = (1..200).joinToString("\n") { "echo line-$it" }
        val approval = cardOf(
            """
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
              "command": "$longCommand",
              "risk": "secrets",
              "folder": "/work/orbist"
            }
            """.trimIndent(),
        )
        assertTrue(approval.isApprovalOnlyOnComputer)
        assertFalse(approval.takesReplies)
        assertEquals("attention", PhoneConversation.presentation(approval))
        assertEquals("global-t1", approval.taskKey)
        assertEquals("Choose pairing scope", approval.taskTitle)
        assertEquals("Studio", PhoneCardDetails.computerName(approval, fallback = "Laptop"))
        assertEquals(expectedCommand, PhoneCardDetails.commandText(approval.approvalCommand))
        assertEquals("/work/orbist", approval.approvalFolder)

        val risk = PhoneCardDetails.riskOf(approval.approvalRisk)
        assertEquals(PhoneCardDetails.Risk.SECRETS, risk)
        assertTrue(risk.urgent)
        assertEquals("Reads secrets", PhoneCardDetails.riskLabel(risk))
    }

    @Test
    fun legacyApprovalWithoutCardKindStillBlocksRepliesAndShowsMissingFallbacks() {
        val legacy = cardOf(
            """{"id":"c-old","taskId":"t1","author":"firstmate","title":"Approval","body":"<p>wait</p>","createdAt":0,"actions":[]}""",
        )
        assertTrue(legacy.isApprovalOnlyOnComputer)
        assertFalse(legacy.takesReplies)
        assertNull(legacy.createdAtMs)
        assertEquals("attention", PhoneConversation.presentation(legacy))
        assertEquals("Command not provided", PhoneCardDetails.commandText(legacy.approvalCommand))
        assertEquals("Risk unknown", PhoneCardDetails.riskLabel(PhoneCardDetails.riskOf(legacy.approvalRisk)))
        assertEquals("Studio", PhoneCardDetails.computerName(legacy, fallback = "Studio"))
    }

    @Test
    fun riskClassificationAndAccessibilityOrder() {
        assertFalse(PhoneCardDetails.riskOf("read-only").urgent)
        assertFalse(PhoneCardDetails.riskOf("writes").urgent)
        assertTrue(PhoneCardDetails.riskOf("network").urgent)
        assertTrue(PhoneCardDetails.riskOf("secrets").urgent)
        assertFalse(PhoneCardDetails.riskOf(null).urgent)

        assertEquals(
            "Choose pairing scope, Attention, 5m ago",
            PhoneCardDetails.accessibilityLabel("Choose pairing scope", "Attention", "5m ago"),
        )
        assertEquals(
            "Choose pairing scope, Attention",
            PhoneCardDetails.accessibilityLabel("Choose pairing scope", "Attention", null),
        )
    }

    @Test
    fun cardKindDrivesPresentationEvenWithEmptyActions() {
        val question = cardOf(
            """{"id":"q1","taskId":"t1","cardKind":"question","taskTitle":"Pick color","author":"firstmate","title":"Pick color","body":"<p>Blue or green?</p>","createdAt":1735000000000,"actions":[]}""",
        )
        assertEquals("decision", PhoneConversation.presentation(question))
        assertTrue(question.takesReplies)

        val outcome = cardOf(
            """{"id":"o1","taskId":"t2","cardKind":"outcome","outcome":"done","taskTitle":"Restore tab history","author":"firstmate","title":"Restore tab history · Done","body":"<p>Done</p>","createdAt":1735000000000,"actions":[]}""",
        )
        assertEquals("note", PhoneConversation.presentation(outcome))
        assertEquals("done", outcome.outcome)
    }

    @Test
    fun truncatedCommandAndFolderCountsAreReadWithoutHiding() {
        val truncated = cardOf(
            """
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
            """.trimIndent(),
        )
        assertEquals(1_015_808L, truncated.approvalCommandTruncatedBytes)
        assertEquals(512L, truncated.approvalFolderTruncatedBytes)

        val untrimmed = cardOf(
            """{"id":"t9/approval/1","taskId":"t9","cardKind":"approval","author":"firstmate","title":"Approval","body":"<p>x</p>","createdAt":0,"actions":[],"commandTruncatedBytes":0,"folderTruncatedBytes":-5}""",
        )
        assertNull(untrimmed.approvalCommandTruncatedBytes)
        assertNull(untrimmed.approvalFolderTruncatedBytes)
    }

    @Test
    fun overflowingNumbersUseCheckedConversionWithoutCrashingOrSaturating() {
        val overflow = cardOf(
            """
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
              "folderTruncatedBytes": 1e308
            }
            """.trimIndent(),
        )
        assertNull(overflow.createdAtMs)
        assertNull(overflow.approvalCommandTruncatedBytes)
        assertNull(overflow.approvalFolderTruncatedBytes)
        assertNull(PhoneCardDetails.positiveLong(1e30))
        assertNull(PhoneCardDetails.positiveLong(Long.MAX_VALUE.toDouble()))
        assertNull(PhoneCardDetails.positiveLong(Double.NaN))
        assertNull(PhoneCardDetails.positiveLong(Double.POSITIVE_INFINITY))
        assertNull(PhoneCardDetails.positiveLong(0.5))
        assertEquals(42L, PhoneCardDetails.positiveLong(42.0))
    }

    @Test
    fun futureDatedCardsAreTreatedAsNowForOrdering() {
        val now = 1_735_000_000_000L
        val future = cardOf(
            """{"id":"future","taskId":"t1","cardKind":"question","author":"firstmate","title":"Future","body":"<p>x</p>","createdAt":${now + 86_400_000L},"actions":[]}""",
        )
        val current = cardOf(
            """{"id":"now","taskId":"t1","cardKind":"question","author":"firstmate","title":"Now","body":"<p>x</p>","createdAt":$now,"actions":[]}""",
        )
        val older = cardOf(
            """{"id":"older","taskId":"t1","cardKind":"question","author":"firstmate","title":"Older","body":"<p>x</p>","createdAt":${now - 60_000L},"actions":[]}""",
        )
        val ordered = PhoneConversation.waiting(listOf(future, older, current), nowMs = now)
        assertEquals(listOf("now", "future", "older"), ordered.map { it.id })

        val task = PhoneTask.read(
            Json.parseToJsonElement(
                """{"id":"t1","key":"global-t1","projectId":"global","parentId":null,"kind":"work","title":"Task","status":"open","createdAt":$now,"blockedBy":[]}""",
            ),
        )
        assertEquals(
            PhoneRowOpening.card("now"),
            PhoneBoard.opening(task, listOf(future, current, older), canChange = false, nowMs = now),
        )
    }
}
