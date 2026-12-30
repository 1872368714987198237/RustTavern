package tt.client.model

enum class Link { CHECKING, ONLINE, OFFLINE }

data class Character(val name: String, val chat: String)

data class ChatSummary(val fileName: String, val messageCount: Int, val preview: String, val date: Long)

/** `reasoning` and tool runs are shown inside the bubble; `swipes` stay on the server. */
data class Message(
    val name: String,
    val isUser: Boolean,
    val isSystem: Boolean,
    val mes: String,
    val messageId: String? = null,
    val model: String? = null,
    val reasoning: String? = null,
    val toolRuns: List<ToolRun> = emptyList(),
) {
    /** Stable Compose key: server `message_id`, or a content fingerprint for legacy rows. */
    val stableKey: String
        get() = messageId?.takeIf { it.isNotBlank() }
            ?: "$name|$isUser|$isSystem|${mes.length}|${mes.hashCode()}"
}

/**
 * A chat window. `tail`/`before` pagination may return only the last page:
 * [offset] is the absolute index of `messages.first()`, [hasMore] says an
 * older page exists, and [chatHash] always hashes the full chat.
 */
data class Chat(
    val fileName: String,
    val characterName: String,
    val userName: String,
    val messages: List<Message>,
    val chatHash: String = "",
    val totalMessages: Int = messages.size,
    val offset: Int = 0,
    val hasMore: Boolean = false,
)

/** The reply being streamed, drawn as the last bubble. `remote` = followed from another device. */
data class Live(
    val generationId: String,
    val text: String = "",
    val reasoning: String = "",
    val toolRuns: List<ToolRun> = emptyList(),
    val remote: Boolean = false,
)

/** Auto-retry countdown announced by a `retry_scheduled` stream frame. */
data class RetryNotice(
    val attempt: Int,
    val maxRetries: Int,
    val delayMs: Long,
    val reason: String,
    val scheduledAtMs: Long,
)

fun retryRemainingMs(notice: RetryNotice, nowMs: Long): Long =
    (notice.delayMs - (nowMs - notice.scheduledAtMs)).coerceAtLeast(0L)
