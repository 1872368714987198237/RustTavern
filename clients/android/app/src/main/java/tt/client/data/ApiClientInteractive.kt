package tt.client.data

import okhttp3.Call
import org.json.JSONArray
import org.json.JSONObject
import tt.client.model.AssistantEnsure
import tt.client.model.ColdBackup
import tt.client.model.ConnectionsOverview
import tt.client.model.CreateBackupRequest
import tt.client.model.DiceRollRequest
import tt.client.model.DiceRollResponse
import tt.client.model.InteractiveState
import tt.client.model.PromptAssembleRequest
import tt.client.model.PromptInspectResponse
import tt.client.model.QuickSwitchRequest
import tt.client.model.StatePatchRequest
import tt.client.model.ToolResultSubmitRequest
import tt.client.model.WidgetCardsResponse
import tt.client.model.WidgetEventRecordRequest
import tt.client.model.WidgetEventRecordResponse
import tt.client.model.WidgetEventsConsumeResponse
import tt.client.model.WidgetEventsResponse
import tt.client.model.parseAssistantEnsure
import tt.client.model.parseColdBackups
import tt.client.model.parseConnectionsOverview
import tt.client.model.parseDiceRollResponse
import tt.client.model.parseInteractiveState
import tt.client.model.parsePromptInspectResponse
import tt.client.model.parseWidgetCardsResponse
import tt.client.model.parseWidgetEventRecordResponse
import tt.client.model.parseWidgetEventsConsumeResponse
import tt.client.model.parseWidgetEventsResponse
import tt.client.model.restoreBackupBody

/* ── Phase 5: cold backups ─────────────────────────────────────────── */

fun RustTavernApiClient.backups(onResult: (Result<List<ColdBackup>>) -> Unit): Call =
    call(request("GET", "/api/v1/backups?scope=all")) { result ->
        onResult(result.mapCatching { body -> parseColdBackups(JSONObject(body)) })
    }

fun RustTavernApiClient.createBackup(request: CreateBackupRequest, onResult: (Result<Unit>) -> Unit): Call =
    call(request("POST", "/api/v1/backups/create", request.toJson())) { result ->
        onResult(result.mapCatching { Unit })
    }

fun RustTavernApiClient.restoreBackup(backupId: String, onResult: (Result<Unit>) -> Unit): Call =
    call(request("POST", "/api/v1/backups/restore", restoreBackupBody(backupId))) { result ->
        onResult(result.mapCatching { Unit })
    }

/* ── Wave A: connections, assistant topics ─────────────────────────── */

fun RustTavernApiClient.connections(onResult: (Result<ConnectionsOverview>) -> Unit): Call =
    json(request("GET", "/api/v1/connections"), ::parseConnectionsOverview, onResult)

fun RustTavernApiClient.quickSwitch(switchRequest: QuickSwitchRequest, onResult: (Result<ConnectionsOverview>) -> Unit): Call =
    json(
        request("POST", "/api/v1/connections/quick-switch", switchRequest.toJson()),
        ::parseConnectionsOverview,
        onResult,
    )

fun RustTavernApiClient.ensureAssistant(
    createChat: Boolean = true,
    title: String? = null,
    systemPrompt: String? = null,
    onResult: (Result<AssistantEnsure>) -> Unit,
): Call {
    val body = JSONObject().put("create_chat", createChat)
    title?.trim()?.takeIf { it.isNotEmpty() }?.let { body.put("title", it) }
    systemPrompt?.trim()?.takeIf { it.isNotEmpty() }?.let { body.put("system_prompt", it) }
    return json(request("POST", "/api/v1/assistant/ensure", body), ::parseAssistantEnsure, onResult)
}

/* ── Wave B: dice, interactive state, widget events ────────────────── */

fun RustTavernApiClient.rollDice(roll: DiceRollRequest, onResult: (Result<DiceRollResponse>) -> Unit): Call =
    json(request("POST", "/api/v1/dice/roll", roll.toJson()), ::parseDiceRollResponse, onResult)

fun RustTavernApiClient.interactiveState(character: String, chat: String, onResult: (Result<InteractiveState>) -> Unit): Call {
    val query = queryString("character" to character, "chat" to chat)
    return json(request("GET", "/api/v1/interactive/state?$query"), ::parseInteractiveState, onResult)
}

fun RustTavernApiClient.interactiveCards(character: String, chat: String, onResult: (Result<WidgetCardsResponse>) -> Unit): Call {
    val query = queryString("character" to character, "chat" to chat)
    return json(request("GET", "/api/v1/interactive/cards?$query"), ::parseWidgetCardsResponse, onResult)
}

fun RustTavernApiClient.promptAssemble(payload: PromptAssembleRequest, onResult: (Result<PromptInspectResponse>) -> Unit): Call =
    json(request("POST", "/api/v1/prompt/assemble", payload.toJson()), ::parsePromptInspectResponse, onResult)

fun RustTavernApiClient.patchInteractiveState(request: StatePatchRequest, onResult: (Result<InteractiveState>) -> Unit): Call =
    json(request("PATCH", "/api/v1/interactive/state", request.toJson()), ::parseInteractiveState, onResult)

fun RustTavernApiClient.rollbackInteractiveState(
    character: String,
    chat: String,
    targetVersion: Long,
    onResult: (Result<InteractiveState>) -> Unit,
): Call {
    val body = JSONObject()
        .put("character", character)
        .put("chat", chat)
        .put("target_version", targetVersion)
    return json(request("POST", "/api/v1/interactive/state/rollback", body), ::parseInteractiveState, onResult)
}

fun RustTavernApiClient.interactiveEvents(
    character: String,
    chat: String,
    pendingOnly: Boolean? = null,
    onResult: (Result<WidgetEventsResponse>) -> Unit,
): Call {
    val query = queryString(
        "character" to character,
        "chat" to chat,
        "pending_only" to pendingOnly?.toString(),
    )
    return json(request("GET", "/api/v1/interactive/events?$query"), ::parseWidgetEventsResponse, onResult)
}

fun RustTavernApiClient.recordInteractiveEvent(
    event: WidgetEventRecordRequest,
    onResult: (Result<WidgetEventRecordResponse>) -> Unit,
): Call = json(
    request("POST", "/api/v1/interactive/events", event.toJson()),
    ::parseWidgetEventRecordResponse,
    onResult,
)

fun RustTavernApiClient.consumeInteractiveEvents(
    character: String,
    chat: String,
    eventIds: List<String>? = null,
    onResult: (Result<WidgetEventsConsumeResponse>) -> Unit,
): Call {
    val body = JSONObject().put("character", character).put("chat", chat)
    if (eventIds != null) {
        body.put("event_ids", JSONArray().apply { eventIds.forEach { put(it) } })
    }
    return json(
        request("POST", "/api/v1/interactive/events/consume", body),
        ::parseWidgetEventsConsumeResponse,
        onResult,
    )
}

/** Settles a delegated (`tool_call_request` with delegated=true) tool call. */
fun RustTavernApiClient.submitToolResult(
    generationId: String,
    request: ToolResultSubmitRequest,
    onResult: (Result<Boolean>) -> Unit,
): Call = json(
    request("POST", "/api/v1/generation/${path(generationId)}/tool-result", request.toJson()),
    { it.optBoolean("accepted", false) },
    onResult,
)
