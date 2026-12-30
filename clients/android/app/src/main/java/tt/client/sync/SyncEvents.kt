package tt.client.sync

import org.json.JSONObject
import tt.client.model.optIntOrNull
import tt.client.model.optLongOrNull
import tt.client.model.optStringOrNull

/** Payload of a global SSE `resource_changed` frame from `GET /api/v1/events`. */
data class ResourceChanged(
    val resource: String,
    val action: String,
    val target: String?,
    val originClientId: String?,
    val timestamp: String?,
    val revision: Long?,
    val generationId: String? = null,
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
        generationId = o.optStringOrNull("generation_id"),
    )
}

/** Payload of an `event: resync` frame: the revision ring no longer covers us. */
data class ResyncNotice(
    val reason: String,
    val currentRevision: Long?,
    val skipped: Int?,
)

fun parseResync(message: SseMessage): ResyncNotice? {
    if (message.event != "resync") return null
    val o = runCatching { JSONObject(message.data) }.getOrNull() ?: return null
    return ResyncNotice(
        reason = o.optString("reason"),
        currentRevision = o.optLongOrNull("current_revision"),
        skipped = o.optIntOrNull("skipped"),
    )
}

/**
 * Whether a `resource_changed` target addresses the currently open chat.
 * Targets are `"{character}/{file}"`; legacy events without a target
 * conservatively refresh the open chat.
 */
fun chatTargetMatches(target: String?, character: String, file: String): Boolean {
    val value = target?.trim().orEmpty()
    if (value.isEmpty()) return true
    return value == "$character/$file" || value == file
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
    WORLD_INFO,
    GROUPS,
    VARIABLES,
    QUICK_REPLIES,
    EXTENSIONS,
}

fun syncSlicesFor(resource: String): Set<SyncSlice> = when (resource.trim().lowercase()) {
    "character", "characters" -> setOf(SyncSlice.CHARACTERS)
    "chat", "chats" -> setOf(SyncSlice.CHATS)
    "chat_message", "chat_messages", "message", "messages" -> setOf(SyncSlice.CHAT_MESSAGES)
    "settings", "setting" -> setOf(SyncSlice.SETTINGS)
    "connections", "connection" -> setOf(SyncSlice.CONNECTIONS)
    "preset", "presets" -> setOf(SyncSlice.PRESETS)
    "backup", "backups" -> setOf(SyncSlice.BACKUPS)
    "worldinfo", "world_info", "world-info" -> setOf(SyncSlice.WORLD_INFO)
    "group", "groups" -> setOf(SyncSlice.GROUPS)
    "variables", "variable" -> setOf(SyncSlice.VARIABLES)
    "quick_replies", "quick_reply", "quick-replies" -> setOf(SyncSlice.QUICK_REPLIES)
    "extensions", "extension" -> setOf(SyncSlice.EXTENSIONS)
    else -> emptySet()
}

const val SYNC_RECONNECT_BASE_MS = 1000L
const val SYNC_RECONNECT_MAX_MS = 30_000L
const val SYNC_RECONNECT_JITTER_RATIO = 0.25

/**
 * Exponential reconnect backoff for `/api/v1/events`: 1s, 2s, 4s ... capped
 * at 30s. [jitter] in `0.0..1.0` adds up to 25% random jitter so many
 * devices do not reconnect in lockstep after a server restart.
 */
internal fun syncReconnectDelayMs(failures: Int, jitter: Double = 0.0): Long {
    val exponent = (failures.coerceAtLeast(1) - 1).coerceAtMost(5)
    val base = (SYNC_RECONNECT_BASE_MS shl exponent).coerceAtMost(SYNC_RECONNECT_MAX_MS)
    val extra = (base * SYNC_RECONNECT_JITTER_RATIO * jitter.coerceIn(0.0, 1.0)).toLong()
    val cap = SYNC_RECONNECT_MAX_MS + (SYNC_RECONNECT_MAX_MS * SYNC_RECONNECT_JITTER_RATIO).toLong()
    return (base + extra).coerceAtMost(cap)
}
