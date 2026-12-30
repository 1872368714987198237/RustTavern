package tt.client.model

import org.json.JSONArray
import org.json.JSONObject

internal fun JSONObject.optStringOrNull(key: String): String? {
    if (!has(key) || isNull(key)) return null
    val value = optString(key)
    return value.takeIf { it.isNotEmpty() && it != "null" }
}

internal fun JSONObject.optIntOrNull(key: String): Int? =
    if (!has(key) || isNull(key)) null else optInt(key)

internal fun JSONObject.optLongOrNull(key: String): Long? =
    if (!has(key) || isNull(key)) null else optLong(key)

internal fun JSONObject.optBoolOrNull(key: String): Boolean? =
    if (!has(key) || isNull(key)) null else optBoolean(key)

internal fun JSONObject.jsonValueOrNull(key: String): Any? {
    if (!has(key) || isNull(key)) return null
    return when (val value = opt(key)) {
        null, JSONObject.NULL -> null
        else -> value
    }
}

/** Wire reaction modes for widget events (`queue` / `auto` / `silent`). */
enum class ReactionMode(val wire: String, val label: String) {
    QUEUE("queue", "队列"),
    AUTO("auto", "自动"),
    SILENT("silent", "静默");

    companion object {
        fun fromWire(value: String?): ReactionMode =
            entries.firstOrNull { it.wire == value } ?: QUEUE
    }
}

private fun optionalReactionMode(o: JSONObject, key: String): ReactionMode? {
    if (!o.has(key) || o.isNull(key)) return null
    val wire = o.optString(key)
    return ReactionMode.entries.firstOrNull { it.wire == wire }
}

const val REACTION_QUIET_PROMPT = "请结合刚刚发生的互动事件自然回应。"
const val AUTO_REACTION_DELAY_MS = 1500L

val BUILTIN_TOOL_NAMES = listOf("roll_dice", "get_state", "update_state", "recall_chat", "calc")
val REASONING_EFFORTS = listOf("auto", "low", "medium", "high")
val REASONING_LABELS = mapOf(
    "auto" to "自动",
    "low" to "低",
    "medium" to "中",
    "high" to "高",
)

fun parseReasoningEffort(value: String?): String =
    value?.trim()?.lowercase()?.takeIf { it in REASONING_EFFORTS } ?: "auto"

/* ── Dice ─────────────────────────────────────────────────────────────── */

data class DiceTerm(
    val kind: String,
    val expression: String,
    val negative: Boolean,
    val rolls: List<Long>,
    val keptIndices: List<Int>,
    val subtotal: Long,
)

data class DiceRoll(
    val formula: String,
    val normalized: String,
    val label: String?,
    val secret: Boolean,
    val total: Long,
    val terms: List<DiceTerm>,
    val isCriticalSuccess: Boolean,
    val isCriticalFailure: Boolean,
    val dc: Long?,
    val targetUnder: Long?,
    val success: Boolean?,
    val tier: String?,
    val summary: String,
) {
    fun isKept(term: DiceTerm, dieIndex: Int): Boolean =
        term.keptIndices.isEmpty() || dieIndex in term.keptIndices
}

fun parseDiceTerm(o: JSONObject): DiceTerm {
    val rolls = o.optJSONArray("rolls")
    val kept = o.optJSONArray("kept_indices")
    return DiceTerm(
        kind = o.optString("kind"),
        expression = o.optString("expression"),
        negative = o.optBoolean("negative", false),
        rolls = if (rolls == null) emptyList() else (0 until rolls.length()).map { rolls.optLong(it) },
        keptIndices = if (kept == null) emptyList() else (0 until kept.length()).map { kept.optInt(it) },
        subtotal = o.optLong("subtotal", 0L),
    )
}

fun parseDiceRoll(o: JSONObject): DiceRoll {
    val terms = o.optJSONArray("terms")
    return DiceRoll(
        formula = o.optString("formula"),
        normalized = o.optString("normalized").ifEmpty { o.optString("formula") },
        label = o.optStringOrNull("label"),
        secret = o.optBoolean("secret", false),
        total = o.optLong("total", 0L),
        terms = if (terms == null) emptyList() else (0 until terms.length()).mapNotNull { i ->
            terms.optJSONObject(i)?.let(::parseDiceTerm)
        },
        isCriticalSuccess = o.optBoolean("is_critical_success", false),
        isCriticalFailure = o.optBoolean("is_critical_failure", false),
        dc = o.optLongOrNull("dc"),
        targetUnder = o.optLongOrNull("target_under"),
        success = o.optBoolOrNull("success"),
        tier = o.optStringOrNull("tier"),
        summary = o.optString("summary"),
    )
}

data class DiceRollRequest(
    val formula: String,
    val label: String? = null,
    val dc: Long? = null,
    val targetUnder: Long? = null,
    val secret: Boolean? = null,
    val character: String? = null,
    val chat: String? = null,
    val recordEvent: Boolean? = null,
) {
    fun toJson(): JSONObject = JSONObject().put("formula", formula.trim()).apply {
        label?.trim()?.takeIf { it.isNotEmpty() }?.let { put("label", it) }
        dc?.let { put("dc", it) }
        targetUnder?.let { put("target_under", it) }
        secret?.let { put("secret", it) }
        character?.trim()?.takeIf { it.isNotEmpty() }?.let { put("character", it) }
        chat?.trim()?.takeIf { it.isNotEmpty() }?.let { put("chat", it) }
        recordEvent?.let { put("record_event", it) }
    }
}

data class DiceRollResponse(val result: DiceRoll, val widgetEvent: WidgetEvent?)

fun parseDiceRollResponse(o: JSONObject): DiceRollResponse {
    val result = o.optJSONObject("result")?.let(::parseDiceRoll)
        ?: throw IllegalArgumentException("dice roll response is missing result")
    return DiceRollResponse(
        result = result,
        widgetEvent = o.optJSONObject("widget_event")?.let(::parseWidgetEvent),
    )
}

/* ── Widget events & interactive state ─────────────────────────────────── */

data class WidgetEvent(
    val id: String,
    val source: String,
    val event: String,
    val summary: String,
    val statePatch: Any?,
    val reaction: ReactionMode?,
    val createdAt: String,
    val consumed: Boolean,
)

fun parseWidgetEvent(o: JSONObject): WidgetEvent = WidgetEvent(
    id = o.optString("id"),
    source = o.optString("source"),
    event = o.optString("event"),
    summary = o.optString("summary"),
    statePatch = o.jsonValueOrNull("state_patch"),
    reaction = optionalReactionMode(o, "reaction"),
    createdAt = o.optString("created_at"),
    consumed = o.optBoolean("consumed", false),
)

data class StateSnapshot(
    val version: Long,
    val reason: String,
    val source: String,
    val timestamp: String,
    val state: JSONObject,
)

fun parseStateSnapshot(o: JSONObject): StateSnapshot = StateSnapshot(
    version = o.optLong("version", 0L),
    reason = o.optString("reason"),
    source = o.optString("source"),
    timestamp = o.optString("timestamp"),
    state = o.optJSONObject("state") ?: JSONObject(),
)

data class InteractiveState(
    val state: JSONObject,
    val version: Long,
    val reactionMode: ReactionMode,
    val history: List<StateSnapshot>,
    val widgetEvents: List<WidgetEvent>,
) {
    val pendingEvents: List<WidgetEvent>
        get() = widgetEvents.filter { !it.consumed }

    fun withConsumed(ids: Set<String>): InteractiveState = copy(
        widgetEvents = widgetEvents.map { event ->
            if (event.id in ids) event.copy(consumed = true) else event
        },
    )
}

fun emptyInteractiveState(): InteractiveState =
    InteractiveState(JSONObject(), 0L, ReactionMode.QUEUE, emptyList(), emptyList())

fun parseInteractiveState(o: JSONObject): InteractiveState {
    val history = o.optJSONArray("history")
    val events = o.optJSONArray("widget_events")
    return InteractiveState(
        state = o.optJSONObject("state") ?: JSONObject(),
        version = o.optLong("version", 0L),
        reactionMode = ReactionMode.fromWire(o.optString("reaction_mode")),
        history = if (history == null) emptyList() else (0 until history.length()).mapNotNull { i ->
            history.optJSONObject(i)?.let(::parseStateSnapshot)
        },
        widgetEvents = if (events == null) emptyList() else (0 until events.length()).mapNotNull { i ->
            events.optJSONObject(i)?.let(::parseWidgetEvent)
        },
    )
}

data class WidgetEventsResponse(val reactionMode: ReactionMode, val events: List<WidgetEvent>)

fun parseWidgetEventsResponse(o: JSONObject): WidgetEventsResponse {
    val events = o.optJSONArray("events")
    return WidgetEventsResponse(
        reactionMode = ReactionMode.fromWire(o.optString("reaction_mode")),
        events = if (events == null) emptyList() else (0 until events.length()).mapNotNull { i ->
            events.optJSONObject(i)?.let(::parseWidgetEvent)
        },
    )
}

data class StatePatchRequest(
    val character: String,
    val chat: String,
    val patch: JSONObject? = null,
    val reason: String? = null,
    val source: String? = null,
    val reactionMode: ReactionMode? = null,
) {
    fun toJson(): JSONObject = JSONObject().put("character", character).put("chat", chat).apply {
        patch?.let { put("patch", it) }
        reason?.trim()?.takeIf { it.isNotEmpty() }?.let { put("reason", it) }
        source?.trim()?.takeIf { it.isNotEmpty() }?.let { put("source", it) }
        reactionMode?.let { put("reaction_mode", it.wire) }
    }
}

data class WidgetEventRecordRequest(
    val character: String,
    val chat: String,
    val source: String,
    val event: String,
    val summary: String = "",
    val statePatch: JSONObject? = null,
    val reaction: ReactionMode? = null,
) {
    fun toJson(): JSONObject = JSONObject()
        .put("character", character)
        .put("chat", chat)
        .put("source", source)
        .put("event", event)
        .put("summary", summary)
        .apply {
            statePatch?.let { put("state_patch", it) }
            reaction?.let { put("reaction", it.wire) }
        }
}

data class WidgetEventRecordResponse(
    val event: WidgetEvent,
    val effectiveReaction: ReactionMode,
    val state: InteractiveState,
)

fun parseWidgetEventRecordResponse(o: JSONObject): WidgetEventRecordResponse {
    val event = o.optJSONObject("event")?.let(::parseWidgetEvent)
        ?: throw IllegalArgumentException("widget event response is missing event")
    val state = o.optJSONObject("state")?.let(::parseInteractiveState)
        ?: throw IllegalArgumentException("widget event response is missing state")
    return WidgetEventRecordResponse(
        event = event,
        effectiveReaction = ReactionMode.fromWire(o.optString("effective_reaction")),
        state = state,
    )
}

data class WidgetEventsConsumeResponse(val consumed: List<WidgetEvent>, val remainingPending: Int)

fun parseWidgetEventsConsumeResponse(o: JSONObject): WidgetEventsConsumeResponse {
    val consumed = o.optJSONArray("consumed")
    return WidgetEventsConsumeResponse(
        consumed = if (consumed == null) emptyList() else (0 until consumed.length()).mapNotNull { i ->
            consumed.optJSONObject(i)?.let(::parseWidgetEvent)
        },
        remainingPending = o.optInt("remaining_pending", 0),
    )
}

/* ── Tool runs ─────────────────────────────────────────────────────────── */

data class ToolRun(
    val callId: String,
    val name: String,
    val arguments: String,
    val ok: Boolean,
    val content: String,
    val data: Any?,
    val cardKind: String?,
    val pending: Boolean = false,
    val delegated: Boolean = false,
)

fun parsePersistedToolRuns(raw: Any?): List<ToolRun> {
    val array = raw as? JSONArray ?: return emptyList()
    val runs = mutableListOf<ToolRun>()
    for (i in 0 until array.length()) {
        val item = array.optJSONObject(i) ?: continue
        val name = item.optString("name")
        if (name.isEmpty()) continue
        runs += ToolRun(
            callId = item.optString("call_id"),
            name = name,
            arguments = item.optString("arguments"),
            ok = item.optBoolOrNull("ok") ?: true,
            content = item.optString("content"),
            data = item.jsonValueOrNull("data"),
            cardKind = item.optStringOrNull("card_kind"),
            pending = false,
            delegated = name !in BUILTIN_TOOL_NAMES,
        )
    }
    return runs
}

fun diceRollFromData(data: Any?): DiceRoll? {
    val obj = data as? JSONObject ?: return null
    if (!obj.has("formula") || obj.optString("formula").isEmpty()) return null
    if (!obj.has("total") || obj.optJSONArray("terms") == null) return null
    return runCatching { parseDiceRoll(obj) }.getOrNull()
}

data class ToolResultSubmitRequest(
    val callId: String,
    val ok: Boolean,
    val content: String,
    val data: Any? = null,
    val cardKind: String? = null,
) {
    fun toJson(): JSONObject = JSONObject()
        .put("call_id", callId)
        .put("ok", ok)
        .put("content", content)
        .put("data", data ?: JSONObject.NULL)
        .apply {
            cardKind?.let { put("card_kind", it) }
        }
}

/* ── Connections (Wave A) ──────────────────────────────────────────────── */

data class ConnectionProfile(
    val id: String,
    val name: String,
    val format: String,
    val url: String,
    val model: String,
    val reverseProxy: String?,
    val secretId: String?,
    val reasoningEffort: String?,
    val showThoughts: Boolean?,
    val modelsCache: List<String>,
)

fun parseConnectionProfile(o: JSONObject): ConnectionProfile {
    val cache = o.optJSONArray("models_cache")
    return ConnectionProfile(
        id = o.optString("id"),
        name = o.optString("name"),
        format = o.optString("format"),
        url = o.optString("url"),
        model = o.optString("model"),
        reverseProxy = o.optStringOrNull("reverse_proxy"),
        secretId = o.optStringOrNull("secret_id"),
        reasoningEffort = o.optStringOrNull("reasoning_effort"),
        showThoughts = o.optBoolOrNull("show_thoughts"),
        modelsCache = if (cache == null) emptyList() else (0 until cache.length())
            .map { cache.optString(it) }
            .filter { it.isNotBlank() },
    )
}

data class ActiveConnection(
    val source: String,
    val format: String,
    val url: String,
    val reverseProxy: String,
    val model: String,
    val secretId: String?,
    val preset: String?,
    val reasoningEffort: String?,
    val showThoughts: Boolean?,
)

fun parseActiveConnection(o: JSONObject): ActiveConnection = ActiveConnection(
    source = o.optString("source"),
    format = o.optString("format"),
    url = o.optString("url"),
    reverseProxy = o.optString("reverse_proxy"),
    model = o.optString("model"),
    secretId = o.optStringOrNull("secret_id"),
    preset = o.optStringOrNull("preset"),
    reasoningEffort = o.optStringOrNull("reasoning_effort"),
    showThoughts = o.optBoolOrNull("show_thoughts"),
)

data class ConnectionsOverview(
    val activeProfileId: String?,
    val active: ActiveConnection,
    val profiles: List<ConnectionProfile>,
)

fun parseConnectionsOverview(o: JSONObject): ConnectionsOverview {
    val profiles = o.optJSONArray("profiles")
    val active = o.optJSONObject("active")?.let(::parseActiveConnection)
        ?: throw IllegalArgumentException("connections response is missing active")
    return ConnectionsOverview(
        activeProfileId = o.optStringOrNull("active_profile_id"),
        active = active,
        profiles = if (profiles == null) emptyList() else (0 until profiles.length()).mapNotNull { i ->
            profiles.optJSONObject(i)?.let(::parseConnectionProfile)
        },
    )
}

data class QuickSwitchRequest(
    val profileId: String? = null,
    val model: String? = null,
    val preset: String? = null,
    val reasoningEffort: String? = null,
    val showThoughts: Boolean? = null,
) {
    fun toJson(): JSONObject = JSONObject().apply {
        profileId?.trim()?.takeIf { it.isNotEmpty() }?.let { put("profile_id", it) }
        model?.trim()?.takeIf { it.isNotEmpty() }?.let { put("model", it) }
        preset?.trim()?.takeIf { it.isNotEmpty() }?.let { put("preset", it) }
        reasoningEffort?.trim()?.takeIf { it.isNotEmpty() }?.let { put("reasoning_effort", it) }
        showThoughts?.let { put("show_thoughts", it) }
    }
}

/* ── Assistant topics ──────────────────────────────────────────────────── */

data class AssistantCharacter(
    val name: String,
    val avatar: String,
    val description: String,
    val systemPrompt: String,
)

data class AssistantEnsure(
    val character: AssistantCharacter,
    val chat: String?,
    val systemPrompt: String,
)

fun parseAssistantEnsure(o: JSONObject): AssistantEnsure {
    val character = o.optJSONObject("character")
        ?: throw IllegalArgumentException("assistant response is missing character")
    return AssistantEnsure(
        character = AssistantCharacter(
            name = character.optString("name"),
            avatar = character.optString("avatar"),
            description = character.optString("description"),
            systemPrompt = character.optString("system_prompt"),
        ),
        chat = o.optStringOrNull("chat"),
        systemPrompt = o.optString("system_prompt"),
    )
}
