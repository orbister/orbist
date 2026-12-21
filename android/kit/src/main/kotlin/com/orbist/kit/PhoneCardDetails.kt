package com.orbist.kit

/**
 * Pure presentation helpers for real task-backed phone cards (#351, #347).
 * Kept in `kit` so unit tests cover missing, zero, future times, long commands,
 * risk classification, and accessibility ordering without needing an emulator.
 */
object PhoneCardDetails {
    /** Canonical risk classification for read-only approval display. */
    enum class Risk(val urgent: Boolean) {
        READ_ONLY(urgent = false),
        WRITES(urgent = false),
        NETWORK(urgent = true),
        SECRETS(urgent = true),
        UNKNOWN(urgent = false),
    }

    /** Normalized risk class from wire string. */
    fun riskOf(raw: String?): Risk = when (raw?.trim()?.lowercase()) {
        "read-only" -> Risk.READ_ONLY
        "writes" -> Risk.WRITES
        "network" -> Risk.NETWORK
        "secrets" -> Risk.SECRETS
        else -> Risk.UNKNOWN
    }

    /** Human-readable English fallback for risk labels (app UI passes localized strings). */
    fun riskLabel(risk: Risk): String = when (risk) {
        Risk.READ_ONLY -> "Reads only"
        Risk.WRITES -> "Writes files"
        Risk.NETWORK -> "Uses the network"
        Risk.SECRETS -> "Reads secrets"
        Risk.UNKNOWN -> "Risk unknown"
    }

    /**
     * Returns the command text to display, or [fallback] when absent/blank.
     * Long commands are never truncated here; the UI renders them in a scrollable box.
     */
    fun commandText(raw: String?, fallback: String = "Command not provided"): String =
        raw?.takeIf { it.isNotBlank() } ?: fallback

    /** Returns the computer name from the card, falling back to the paired session name. */
    fun computerName(card: PhoneCard, fallback: String): String =
        card.approvalComputer?.takeIf { it.isNotBlank() }
            ?: fallback.trim().ifEmpty { "computer" }

    /**
     * Returns a valid epoch-millisecond timestamp for formatting, or null for missing,
     * zero, negative, or non-finite values.
     */
    fun validTimestampMs(raw: Double?): Long? =
        raw?.takeIf { it.isFinite() && it > 0.0 }?.toLong()

    /**
     * Returns true when [atMs] lies strictly in the future relative to [nowMs].
     * UI uses this to show a concrete date/time instead of a negative relative age.
     */
    fun isFuture(atMs: Long, nowMs: Long): Boolean = atMs > nowMs

    /**
     * Formats relative age for past/present timestamps, or returns null when the
     * timestamp is missing, zero, negative, or in the future (caller falls back to
     * concrete date formatting for future timestamps and hides missing/zero).
     */
    fun relativeAge(
        atMs: Long?,
        nowMs: Long,
        justNow: String = "Just now",
        minutes: (Long) -> String = { "${it}m ago" },
        hours: (Long) -> String = { "${it}h ago" },
        days: (Long) -> String = { "${it}d ago" },
    ): String? {
        if (atMs == null || atMs <= 0L || atMs > nowMs) return null
        val diffSeconds = (nowMs - atMs) / 1000L
        return when {
            diffSeconds < 60L -> justNow
            diffSeconds < 3600L -> minutes(diffSeconds / 60L)
            diffSeconds < 86_400L -> hours(diffSeconds / 3600L)
            else -> days(diffSeconds / 86_400L)
        }
    }

    /**
     * Builds the screen-reader label in strict order: task title, kind, and age.
     * Omits age when unavailable (missing or zero time).
     */
    fun accessibilityLabel(
        taskTitle: String,
        kind: String,
        age: String?,
    ): String = buildList {
        val t = taskTitle.trim()
        if (t.isNotEmpty()) add(t)
        val k = kind.trim()
        if (k.isNotEmpty()) add(k)
        val a = age?.trim().orEmpty()
        if (a.isNotEmpty()) add(a)
    }.joinToString(", ")

    /** Returns the primary task title for accessibility and headers. */
    fun displayTaskTitle(card: PhoneCard): String =
        card.taskTitle ?: card.title
}
