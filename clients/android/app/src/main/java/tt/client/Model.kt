package tt.client

import org.json.JSONObject

enum class Link { CHECKING, ONLINE, OFFLINE }

data class Character(val name: String, val chat: String)

data class ChatSummary(val fileName: String, val messageCount: Int, val preview: String, val date: Long)

/** `reasoning` is shown in the collapsible block; `swipes` stay on the server. */
data class Message(
    val name: String,
    val isUser: Boolean,
    val isSystem: Boolean,
    val mes: String,
    val model: String? = null,
    val reasoning: String? = null,
)

data class Chat(val fileName: String, val characterName: String, val userName: String, val messages: List<Message>)

/** The reply being streamed, drawn as the last bubble. */
data class Live(val generationId: String, val text: String = "", val reasoning: String = "")

sealed interface StreamFrame {
    data object Started : StreamFrame
    data class Delta(val text: String, val reasoning: String) : StreamFrame
    data class Done(val text: String, val messageIndex: Int?) : StreamFrame
    data class Error(val code: String, val message: String) : StreamFrame
}

internal fun parseFrame(json: String): StreamFrame? = runCatching {
    val o = JSONObject(json)
    fun s(key: String) = o.optString(key)
    when (o.getString("type")) {
        "started" -> StreamFrame.Started
        "delta" -> StreamFrame.Delta(s("text"), s("reasoning"))
        "done" -> if (o.isNull("message_index")) StreamFrame.Done(s("text"), null)
        else StreamFrame.Done(s("text"), o.getInt("message_index"))
        "error" -> StreamFrame.Error(s("code"), s("message"))
        else -> null
    }
}.getOrNull()
