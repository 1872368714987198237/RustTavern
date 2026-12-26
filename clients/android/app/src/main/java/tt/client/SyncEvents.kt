package tt.client

import org.json.JSONObject

/** Payload of a global SSE `resource_changed` frame from `GET /api/v1/events`. */
data class ResourceChanged(
    val resource: String,
    val action: String,
    val target: String?,
    val originClientId: String?,
    val timestamp: String?,
    val revision: Long?,
)

fun parseResourceChanged(message: SseMessage): ResourceChanged? {
    if (message.event != "resource_changed") return null
    val o = runCatching { JSONObject(message.data) }.getOrNull() ?: return null
    val resource = o.optString("resource").trim()
    if (resource.isEmpty()) return null
    return ResourceChanged(
        resource = resource,
        action = o.optString("action"),
        target = o.optStringOrNull("target"),
        originClientId = o.optStringOrNull("origin_client_id"),
        timestamp = o.optStringOrNull("timestamp"),
        revision = o.optLongOrNull("revision"),
    )
}

/** Local state slices that mirror resources changed on another device. */
enum class SyncSlice {
    CHARACTERS,
    CHATS,
    CHAT_MESSAGES,
    SETTINGS,
    CONNECTIONS,
    PRESETS,
    BACKUPS,
}

fun syncSlicesFor(resource: String): Set<SyncSlice> = when (resource.trim().lowercase()) {
    "character", "characters" -> setOf(SyncSlice.CHARACTERS)
    "chat", "chats" -> setOf(SyncSlice.CHATS)
    "chat_message", "chat_messages", "message", "messages" -> setOf(SyncSlice.CHAT_MESSAGES)
    "settings", "setting" -> setOf(SyncSlice.SETTINGS)
    "connections", "connection" -> setOf(SyncSlice.CONNECTIONS)
    "preset", "presets" -> setOf(SyncSlice.PRESETS)
    "backup", "backups" -> setOf(SyncSlice.BACKUPS)
    else -> emptySet()
}

const val SYNC_RECONNECT_BASE_MS = 1000L
const val SYNC_RECONNECT_MAX_MS = 30_000L

/** Exponential reconnect backoff for `/api/v1/events`: 1s, 2s, 4s ... capped at 30s. */
internal fun syncReconnectDelayMs(failures: Int): Long {
    val exponent = (failures.coerceAtLeast(1) - 1).coerceAtMost(5)
    return (SYNC_RECONNECT_BASE_MS shl exponent).coerceAtMost(SYNC_RECONNECT_MAX_MS)
}
