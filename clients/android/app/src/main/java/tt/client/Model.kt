package tt.client

enum class Link { CHECKING, ONLINE, OFFLINE }

data class Character(val name: String, val chat: String)

data class ChatSummary(val fileName: String, val messageCount: Int, val preview: String, val date: Long)

/** `reasoning` and tool runs are shown inside the bubble; `swipes` stay on the server. */
data class Message(
    val name: String,
    val isUser: Boolean,
    val isSystem: Boolean,
    val mes: String,
    val model: String? = null,
    val reasoning: String? = null,
    val toolRuns: List<ToolRun> = emptyList(),
)

data class Chat(val fileName: String, val characterName: String, val userName: String, val messages: List<Message>)

/** The reply being streamed, drawn as the last bubble. */
data class Live(
    val generationId: String,
    val text: String = "",
    val reasoning: String = "",
    val toolRuns: List<ToolRun> = emptyList(),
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
