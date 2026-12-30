package tt.client.sync

/** One complete SSE message; `data` holds the JSON frame and `id` the SSE event id. */
data class SseMessage(val event: String?, val data: String, val id: String? = null)

/**
 * Turns the lines of `GET /api/v1/stream/{id}` and `GET /api/v1/events` into
 * messages. Same rules as the desktop client's parser: blank line dispatches,
 * `data:` lines join with `\n`, `id:` is kept for resumable sync, comment
 * lines are ignored.
 */
class SseParser {
    private var event: String? = null
    private var id: String? = null
    private val data = mutableListOf<String>()

    /** Feeds one line without its ending; returns a message when one is complete. */
    fun pushLine(raw: String): SseMessage? {
        val line = raw.removePrefix("\uFEFF")
        if (line.isEmpty()) return dispatch()
        if (line.startsWith(":")) return null
        val field = line.substringBefore(':')
        val value = line.substringAfter(':', "").removePrefix(" ")
        when (field) {
            "event" -> event = value
            "data" -> data += value
            "id" -> if (!value.contains('\u0000')) id = value
        }
        return null
    }

    /** Flushes a stream that ended without its final blank line. */
    fun finish(): SseMessage? = dispatch()

    private fun dispatch(): SseMessage? {
        if (event == null && data.isEmpty()) return null
        val message = SseMessage(event, data.joinToString("\n"), id)
        event = null
        id = null
        data.clear()
        return message
    }
}
