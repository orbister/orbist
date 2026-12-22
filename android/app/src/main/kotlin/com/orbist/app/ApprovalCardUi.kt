package com.orbist.app

import android.content.Context
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import com.orbist.kit.PhoneCard
import com.orbist.kit.PhoneCardDetails
import com.orbist.kit.PhoneConversation
import com.orbist.kit.PhoneFormats
import com.orbist.kit.PhoneMessages
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle

internal object ApprovalCardStrings {
    fun title(context: Context, card: PhoneCard, sessionComputer: String): String {
        val title = baseTitle(context, card, sessionComputer)
        val field = if ((card.isApprovalOnlyOnComputer || card.cardKind == "outcome") && card.taskTitle != null) "taskTitle" else "title"
        val omitted = card.truncatedBytes(field) ?: return title
        return "$title · ${notice(context, omitted)}"
    }

    fun notice(context: Context, bytes: Long): String = context.getString(
        R.string.approval_card_truncated_bytes,
        java.text.NumberFormat.getIntegerInstance(PhoneFormats.locale).format(bytes),
    )

    private fun baseTitle(context: Context, card: PhoneCard, sessionComputer: String): String {
        if (card.isApprovalOnlyOnComputer) {
            val host = PhoneCardDetails.computerName(card, sessionComputer)
            val task = card.taskTitle?.takeIf { it.isNotBlank() }
            return if (task != null) {
                context.getString(R.string.approval_card_title_with_task, host, task)
            } else {
                context.getString(R.string.approval_card_title_no_task, host)
            }
        }
        if (card.cardKind == "outcome") {
            val task = card.taskTitle?.takeIf { it.isNotBlank() } ?: return card.title
            val result = when (card.outcome) {
                "done" -> context.getString(R.string.card_outcome_done)
                "failed" -> context.getString(R.string.card_outcome_failed)
                else -> return task
            }
            return "$task · $result"
        }
        return card.title
    }

    fun kindWord(context: Context, card: PhoneCard): String = when (PhoneConversation.presentation(card)) {
        "attention" -> PhoneMessages.`uiCardKindAttention`()
        "decision" -> PhoneMessages.`uiCardKindDecision`()
        else -> PhoneMessages.`uiCardKindNote`()
    }

    fun riskLabel(context: Context, risk: PhoneCardDetails.Risk): String = when (risk) {
        PhoneCardDetails.Risk.READ_ONLY -> context.getString(R.string.approval_card_risk_read_only)
        PhoneCardDetails.Risk.WRITES -> context.getString(R.string.approval_card_risk_writes)
        PhoneCardDetails.Risk.NETWORK -> context.getString(R.string.approval_card_risk_network)
        PhoneCardDetails.Risk.SECRETS -> context.getString(R.string.approval_card_risk_secrets)
        PhoneCardDetails.Risk.UNKNOWN -> context.getString(R.string.approval_card_risk_unknown)
    }

    fun ageText(context: Context, atMs: Long?, nowMs: Long = System.currentTimeMillis()): String? {
        if (atMs == null || atMs <= 0L) return null
        if (PhoneCardDetails.isFuture(atMs, nowMs)) {
            return runCatching {
                val date = Instant.ofEpochMilli(atMs).atZone(ZoneId.systemDefault()).toLocalDate()
                val formattedDate = DateTimeFormatter.ofLocalizedDate(FormatStyle.MEDIUM)
                    .withLocale(PhoneFormats.locale)
                    .format(date)
                "$formattedDate ${PhoneFormats.time(atMs.toDouble())}"
            }.getOrNull()
        }
        return PhoneCardDetails.relativeAge(
            atMs = atMs,
            nowMs = nowMs,
            justNow = context.getString(R.string.card_time_just_now),
            minutes = { context.getString(R.string.card_time_minutes_ago, it.toInt()) },
            hours = { context.getString(R.string.card_time_hours_ago, it.toInt()) },
            days = { context.getString(R.string.card_time_days_ago, it.toInt()) },
        )
    }

    /** Strict TalkBack order: task title, kind, and age. */
    fun accessibilityLabel(context: Context, card: PhoneCard, nowMs: Long = System.currentTimeMillis()): String =
        PhoneCardDetails.accessibilityLabel(
            taskTitle = PhoneCardDetails.displayTaskTitle(card),
            kind = kindWord(context, card),
            age = ageText(context, card.createdAtMs, nowMs),
        )
}

/**
 * Read-only approval body shown on phones (#351, #347).
 * Shows the command (or "Command not provided"), risk in words (with icon + warning tint
 * for network/secrets), computer name, folder, and the desktop-only explanation.
 * Never renders a reply input or approval button.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun ApprovalOnlyBody(card: PhoneCard, sessionComputer: String) {
    val context = LocalContext.current
    val palette = LocalPalette.current
    val risk = PhoneCardDetails.riskOf(card.approvalRisk)
    val riskText = ApprovalCardStrings.riskLabel(context, risk)
    val computer = PhoneCardDetails.computerName(card, sessionComputer)
    val command = PhoneCardDetails.commandText(
        card.approvalCommand,
        fallback = context.getString(R.string.approval_card_command_missing),
    )
    val cmdShape = RoundedCornerShape(PhoneTheme.controlRadius)
    Column(
        Modifier
            .fillMaxWidth()
            .padding(horizontal = PhoneTheme.space4, vertical = PhoneTheme.space2)
            .testTag("approval-readonly-body"),
        verticalArrangement = Arrangement.spacedBy(PhoneTheme.space3),
    ) {
        card.approvalLead?.let { Text(it, style = PhoneFonts.callout, color = palette.text) }
        for (field in listOf("lead", "computer", "risk")) {
            card.truncatedBytes(field)?.let { hidden ->
                Text(
                    ApprovalCardStrings.notice(context, hidden),
                    style = PhoneFonts.caption,
                    color = palette.warning,
                    modifier = Modifier.testTag("approval-$field-truncated"),
                )
            }
        }
        Box(
            Modifier
                .fillMaxWidth()
                .heightIn(max = 180.dp)
                .clip(cmdShape)
                .background(palette.surface)
                .border(1.dp, palette.line, cmdShape)
                .verticalScroll(rememberScrollState())
                .padding(PhoneTheme.space3)
                .testTag("approval-command-box"),
        ) {
            SelectionContainer {
                Text(
                    command,
                    style = PhoneFonts.mono,
                    color = palette.text,
                )
            }
        }
        card.approvalCommandTruncatedBytes?.let { hidden ->
            Text(
                context.getString(R.string.approval_card_truncated_bytes, java.text.NumberFormat.getIntegerInstance(PhoneFormats.locale).format(hidden)),
                style = PhoneFonts.caption,
                color = palette.warning,
                modifier = Modifier.testTag("approval-command-truncated"),
            )
        }
        FlowRow(
            horizontalArrangement = Arrangement.spacedBy(PhoneTheme.space2),
            verticalArrangement = Arrangement.spacedBy(4.dp),
            modifier = Modifier.testTag("approval-meta-line"),
        ) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                if (risk.urgent) {
                    Icon(
                        PhoneIcons.warning,
                        contentDescription = null,
                        tint = palette.warning,
                        modifier = Modifier.size(14.dp),
                    )
                }
                Text(
                    riskText,
                    style = PhoneFonts.caption,
                    color = if (risk.urgent) palette.warning else palette.secondary,
                )
            }
            Text("· \u2068$computer\u2069", style = PhoneFonts.caption, color = palette.secondary)
            card.approvalFolder?.let { folder ->
                Text("· \u2068$folder\u2069", style = PhoneFonts.caption, color = palette.secondary)
            }
        }
        card.approvalFolderTruncatedBytes?.let { hidden ->
            Text(
                context.getString(R.string.approval_card_truncated_bytes, java.text.NumberFormat.getIntegerInstance(PhoneFormats.locale).format(hidden)),
                style = PhoneFonts.caption,
                color = palette.warning,
                modifier = Modifier.testTag("approval-folder-truncated"),
            )
        }
        Text(
            context.getString(R.string.approval_card_desktop_only),
            style = PhoneFonts.callout,
            color = palette.secondary,
            modifier = Modifier.testTag("approval-desktop-only-note"),
        )
    }
}
