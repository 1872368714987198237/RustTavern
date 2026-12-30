package tt.client.sync

import org.json.JSONObject
import tt.client.model.jsonValueOrNull
import tt.client.model.optStringOrNull

sealed interface StreamFrame {
    data object Started : StreamFrame
    data class Delta(val text: String, val reasoning: String) : StreamFrame
    data class ToolCallRequest(
        val callId: String,
        val name: String,
        val arguments: String,
        val delegated: Boolean,
    ) : StreamFrame
    data class ToolResult(
        val callId: String,
        val name: String,
        val ok: Boolean,
        val content: String,
        val data: Any?,
        val cardKind: String?,
    ) : StreamFrame
    data class RetryScheduled(
        val attempt: Int,
        val maxRetries: Int,
        val delayMs: Long,
        val reason: String,
    ) : StreamFrame
    data class Done(val text: String, val messageIndex: Int?) : StreamFrame
    data class Error(val code: String, val message: String) : StreamFrame
}

internal fun parseFrame(json: String): StreamFrame? = runCatching {
    val o = JSONObject(json)
    fun s(key: String) = o.optString(key)
    when (o.getString("type")) {
        "started" -> StreamFrame.Started
        "delta" -> StreamFrame.Delta(s("text"), s("reasoning"))
        "tool_call_request" -> StreamFrame.ToolCallRequest(
            callId = s("call_id"),
            name = s("name"),
            arguments = s("arguments"),
            delegated = o.optBoolean("delegated", false),
        )
        "tool_result" -> StreamFrame.ToolResult(
            callId = s("call_id"),
            name = s("name"),
            ok = o.optBoolean("ok", false),
            content = s("content"),
            data = o.jsonValueOrNull("data"),
            cardKind = o.optStringOrNull("card_kind"),
        )
        "retry_scheduled" -> StreamFrame.RetryScheduled(
            attempt = o.optInt("attempt", 0),
            maxRetries = o.optInt("max_retries", 0),
            delayMs = o.optLong("delay_ms", 0L),
            reason = s("reason"),
        )
        "done" -> if (o.isNull("message_index")) StreamFrame.Done(s("text"), null)
        else StreamFrame.Done(s("text"), o.getInt("message_index"))
        "error" -> StreamFrame.Error(s("code"), s("message"))
        else -> null
    }
}.getOrNull()
