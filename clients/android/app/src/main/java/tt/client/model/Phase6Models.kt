package tt.client.model

import org.json.JSONArray
import org.json.JSONObject
import tt.client.data.RustTavernApiClient

/* ── Chat save / optimistic lock conflict ─────────────────────────────── */

data class SavedChatResponse(
    val saved: Boolean,
    val fileName: String,
    val chatHash: String,
)

fun parseSavedChatResponse(o: JSONObject): SavedChatResponse = SavedChatResponse(
    saved = o.optBoolean("saved", false),
    fileName = o.optString("file_name"),
    chatHash = o.optString("chat_hash"),
)

/** `details` of a `409 conflict` response from `PUT /api/v1/chats/...`. */
data class ChatConflictDetails(
    val currentHash: String,
    val latestMetadata: JSONObject?,
    val latestMessages: List<Message>,
)

fun parseConflictDetails(details: JSONObject): ChatConflictDetails {
    val messages = details.optJSONArray("latest_messages")
    return ChatConflictDetails(
        currentHash = details.optString("current_hash"),
        latestMetadata = details.optJSONObject("latest_metadata"),
        latestMessages = if (messages == null) emptyList() else (0 until messages.length()).mapNotNull { i ->
            messages.optJSONObject(i)?.let(RustTavernApiClient::readMessage)
        },
    )
}

/** Pending conflict shown in the Material 3 resolve dialog. */
data class ChatConflict(
    val character: String,
    val fileName: String,
    val localMessages: List<Message>,
    val currentHash: String,
    val latestMessages: List<Message>,
    val latestMetadata: JSONObject?,
)

data class CreatedChat(val fileName: String, val chat: Chat)

fun parseCreatedChat(o: JSONObject): CreatedChat {
    val chatJson = o.optJSONObject("chat") ?: throw IllegalArgumentException("create chat response is missing chat")
    val chat = RustTavernApiClient.readChat(chatJson)
    return CreatedChat(
        fileName = o.optString("file_name").ifEmpty { chat.fileName },
        chat = chat,
    )
}

/** Wire shape for `PUT /api/v1/chats/...` and `POST /api/v1/chats/{character}`. */
fun Message.toWireJson(): JSONObject {
    val o = JSONObject()
        .put("name", name)
        .put("is_user", isUser)
        .put("is_system", isSystem)
        .put("mes", mes)
    messageId?.takeIf { it.isNotBlank() }?.let { o.put("message_id", it) }
    val extra = JSONObject()
    model?.takeIf { it.isNotBlank() }?.let { extra.put("model", it) }
    reasoning?.takeIf { it.isNotBlank() }?.let { extra.put("reasoning", it) }
    if (toolRuns.isNotEmpty()) {
        extra.put("tool_runs", JSONArray().apply { toolRuns.forEach { put(it.toWireJson()) } })
    }
    if (extra.length() > 0) o.put("extra", extra)
    return o
}

fun ToolRun.toWireJson(): JSONObject = JSONObject()
    .put("call_id", callId)
    .put("name", name)
    .put("arguments", arguments)
    .put("ok", ok)
    .put("content", content)
    .put("data", data ?: JSONObject.NULL)
    .apply { cardKind?.let { put("card_kind", it) } }

/* ── Message checkpoint / branch rollback ─────────────────────────────── */

data class CheckpointRequest(
    val character: String,
    val chatFile: String,
    val keepUntilIndex: Int,
    val saveBranch: Boolean = true,
    val branchLabel: String? = null,
) {
    fun toJson(): JSONObject = JSONObject()
        .put("character", character)
        .put("chat_file", chatFile)
        .put("keep_until_index", keepUntilIndex)
        .put("save_branch", saveBranch)
        .apply {
            branchLabel?.trim()?.takeIf { it.isNotEmpty() }?.let { put("branch_label", it) }
        }
}

data class CheckpointResponse(
    val restored: Boolean,
    val character: String,
    val chatFile: String,
    val remainingMessages: Int,
    val chatHash: String,
    val branchFile: String?,
)

fun parseCheckpointResponse(o: JSONObject): CheckpointResponse = CheckpointResponse(
    restored = o.optBoolean("restored", false),
    character = o.optString("character"),
    chatFile = o.optString("chat_file"),
    remainingMessages = o.optInt("remaining_messages", 0),
    chatHash = o.optString("chat_hash"),
    branchFile = o.optStringOrNull("branch_file"),
)

/* ── Native structured widget cards ───────────────────────────────────── */

data class WidgetCardBadge(
    val label: String,
    val value: String,
    val tone: String = "neutral",
)

data class WidgetCardRow(
    val key: String,
    val value: String,
    val tone: String? = null,
)

data class WidgetCardAction(
    val id: String,
    val label: String,
    val eventType: String,
    val summary: String,
    val payload: JSONObject,
    val tone: String? = null,
)

data class WidgetStateCard(
    val id: String,
    val kind: String,
    val title: String,
    val subtitle: String?,
    val version: Long,
    val badges: List<WidgetCardBadge>,
    val rows: List<WidgetCardRow>,
    val actions: List<WidgetCardAction>,
)

data class WidgetCardsResponse(
    val version: Long,
    val pendingEventCount: Int,
    val cards: List<WidgetStateCard>,
)

private fun JSONObject.objectList(key: String): List<JSONObject> {
    val array = optJSONArray(key) ?: return emptyList()
    return (0 until array.length()).mapNotNull { i -> array.optJSONObject(i) }
}

private fun JSONObject.stringList(key: String): List<String> {
    val array = optJSONArray(key) ?: return emptyList()
    return (0 until array.length()).mapNotNull { i ->
        array.optString(i).takeIf { it.isNotEmpty() }
    }
}

fun parseWidgetCardBadge(o: JSONObject): WidgetCardBadge = WidgetCardBadge(
    label = o.optString("label"),
    value = o.optString("value"),
    tone = o.optString("tone").ifEmpty { "neutral" },
)

fun parseWidgetCardRow(o: JSONObject): WidgetCardRow = WidgetCardRow(
    key = o.optString("key"),
    value = o.optString("value"),
    tone = o.optStringOrNull("tone"),
)

fun parseWidgetCardAction(o: JSONObject): WidgetCardAction = WidgetCardAction(
    id = o.optString("id"),
    label = o.optString("label"),
    eventType = o.optString("event_type"),
    summary = o.optString("summary"),
    payload = o.optJSONObject("payload") ?: JSONObject(),
    tone = o.optStringOrNull("tone"),
)

fun parseWidgetStateCard(o: JSONObject): WidgetStateCard = WidgetStateCard(
    id = o.optString("id"),
    kind = o.optString("kind"),
    title = o.optString("title"),
    subtitle = o.optStringOrNull("subtitle"),
    version = o.optLong("version", 0L),
    badges = o.objectList("badges").map(::parseWidgetCardBadge),
    rows = o.objectList("rows").map(::parseWidgetCardRow),
    actions = o.objectList("actions").map(::parseWidgetCardAction),
)

fun parseWidgetCardsResponse(o: JSONObject): WidgetCardsResponse = WidgetCardsResponse(
    version = o.optLong("version", 0L),
    pendingEventCount = o.optInt("pending_event_count", 0),
    cards = o.objectList("cards").map(::parseWidgetStateCard),
)

/* ── Prompt & payload inspector ───────────────────────────────────────── */

data class PromptInspectMessage(
    val role: String,
    val content: String,
    val name: String?,
    val source: String?,
)

data class PromptInspectPresetEntry(
    val identifier: String,
    val name: String,
    val role: String,
    val enabled: Boolean,
    val activated: Boolean,
    val skipReason: String?,
    val injectionPosition: Int,
    val injectionDepth: Int,
    val tokenCount: Int,
    val contentPreview: String,
)

data class PromptInspectWorldInfoEntry(
    val uid: Long,
    val comment: String,
    val keys: List<String>,
    val activated: Boolean,
    val skipReason: String?,
    val position: String,
    val depth: Int,
    val tokenCount: Int,
    val contentPreview: String,
)

data class PromptInspectMacroEffect(
    val macroName: String,
    val raw: String,
    val resolved: String,
    val changed: Boolean,
)

data class PromptInspectRegexEffect(
    val scriptName: String,
    val placement: String,
    val matched: Boolean,
    val beforePreview: String,
    val afterPreview: String,
)

data class PromptInspectResponse(
    val messages: List<PromptInspectMessage>,
    val totalTokens: Int,
    val maxContext: Int,
    val presetEntries: List<PromptInspectPresetEntry>,
    val worldInfoEntries: List<PromptInspectWorldInfoEntry>,
    val macroEffects: List<PromptInspectMacroEffect>,
    val regexEffects: List<PromptInspectRegexEffect>,
    val wirePayloadPreview: Any?,
) {
    fun wirePayloadText(): String = when (val value = wirePayloadPreview) {
        null, JSONObject.NULL -> ""
        is JSONObject -> value.toString(2)
        is JSONArray -> value.toString(2)
        is String -> value
        else -> value.toString()
    }
}

data class PromptAssembleRequest(
    val character: String,
    val chat: String,
    val generationType: String = "normal",
    val preset: String? = null,
) {
    fun toJson(): JSONObject = JSONObject()
        .put("character", character)
        .put("chat", chat)
        .put("generation_type", generationType)
        .apply {
            preset?.trim()?.takeIf { it.isNotEmpty() }?.let { put("preset", it) }
        }
}

fun parsePromptInspectMessage(o: JSONObject): PromptInspectMessage = PromptInspectMessage(
    role = o.optString("role"),
    content = o.optString("content"),
    name = o.optStringOrNull("name"),
    source = o.optStringOrNull("source"),
)

fun parsePromptInspectPresetEntry(o: JSONObject): PromptInspectPresetEntry = PromptInspectPresetEntry(
    identifier = o.optString("identifier"),
    name = o.optString("name"),
    role = o.optString("role"),
    enabled = o.optBoolean("enabled", false),
    activated = o.optBoolean("activated", false),
    skipReason = o.optStringOrNull("skip_reason"),
    injectionPosition = o.optInt("injection_position", 0),
    injectionDepth = o.optInt("injection_depth", 0),
    tokenCount = o.optInt("token_count", 0),
    contentPreview = o.optString("content_preview"),
)

fun parsePromptInspectWorldInfoEntry(o: JSONObject): PromptInspectWorldInfoEntry = PromptInspectWorldInfoEntry(
    uid = o.optLong("uid", 0L),
    comment = o.optString("comment"),
    keys = o.stringList("keys"),
    activated = o.optBoolean("activated", false),
    skipReason = o.optStringOrNull("skip_reason"),
    position = o.optString("position"),
    depth = o.optInt("depth", 0),
    tokenCount = o.optInt("token_count", 0),
    contentPreview = o.optString("content_preview"),
)

fun parsePromptInspectMacroEffect(o: JSONObject): PromptInspectMacroEffect = PromptInspectMacroEffect(
    macroName = o.optString("macro_name"),
    raw = o.optString("raw"),
    resolved = o.optString("resolved"),
    changed = o.optBoolean("changed", false),
)

fun parsePromptInspectRegexEffect(o: JSONObject): PromptInspectRegexEffect = PromptInspectRegexEffect(
    scriptName = o.optString("script_name"),
    placement = o.optString("placement"),
    matched = o.optBoolean("matched", false),
    beforePreview = o.optString("before_preview"),
    afterPreview = o.optString("after_preview"),
)

fun parsePromptInspectResponse(o: JSONObject): PromptInspectResponse = PromptInspectResponse(
    messages = o.objectList("messages").map(::parsePromptInspectMessage),
    totalTokens = o.optInt("total_tokens", 0),
    maxContext = o.optIntOrNull("max_context")
        ?: o.optJSONObject("breakdown")?.optInt("max_context", 0)
        ?: 0,
    presetEntries = o.objectList("preset_entries").map(::parsePromptInspectPresetEntry),
    worldInfoEntries = o.objectList("world_info_entries").map(::parsePromptInspectWorldInfoEntry),
    macroEffects = o.objectList("macro_effects").map(::parsePromptInspectMacroEffect),
    regexEffects = o.objectList("regex_effects").map(::parsePromptInspectRegexEffect),
    wirePayloadPreview = o.jsonValueOrNull("wire_payload_preview"),
)
