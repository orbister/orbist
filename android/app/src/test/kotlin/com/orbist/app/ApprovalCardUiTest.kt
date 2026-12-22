package com.orbist.app

import android.app.Application
import android.content.res.Configuration
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.test.core.app.ApplicationProvider
import com.orbist.kit.JoinedMac
import com.orbist.kit.PhoneJson
import com.orbist.kit.PhoneReach
import com.orbist.kit.PhoneRequest
import com.orbist.kit.PhoneSession
import com.orbist.kit.PhoneWords
import com.orbist.kit.StandInComputer
import com.orbist.kit.get
import com.orbist.kit.text
import com.orbist.kit.whole
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonPrimitive
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import org.robolectric.shadows.ShadowLooper
import java.util.Locale
import java.util.concurrent.TimeUnit

@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(application = Application::class, sdk = [35], qualifiers = "w360dp-h720dp-xxhdpi")
class ApprovalCardUiTest {
    @get:Rule val compose = createComposeRule()

    private val context: Application = ApplicationProvider.getApplicationContext()
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    private val mac = JoinedMac(listOf("192.168.1.20:47623"), "a".repeat(43), "phone-1", "Studio")

    @Before fun words() { PhoneWords.source = ResourceWords(context.resources, context.packageName) }
    @After fun end() = scope.cancel()

    private fun until(condition: () -> Boolean) = compose.waitUntil(5_000) {
        ShadowLooper.idleMainLooper(50, TimeUnit.MILLISECONDS)
        condition()
    }

    private fun approvalCard(id: String, createdAt: Long?): JsonElement = PhoneJson.obj(
        "id" to JsonPrimitive(id),
        "taskId" to JsonPrimitive("t42"),
        "taskKey" to JsonPrimitive("global-t42"),
        "projectId" to JsonPrimitive("global"),
        "taskTitle" to JsonPrimitive("Choose pairing scope"),
        "cardKind" to JsonPrimitive("approval"),
        "author" to JsonPrimitive("firstmate"),
        "title" to JsonPrimitive("Approve on Studio: Choose pairing scope"),
        "body" to JsonPrimitive("<p>Run command</p>"),
        "createdAt" to (createdAt?.let { JsonPrimitive(it) } ?: kotlinx.serialization.json.JsonNull),
        "actions" to JsonArray(emptyList()),
        "replies" to JsonPrimitive(false),
        "approvalOnlyOnComputer" to JsonPrimitive(true),
        "computer" to JsonPrimitive("Studio"),
        "lead" to JsonPrimitive("Command revision changed. Always is unavailable"),
        "leadTruncatedBytes" to JsonPrimitive(123),
        "command" to JsonPrimitive("git push"),
        "risk" to JsonPrimitive("secrets"),
        "folder" to JsonPrimitive("/work/orbist"),
    )

    private fun showCards(cards: List<JsonElement>) {
        val computer = StandInComputer()
        val session = PhoneSession(mac, { computer }, scope, appVersion = "1.0.0", decoding = Dispatchers.Main)
        val home = PhoneHome(context, scope, "1.0.0")
        session.start()
        until { computer.sent.isNotEmpty() }
        computer.welcome(0, "reload", changes = listOf(PhoneSession.WORKSPACE_V1_CHANGE), orbistPairingId = "pair-1")
        until { computer.invokes.size >= 7 }
        computer.answer(cards = JsonArray(cards))
        until { session.reach.value == PhoneReach.InReach }

        compose.setContent { PhoneLook(dark = false) { HomeScreen(home, session) } }
        compose.waitForIdle()
    }

    @Test fun approvalCardNodeUsesStrictAccessibilityOrderAndRendersNoTextField() {
        val cardId = "t42-approval-0"
        val fiveMinAgo = System.currentTimeMillis() - 310_000L
        showCards(listOf(approvalCard(cardId, fiveMinAgo)))

        val titleNode = compose.onNodeWithTag("card-title").fetchSemanticsNode()
        assertEquals(
            listOf("Choose pairing scope, Attention, 5m ago"),
            titleNode.config.getOrNull(SemanticsProperties.ContentDescription),
        )
        compose.onNodeWithText("Command revision changed. Always is unavailable").assertExists()
        compose.onNodeWithTag("approval-lead-truncated").assertExists()
        compose.onNodeWithText("· \u2068Studio\u2069").assertExists()
        compose.onNodeWithText("· \u2068/work/orbist\u2069").assertExists()
        compose.onNodeWithTag("approval-readonly-body").assertIsDisplayed()
        compose.onNodeWithTag("card-reply").assertDoesNotExist()
        compose.onAllNodes(
            hasSetTextAction() and hasAnyAncestor(hasTestTag("card-$cardId")),
        ).assertCountEquals(0)

        // Conversation Cards tile also exposes the real node label in strict order.
        compose.onNodeWithTag("open-conversation").performClick()
        compose.waitForIdle()
        compose.onNodeWithTag("conversation-show-cards").performClick()
        compose.waitForIdle()
        val tileNode = compose.onNodeWithTag("conversation-tile-$cardId", useUnmergedTree = false)
            .fetchSemanticsNode()
        assertEquals(
            listOf("Choose pairing scope, Attention, 5m ago"),
            tileNode.config.getOrNull(SemanticsProperties.ContentDescription),
        )
    }

    @Test fun approvalCardWithoutTimeOmitsAgeOnRealNode() {
        val cardId = "t42-approval-notime"
        showCards(listOf(approvalCard(cardId, createdAt = null)))

        val titleNode = compose.onNodeWithTag("card-title").fetchSemanticsNode()
        assertEquals(
            listOf("Choose pairing scope, Attention"),
            titleNode.config.getOrNull(SemanticsProperties.ContentDescription),
        )
    }

    @Test fun arabicApprovalTitlesIsolateComputerNameAndTaskTitle() {
        val config = Configuration(context.resources.configuration).apply {
            setLocale(Locale.forLanguageTag("ar"))
        }
        val arabic = context.createConfigurationContext(config)
        val withTask = arabic.getString(R.string.approval_card_title_with_task, "Studio", "Fix bug")
        val noTask = arabic.getString(R.string.approval_card_title_no_task, "Studio")
        assertTrue("Expected FSI/PDI around computer name: $withTask", withTask.contains("\u2068Studio\u2069"))
        assertTrue("Expected FSI/PDI around task title: $withTask", withTask.contains("\u2068Fix bug\u2069"))
        assertTrue("Expected FSI/PDI around computer name: $noTask", noTask.contains("\u2068Studio\u2069"))
    }
}
