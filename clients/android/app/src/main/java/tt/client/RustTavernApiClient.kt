package tt.client

import okhttp3.Call
import okhttp3.Callback
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import okhttp3.Response
import org.json.JSONArray
import org.json.JSONObject
import java.io.IOException
import java.util.concurrent.TimeUnit

/** Where `rusttavern` listens and how to authenticate. */
data class Connection(val baseUrl: String, val username: String = "", val password: String = "") {
    val base: String get() = baseUrl.trim().trimEnd('/')
}

/** A failure with the server's stable code: `{"error": {"code", "message", "details"?}}`. */
class ApiException(
    val code: String,
    message: String,
    val status: Int? = null,
    val details: JSONObject? = null,
) : IOException("[$code] $message")

/**
 * The `/api/v1` client. Every state-changing request and every stream
 * carries the CSRF header `x-tt-invoke: 1` (see `server::security`).
 */
class RustTavernApiClient(
    private val connection: Connection,
    val clientId: String = PROCESS_CLIENT_ID,
) {
    private val json = "application/json; charset=utf-8".toMediaType()

    private val client = OkHttpClient.Builder()
        .connectTimeout(10, TimeUnit.SECONDS)
        .readTimeout(60, TimeUnit.SECONDS)
        .build()

    /** A stream idles between tokens; it gets its own reader timeout. */
    private val streamClient = client.newBuilder().readTimeout(5, TimeUnit.MINUTES).build()

    private fun request(method: String, path: String, body: JSONObject? = null, stream: Boolean = false): Request {
        val builder = Request.Builder()
            .url(connection.base + path)
            .header("x-tt-invoke", "1")
            .header("X-RT-Client-Id", clientId)
            .header("Accept", "application/json")
        if (connection.username.isNotEmpty() || connection.password.isNotEmpty()) {
            val credentials = okhttp3.Credentials.basic(connection.username, connection.password)
            builder.header("Authorization", credentials)
        }
        when {
            method == "GET" -> builder.get()
            body != null -> builder.method(method, body.toString().toRequestBody(json))
            else -> builder.method(method, ByteArray(0).toRequestBody(null))
        }
        if (stream) builder.header("Accept", "text/event-stream")
        return builder.build()
    }

    private fun call(request: Request, onResult: (Result<String>) -> Unit): Call {
        val call = client.newCall(request)
        call.enqueue(object : Callback {
            override fun onFailure(call: Call, e: IOException) = onResult(Result.failure(e))
            override fun onResponse(call: Call, response: Response) {
                response.use {
                    val text = it.body?.string() ?: ""
                    if (it.isSuccessful) onResult(Result.success(text))
                    else onResult(Result.failure(errorOf(it.code, text)))
                }
            }
        })
        return call
    }

    private fun <T> json(request: Request, read: (JSONObject) -> T, onResult: (Result<T>) -> Unit): Call =
        call(request) { result ->
            onResult(result.mapCatching { read(JSONObject(it)) })
        }

    private fun errorOf(status: Int, body: String): IOException {
        val error = runCatching { JSONObject(body).optJSONObject("error") }.getOrNull()
            ?: return IOException("HTTP $status: ${body.trim()}")
        return ApiException(
            code = error.optString("code", "unknown"),
            message = error.optString("message"),
            status = status,
            details = error.optJSONObject("details"),
        )
    }

    private fun path(vararg segments: String) = segments.joinToString("/") { s ->
        java.net.URLEncoder.encode(s, "UTF-8").replace("+", "%20").replace("%2F", "/")
    }

    private fun query(value: String): String =
        java.net.URLEncoder.encode(value, "UTF-8").replace("+", "%20")

    private fun queryString(vararg pairs: Pair<String, String?>): String =
        pairs.mapNotNull { (key, value) -> value?.let { "${query(key)}=${query(it)}" } }
            .joinToString("&")

    fun health(onResult: (Result<Unit>) -> Unit): Call =
        call(request("GET", "/api/v1/health")) { onResult(it.mapCatching { body ->
            if (body.trim() == "ok") Unit else throw IOException("unexpected health body: $body")
        }) }

    fun listCharacters(onResult: (Result<List<Character>>) -> Unit): Call =
        call(request("GET", "/api/v1/characters")) { result ->
            onResult(result.mapCatching { body ->
                JSONArray(body).let { array ->
                    (0 until array.length()).map { i ->
                        val o = array.getJSONObject(i)
                        Character(o.getString("name"), o.optString("chat"))
                    }
                }
            })
        }

    fun chats(character: String, onResult: (Result<List<ChatSummary>>) -> Unit): Call =
        call(request("GET", "/api/v1/characters/${path(character)}/chats")) { result ->
            onResult(result.mapCatching { body ->
                JSONArray(body).let { array ->
                    (0 until array.length()).map { i ->
                        val o = array.getJSONObject(i)
                        ChatSummary(o.getString("file_name"), o.getInt("message_count"), o.optString("preview"), o.optLong("date"))
                    }
                }
            })
        }

    fun chat(
        character: String,
        file: String,
        tail: Int? = null,
        before: Int? = null,
        onResult: (Result<Chat>) -> Unit,
    ): Call {
        val query = queryString("tail" to tail?.toString(), "before" to before?.toString())
        val suffix = if (query.isEmpty()) "" else "?$query"
        return json(request("GET", "/api/v1/chats/${path(character)}/${path(file)}$suffix"), ::readChat, onResult)
    }

    /** Saves a full chat with optimistic locking; `409 conflict` carries `details`. */
    fun saveChat(
        character: String,
        file: String,
        messages: List<Message>,
        baseHash: String?,
        onResult: (Result<SavedChatResponse>) -> Unit,
    ): Call {
        val body = JSONObject().put("messages", JSONArray().apply { messages.forEach { put(it.toWireJson()) } })
        if (!baseHash.isNullOrBlank()) body.put("base_hash", baseHash)
        return json(
            request("PUT", "/api/v1/chats/${path(character)}/${path(file)}", body),
            ::parseSavedChatResponse,
            onResult,
        )
    }

    fun createChat(
        character: String,
        messages: List<Message>,
        fileName: String? = null,
        onResult: (Result<CreatedChat>) -> Unit,
    ): Call {
        val body = JSONObject().put("messages", JSONArray().apply { messages.forEach { put(it.toWireJson()) } })
        fileName?.trim()?.takeIf { it.isNotEmpty() }?.let { body.put("file_name", it) }
        return json(request("POST", "/api/v1/chats/${path(character)}", body), ::parseCreatedChat, onResult)
    }

    fun checkpoint(payload: CheckpointRequest, onResult: (Result<CheckpointResponse>) -> Unit): Call =
        json(request("POST", "/api/v1/chats/checkpoint", payload.toJson()), ::parseCheckpointResponse, onResult)

    fun start(
        character: String,
        chat: String,
        operation: String,
        text: String?,
        quietPrompt: String? = null,
        enableTools: Boolean = false,
        onResult: (Result<String>) -> Unit,
    ): Call {
        val body = JSONObject().put("character", character).put("chat", chat).put("operation", operation)
        if (text != null) body.put("text", text)
        if (!quietPrompt.isNullOrBlank()) body.put("quiet_prompt", quietPrompt)
        body.put("enable_tools", enableTools)
        return json(request("POST", "/api/v1/generation/start", body), { it.getString("generation_id") }, onResult)
    }

    fun abort(generationId: String?, onResult: (Result<Boolean>) -> Unit): Call {
        val body = JSONObject().put("generation_id", generationId ?: JSONObject.NULL)
        return json(request("POST", "/api/v1/generation/abort", body), { it.getBoolean("aborted") }, onResult)
    }

    fun slash(character: String, chat: String, command: String, onResult: (Result<JSONObject>) -> Unit): Call {
        val body = JSONObject().put("character", character).put("chat", chat)
            .put("command", command).put("source", "chat_input")
        return json(request("POST", "/api/v1/slash/execute", body), { it }, onResult)
    }

    fun settings(onResult: (Result<JSONObject>) -> Unit): Call = json(request("GET", "/api/v1/settings"), { it }, onResult)

    fun patchSettings(patch: JSONObject, onResult: (Result<JSONObject>) -> Unit): Call =
        json(request("PATCH", "/api/v1/settings", JSONObject().put("patch", patch)), { it }, onResult)

    fun presets(onResult: (Result<List<String>>) -> Unit): Call =
        call(request("GET", "/api/v1/presets/chat_completion")) { result ->
            onResult(result.mapCatching { body ->
                JSONArray(body).let { a -> (0 until a.length()).map(a::getString) }
            })
        }

    /* ── Phase 5: cold backups ─────────────────────────────────────────── */

    fun backups(onResult: (Result<List<ColdBackup>>) -> Unit): Call =
        call(request("GET", "/api/v1/backups?scope=all")) { result ->
            onResult(result.mapCatching { body -> parseColdBackups(JSONObject(body)) })
        }

    fun createBackup(request: CreateBackupRequest, onResult: (Result<Unit>) -> Unit): Call =
        call(request("POST", "/api/v1/backups/create", request.toJson())) { result ->
            onResult(result.mapCatching { Unit })
        }

    fun restoreBackup(backupId: String, onResult: (Result<Unit>) -> Unit): Call =
        call(request("POST", "/api/v1/backups/restore", restoreBackupBody(backupId))) { result ->
            onResult(result.mapCatching { Unit })
        }

    /* ── Wave A: connections, assistant topics ─────────────────────────── */

    fun connections(onResult: (Result<ConnectionsOverview>) -> Unit): Call =
        json(request("GET", "/api/v1/connections"), ::parseConnectionsOverview, onResult)

    fun quickSwitch(switchRequest: QuickSwitchRequest, onResult: (Result<ConnectionsOverview>) -> Unit): Call =
        json(
            request("POST", "/api/v1/connections/quick-switch", switchRequest.toJson()),
            ::parseConnectionsOverview,
            onResult,
        )

    fun ensureAssistant(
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

    fun rollDice(roll: DiceRollRequest, onResult: (Result<DiceRollResponse>) -> Unit): Call =
        json(request("POST", "/api/v1/dice/roll", roll.toJson()), ::parseDiceRollResponse, onResult)

    fun interactiveState(character: String, chat: String, onResult: (Result<InteractiveState>) -> Unit): Call {
        val query = queryString("character" to character, "chat" to chat)
        return json(request("GET", "/api/v1/interactive/state?$query"), ::parseInteractiveState, onResult)
    }

    fun interactiveCards(character: String, chat: String, onResult: (Result<WidgetCardsResponse>) -> Unit): Call {
        val query = queryString("character" to character, "chat" to chat)
        return json(request("GET", "/api/v1/interactive/cards?$query"), ::parseWidgetCardsResponse, onResult)
    }

    fun promptAssemble(payload: PromptAssembleRequest, onResult: (Result<PromptInspectResponse>) -> Unit): Call =
        json(request("POST", "/api/v1/prompt/assemble", payload.toJson()), ::parsePromptInspectResponse, onResult)

    fun patchInteractiveState(request: StatePatchRequest, onResult: (Result<InteractiveState>) -> Unit): Call =
        json(request("PATCH", "/api/v1/interactive/state", request.toJson()), ::parseInteractiveState, onResult)

    fun rollbackInteractiveState(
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

    fun interactiveEvents(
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

    fun recordInteractiveEvent(
        event: WidgetEventRecordRequest,
        onResult: (Result<WidgetEventRecordResponse>) -> Unit,
    ): Call = json(
        request("POST", "/api/v1/interactive/events", event.toJson()),
        ::parseWidgetEventRecordResponse,
        onResult,
    )

    fun consumeInteractiveEvents(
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
    fun submitToolResult(
        generationId: String,
        request: ToolResultSubmitRequest,
        onResult: (Result<Boolean>) -> Unit,
    ): Call = json(
        request("POST", "/api/v1/generation/${path(generationId)}/tool-result", request.toJson()),
        { it.optBoolean("accepted", false) },
        onResult,
    )

    /**
     * Reads `GET /api/v1/stream/{id}` on OkHttp's dispatcher until the
     * `done` or `error` frame; cancel the returned call to stop early.
     */
    fun stream(generationId: String, onFrame: (StreamFrame) -> Unit, onClosed: (Result<Unit>) -> Unit): Call {
        val call = streamClient.newCall(request("GET", "/api/v1/stream/${path(generationId)}", stream = true))
        call.enqueue(object : Callback {
            override fun onFailure(call: Call, e: IOException) {
                if (!call.isCanceled()) onClosed(Result.failure(e))
            }

            override fun onResponse(call: Call, response: Response) {
                response.use {
                    if (!it.isSuccessful) {
                        onClosed(Result.failure(errorOf(it.code, it.body?.string() ?: "")))
                        return
                    }
                    val parser = SseParser()
                    val source = it.body?.source() ?: return onClosed(Result.failure(IOException("empty body")))
                    try {
                        while (true) {
                            val line = source.readUtf8Line() ?: break
                            val message = parser.pushLine(line) ?: continue
                            val frame = parseFrame(message.data) ?: continue
                            onFrame(frame)
                            if (frame is StreamFrame.Done || frame is StreamFrame.Error) return onClosed(Result.success(Unit))
                        }
                        parser.finish()?.data?.let(::parseFrame)?.let(onFrame)
                        onClosed(Result.success(Unit))
                    } catch (e: IOException) {
                        if (!call.isCanceled()) onClosed(Result.failure(e))
                    }
                }
            }
        })
        return call
    }

    /**
     * Reads `GET /api/v1/events` until cancelled. Each complete SSE message is
     * delivered to [onMessage]; the caller schedules reconnects with backoff.
     */
    fun events(
        sinceRevision: Long? = null,
        onOpen: () -> Unit = {},
        onMessage: (SseMessage) -> Unit,
        onClosed: (Result<Unit>) -> Unit,
    ): Call {
        val query = sinceRevision?.let { "?since_revision=$it" }.orEmpty()
        var req = request("GET", "/api/v1/events$query", stream = true)
        if (sinceRevision != null) {
            req = req.newBuilder().header("Last-Event-ID", sinceRevision.toString()).build()
        }
        val call = streamClient.newCall(req)
        call.enqueue(object : Callback {
            override fun onFailure(call: Call, e: IOException) {
                if (!call.isCanceled()) onClosed(Result.failure(e))
            }

            override fun onResponse(call: Call, response: Response) {
                response.use {
                    if (!it.isSuccessful) {
                        onClosed(Result.failure(errorOf(it.code, it.body?.string() ?: "")))
                        return
                    }
                    onOpen()
                    val parser = SseParser()
                    val source = it.body?.source() ?: return onClosed(Result.failure(IOException("empty body")))
                    try {
                        while (true) {
                            val line = source.readUtf8Line() ?: break
                            parser.pushLine(line)?.let(onMessage)
                        }
                        parser.finish()?.let(onMessage)
                        onClosed(Result.success(Unit))
                    } catch (e: IOException) {
                        if (!call.isCanceled()) onClosed(Result.failure(e))
                    }
                }
            }
        })
        return call
    }

    companion object {
        /** Stable per-process id echoed by the server on `resource_changed`. */
        val PROCESS_CLIENT_ID: String = "android-" + java.util.UUID.randomUUID()

        fun readChat(o: JSONObject): Chat {
            val messages = o.getJSONArray("messages")
            val parsed = (0 until messages.length()).map { i ->
                readMessage(messages.getJSONObject(i))
            }
            return Chat(
                fileName = o.getString("file_name"),
                characterName = o.getString("character_name"),
                userName = o.optString("user_name"),
                messages = parsed,
                chatHash = o.optString("chat_hash"),
                totalMessages = o.optInt("total_messages", parsed.size),
                offset = o.optInt("offset", 0),
                hasMore = o.optBoolean("has_more", false),
            )
        }

        fun readMessage(m: JSONObject): Message {
            val extra = m.optJSONObject("extra")
            return Message(
                name = m.getString("name"),
                isUser = m.optBoolean("is_user"),
                isSystem = m.optBoolean("is_system"),
                mes = m.getString("mes"),
                messageId = m.optStringOrNull("message_id"),
                model = extra?.optStringOrNull("model"),
                reasoning = extra?.optStringOrNull("reasoning"),
                toolRuns = parsePersistedToolRuns(extra?.optJSONArray("tool_runs")),
            )
        }
    }
}
