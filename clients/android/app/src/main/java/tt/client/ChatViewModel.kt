package tt.client

import android.app.Application
import android.os.Handler
import android.os.SystemClock
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import okhttp3.Call
import org.json.JSONObject

/**
 * Screen state and the calls behind it. Every answer lands on the main
 * thread; a failed call is shown, never swallowed.
 */
class ChatViewModel(app: Application) : androidx.lifecycle.AndroidViewModel(app) {
    private val prefs = (app as RustTavernApp).prefs
    private val handler = Handler(app.mainLooper)

    var connection by mutableStateOf(prefs.connection)
        private set
    var link by mutableStateOf(Link.OFFLINE)
        private set
    var error by mutableStateOf<String?>(null)
    var characters by mutableStateOf<List<Character>>(emptyList())
        private set
    var selected by mutableStateOf<Character?>(null)
        private set
    var chats by mutableStateOf<List<ChatSummary>>(emptyList())
        private set
    var chat by mutableStateOf<Chat?>(null)
        private set
    var live by mutableStateOf<Live?>(null)
        private set
    var model by mutableStateOf<String?>(null)
        private set
    var preset by mutableStateOf<String?>(null)
        private set
    var presets by mutableStateOf<List<String>>(emptyList())
        private set
    var retryNotice by mutableStateOf<RetryNotice?>(null)
        private set

    var backups by mutableStateOf<List<ColdBackup>>(emptyList())
        private set
    var backupsLoading by mutableStateOf(false)
        private set
    var backupsBusy by mutableStateOf(false)
        private set
    var backupsError by mutableStateOf<String?>(null)
        private set

    var connectionsOverview by mutableStateOf<ConnectionsOverview?>(null)
        private set
    var quickSwitchBusy by mutableStateOf(false)
        private set
    var interactiveState by mutableStateOf<InteractiveState?>(null)
        private set
    var interactiveBusy by mutableStateOf(false)
        private set
    var recentDiceRolls by mutableStateOf<List<DiceRoll>>(emptyList())
        private set
    var diceBusy by mutableStateOf(false)
        private set
    var reactionBusy by mutableStateOf(false)
        private set
    var enableTools by mutableStateOf(prefs.enableTools)
        private set
    var assistantCreating by mutableStateOf(false)
        private set

    var scanningLan by mutableStateOf(false)
        private set
    var lanScanned by mutableStateOf(false)
        private set
    var discoveredServers by mutableStateOf<List<DiscoveredServer>>(emptyList())
        private set

    /** An impersonated reply the composer picks up. */
    var pendingDraft by mutableStateOf<String?>(null)
        private set

    private var client = RustTavernApiClient(connection)
    private var stream: Call? = null
    private var events: Call? = null
    private var eventsReconnect: Runnable? = null
    private var eventsToken = 0
    private var eventsFailures = 0
    private var hostActive = false
    private var backupsLoaded = false
    private var autoReaction: Runnable? = null
    private var lanSession: LanDiscovery.Session? = null

    init {
        connect()
    }

    fun saveConnection(next: Connection) {
        val serverChanged = next.base != connection.base
        stopEvents()
        stream?.cancel()
        stream = null
        retryNotice = null
        cancelAutoReaction()
        cancelLanScan()
        connection = next
        prefs.connection = next
        client = RustTavernApiClient(next)
        live = null
        if (serverChanged) {
            selected = null
            chats = emptyList()
            chat = null
            interactiveState = null
            connectionsOverview = null
            recentDiceRolls = emptyList()
            backups = emptyList()
            backupsLoaded = false
            backupsError = null
        }
        link = Link.OFFLINE
        connect()
    }

    fun connect() {
        stopEvents()
        link = Link.CHECKING
        client.health { result ->
            handler.post {
                result.fold(
                    onSuccess = {
                        link = Link.ONLINE
                        if (hostActive) startEvents()
                        loadCharacters()
                        loadPresets()
                        loadSettings()
                        refreshConnections()
                        if (chat != null) refreshInteractive()
                    },
                    onFailure = {
                        link = Link.OFFLINE
                        error = it.message
                    },
                )
            }
        }
    }

    /** Ties the `/api/v1/events` listener to the activity's start/stop. */
    fun setHostActive(active: Boolean) {
        hostActive = active
        if (active) {
            if (link == Link.ONLINE) startEvents()
        } else {
            stopEvents()
        }
    }

    /* ── Phase 5: cold backups ─────────────────────────────────────────── */

    fun loadBackups() {
        if (backupsLoading) return
        backupsLoading = true
        client.backups { result ->
            handler.post {
                backupsLoading = false
                result.fold(
                    onSuccess = {
                        backups = it
                        backupsLoaded = true
                        backupsError = null
                    },
                    onFailure = { backupsError = it.message },
                )
            }
        }
    }

    fun createBackup(request: CreateBackupRequest) {
        if (backupsBusy) return
        backupsBusy = true
        backupsError = null
        client.createBackup(request) { result ->
            handler.post {
                backupsBusy = false
                result.fold(
                    onSuccess = { loadBackups() },
                    onFailure = { backupsError = it.message },
                )
            }
        }
    }

    fun createBackupForCurrentChat() {
        val character = selected ?: return showError("先选择角色")
        val file = chat?.fileName ?: return showError("这个角色还没有聊天")
        createBackup(
            CreateBackupRequest(
                scope = "chat",
                target = file,
                character = character.name,
                chatFile = file,
                reason = MANUAL_BACKUP_REASON,
            ),
        )
    }

    fun restoreBackup(backupId: String) {
        if (backupsBusy) return
        backupsBusy = true
        backupsError = null
        client.restoreBackup(backupId) { result ->
            handler.post {
                backupsBusy = false
                result.fold(
                    onSuccess = {
                        loadBackups()
                        loadCharacters()
                        refreshChatsForSelected()
                        refreshOpenChat()
                    },
                    onFailure = { backupsError = it.message },
                )
            }
        }
    }

    fun select(character: Character) {
        cancelAutoReaction()
        selected = character
        chat = null
        chats = emptyList()
        interactiveState = null
        recentDiceRolls = emptyList()
        client.chats(character.name) { result ->
            onMain(result) { list ->
                chats = list
                list.maxByOrNull(ChatSummary::date)?.let { open(it.fileName) }
            }
        }
    }

    fun open(file: String) {
        val character = selected ?: return
        val sameChat = chat?.fileName == file && chat?.characterName == character.name
        if (!sameChat) {
            cancelAutoReaction()
            interactiveState = null
            recentDiceRolls = emptyList()
        }
        client.chat(character.name, file) { result ->
            onMain(result) { loaded ->
                chat = loaded
                refreshInteractive()
            }
        }
    }

    fun refreshInteractive() {
        val character = selected ?: return
        val file = chat?.fileName ?: return
        val characterName = character.name
        client.interactiveState(characterName, file) { result ->
            onMain(result) { next ->
                if (selected?.name == characterName && chat?.fileName == file) {
                    interactiveState = next
                }
            }
        }
    }

    fun refreshConnections() {
        client.connections { result -> onMain(result) { applyOverview(it) } }
    }

    fun quickSwitch(request: QuickSwitchRequest) {
        if (request.toJson().length() == 0 || quickSwitchBusy) return
        quickSwitchBusy = true
        client.quickSwitch(request) { result ->
            handler.post {
                quickSwitchBusy = false
                result.fold(
                    onSuccess = { overview ->
                        applyOverview(overview)
                        if (request.profileId != null) loadSettings()
                    },
                    onFailure = { error = it.message },
                )
            }
        }
    }

    fun updateEnableTools(enabled: Boolean) {
        enableTools = enabled
        prefs.enableTools = enabled
    }

    fun rollDice(
        formula: String,
        label: String?,
        dc: Long?,
        targetUnder: Long?,
        recordEvent: Boolean,
    ) {
        if (diceBusy) return
        val trimmed = formula.trim()
        if (trimmed.isEmpty()) {
            error = "请输入骰子公式"
            return
        }
        val character = selected
        val chatFile = chat?.fileName
        if (recordEvent && (character == null || chatFile == null)) {
            error = "记入互动事件前需先选择聊天"
            return
        }
        val request = DiceRollRequest(
            formula = trimmed,
            label = label,
            dc = dc,
            targetUnder = targetUnder,
            character = if (recordEvent) character?.name else null,
            chat = if (recordEvent) chatFile else null,
            recordEvent = recordEvent,
        )
        diceBusy = true
        client.rollDice(request) { result ->
            handler.post {
                diceBusy = false
                result.fold(
                    onSuccess = { response ->
                        recentDiceRolls = (listOf(response.result) + recentDiceRolls).take(5)
                        val event = response.widgetEvent
                        val current = interactiveState
                        if (event != null && current != null &&
                            selected?.name == character?.name && chat?.fileName == chatFile
                        ) {
                            interactiveState = current.copy(widgetEvents = current.widgetEvents + event)
                        }
                        if (recordEvent && chatFile != null) {
                            refreshInteractive()
                            maybeAutoReact()
                        }
                    },
                    onFailure = { error = it.message },
                )
            }
        }
    }

    fun setReactionMode(mode: ReactionMode) {
        val character = selected ?: return
        val file = chat?.fileName ?: return
        if (interactiveBusy) return
        interactiveBusy = true
        val request = StatePatchRequest(
            character = character.name,
            chat = file,
            reactionMode = mode,
            reason = "reaction_mode",
            source = "android_panel",
        )
        client.patchInteractiveState(request) { result ->
            handler.post {
                interactiveBusy = false
                result.fold(
                    onSuccess = { next ->
                        interactiveState = next
                        if (mode == ReactionMode.AUTO) maybeAutoReact()
                    },
                    onFailure = { error = it.message },
                )
            }
        }
    }

    fun rollbackState(targetVersion: Long) {
        val character = selected ?: return
        val file = chat?.fileName ?: return
        if (interactiveBusy) return
        interactiveBusy = true
        client.rollbackInteractiveState(character.name, file, targetVersion) { result ->
            handler.post {
                interactiveBusy = false
                result.fold(
                    onSuccess = { interactiveState = it },
                    onFailure = { error = it.message },
                )
            }
        }
    }

    fun clearWidgetEvents() {
        val character = selected ?: return
        val file = chat?.fileName ?: return
        client.consumeInteractiveEvents(character.name, file) { result ->
            onMain(result) { response ->
                interactiveState?.let { current ->
                    val ids = response.consumed.map { it.id }.toSet()
                    interactiveState = current.withConsumed(ids)
                }
            }
        }
    }

    fun triggerReactionToEvents() {
        if (live != null || reactionBusy) return
        val character = selected ?: return error("先选择角色")
        val file = chat?.fileName ?: return error("这个角色还没有聊天")
        cancelAutoReaction()
        reactionBusy = true
        client.start(
            character = character.name,
            chat = file,
            operation = "normal",
            text = null,
            quietPrompt = REACTION_QUIET_PROMPT,
            enableTools = enableTools,
        ) { result ->
            handler.post {
                reactionBusy = false
                result.fold(
                    onSuccess = { id -> follow(id) },
                    onFailure = { error = it.message },
                )
            }
        }
    }

    fun createAssistantTopic(onDone: () -> Unit = {}) {
        if (assistantCreating) return
        assistantCreating = true
        client.ensureAssistant(createChat = true) { result ->
            handler.post {
                result.fold(
                    onSuccess = { ensured ->
                        val targetName = ensured.character.name
                        val targetChat = ensured.chat
                        loadCharacters()
                        selected = Character(targetName, targetChat.orEmpty())
                        client.chats(targetName) { chatsResult ->
                            handler.post {
                                chatsResult.fold(
                                    onSuccess = { summaries ->
                                        chats = summaries
                                        val file = targetChat ?: summaries.maxByOrNull(ChatSummary::date)?.fileName
                                        if (file == null) {
                                            assistantCreating = false
                                            onDone()
                                        } else {
                                            client.chat(targetName, file) { chatResult ->
                                                handler.post {
                                                    assistantCreating = false
                                                    chatResult.fold(
                                                        onSuccess = { loaded ->
                                                            cancelAutoReaction()
                                                            interactiveState = null
                                                            recentDiceRolls = emptyList()
                                                            chat = loaded
                                                            refreshInteractive()
                                                            onDone()
                                                        },
                                                        onFailure = { error = it.message },
                                                    )
                                                }
                                            }
                                        }
                                    },
                                    onFailure = {
                                        assistantCreating = false
                                        error = it.message
                                    },
                                )
                            }
                        }
                    },
                    onFailure = {
                        assistantCreating = false
                        error = it.message
                    },
                )
            }
        }
    }

    fun send(text: String) {
        val character = selected ?: return error("先选择角色")
        val currentChat = chat ?: return error("这个角色还没有聊天")
        val trimmed = text.trim()
        if (trimmed.isEmpty()) return
        if (trimmed.startsWith("/") && !trimmed.startsWith("//")) {
            client.slash(character.name, currentChat.fileName, trimmed) { result ->
                onMain(result) {
                    val r = it.optJSONObject("result")
                    when {
                        r == null -> error = "斜杠命令返回格式错误"
                        r.optBoolean("is_error") -> error = r.optString("error_message")
                        else -> it.optJSONObject("chat")?.let { c -> chat = RustTavernApiClient.readChat(c) }
                    }
                }
            }
            return
        }
        cancelAutoReaction()
        client.start(
            character = character.name,
            chat = currentChat.fileName,
            operation = "normal",
            text = trimmed,
            enableTools = enableTools,
        ) { result ->
            onMain(result) { id ->
                client.chat(character.name, currentChat.fileName) { chatResult ->
                    onMain(chatResult) { loaded -> chat = loaded }
                }
                follow(id)
            }
        }
    }

    fun abort() {
        cancelAutoReaction()
        retryNotice = null
        client.abort(live?.generationId) { result -> onMain(result) { if (!it) error = "没有正在进行的生成" } }
    }

    fun patchSettings(patch: JSONObject) {
        client.patchSettings(patch) { result -> onMain(result) { applySettings(it) } }
    }

    fun showError(message: String) {
        error = message
    }

    fun dismissError() {
        error = null
    }

    fun takeDraft(): String? = pendingDraft.also { pendingDraft = null }

    fun scanLan() {
        if (scanningLan) return
        cancelLanScan()
        scanningLan = true
        lanScanned = false
        discoveredServers = emptyList()
        val port = runCatching { java.net.URI(connection.base).port }
            .getOrNull()
            ?.takeIf { it > 0 }
            ?: LanDiscovery.DEFAULT_PORT
        lanSession = LanDiscovery.scan(
            context = getApplication<RustTavernApp>(),
            port = port,
            onFound = { server ->
                discoveredServers = (discoveredServers + server).distinctBy { it.baseUrl }
            },
            onFinished = {
                scanningLan = false
                lanScanned = true
                lanSession = null
            },
        )
    }

    fun cancelLanScan() {
        lanSession?.cancel()
        lanSession = null
        scanningLan = false
    }

    override fun onCleared() {
        stream?.cancel()
        stopEvents()
        cancelAutoReaction()
        cancelLanScan()
        super.onCleared()
    }

    /** Posts to the main thread and shows a failure in `error`. */
    private fun <T> onMain(result: Result<T>, then: (T) -> Unit) {
        handler.post {
            result.fold(then) { error = it.message }
        }
    }

    private fun startEvents() {
        if (!hostActive || events != null || eventsReconnect != null) return
        val token = ++eventsToken
        events = client.events(
            onOpen = {
                handler.post {
                    if (token == eventsToken) eventsFailures = 0
                }
            },
            onMessage = { message ->
                handler.post {
                    if (token == eventsToken) handleSyncEvent(message)
                }
            },
            onClosed = {
                handler.post {
                    if (token == eventsToken) {
                        events = null
                        if (hostActive) scheduleEventsReconnect()
                    }
                }
            },
        )
    }

    private fun stopEvents() {
        eventsToken++
        events?.cancel()
        events = null
        eventsReconnect?.let { handler.removeCallbacks(it) }
        eventsReconnect = null
        eventsFailures = 0
    }

    private fun scheduleEventsReconnect() {
        if (eventsReconnect != null) return
        eventsFailures += 1
        val runnable = Runnable {
            eventsReconnect = null
            if (hostActive && link == Link.ONLINE) startEvents()
        }
        eventsReconnect = runnable
        handler.postDelayed(runnable, syncReconnectDelayMs(eventsFailures))
    }

    private fun handleSyncEvent(message: SseMessage) {
        val changed = parseResourceChanged(message) ?: return
        if (changed.originClientId == client.clientId) return
        for (slice in syncSlicesFor(changed.resource)) {
            when (slice) {
                SyncSlice.CHARACTERS -> loadCharacters()
                SyncSlice.CHATS -> {
                    refreshChatsForSelected()
                    refreshOpenChat()
                }
                SyncSlice.CHAT_MESSAGES -> refreshOpenChat()
                SyncSlice.SETTINGS -> loadSettings()
                SyncSlice.CONNECTIONS -> refreshConnections()
                SyncSlice.PRESETS -> loadPresets()
                SyncSlice.BACKUPS -> if (backupsLoaded) loadBackups()
            }
        }
    }

    private fun refreshChatsForSelected() {
        val character = selected ?: return
        val name = character.name
        client.chats(name) { result ->
            onMain(result) { list ->
                if (selected?.name == name) chats = list
            }
        }
    }

    private fun refreshOpenChat() {
        val character = selected ?: return
        val file = chat?.fileName ?: return
        client.chat(character.name, file) { result ->
            onMain(result) { loaded ->
                if (selected?.name == character.name && chat?.fileName == file) {
                    chat = loaded
                    refreshInteractive()
                }
            }
        }
    }

    private fun follow(id: String) {
        live = Live(id)
        retryNotice = null
        stream = client.stream(
            generationId = id,
            onFrame = { frame -> onMain(Result.success(frame)) { applyFrame(it) } },
            onClosed = { result ->
                handler.post {
                    if (live?.generationId == id) {
                        retryNotice = null
                        live = null
                        error = if (result.isFailure) {
                            result.exceptionOrNull()?.message ?: "事件流读取失败"
                        } else {
                            "事件流提前结束，生成未完成"
                        }
                    }
                }
            },
        )
    }

    private fun applyFrame(frame: StreamFrame) {
        when (frame) {
            StreamFrame.Started -> Unit
            is StreamFrame.Delta -> {
                retryNotice = null
                live?.let { current ->
                    live = current.copy(
                        text = current.text + frame.text,
                        reasoning = current.reasoning + frame.reasoning,
                    )
                }
            }
            is StreamFrame.RetryScheduled -> {
                live = live?.copy(text = "", reasoning = "", toolRuns = emptyList())
                retryNotice = RetryNotice(
                    attempt = frame.attempt,
                    maxRetries = frame.maxRetries,
                    delayMs = frame.delayMs,
                    reason = frame.reason,
                    scheduledAtMs = SystemClock.elapsedRealtime(),
                )
            }
            is StreamFrame.ToolCallRequest -> applyToolCallRequest(frame)
            is StreamFrame.ToolResult -> applyToolResult(frame)
            is StreamFrame.Done -> {
                retryNotice = null
                applyDone(frame)
            }
            is StreamFrame.Error -> {
                retryNotice = null
                live = null
                cancelAutoReaction()
                error = "[${frame.code}] ${frame.message}"
            }
        }
    }

    private fun applyToolCallRequest(frame: StreamFrame.ToolCallRequest) {
        val current = live ?: return
        val run = ToolRun(
            callId = frame.callId,
            name = frame.name,
            arguments = frame.arguments,
            ok = true,
            content = "",
            data = null,
            cardKind = null,
            pending = true,
            delegated = frame.delegated,
        )
        val index = current.toolRuns.indexOfFirst { it.callId == frame.callId }
        val runs = if (index >= 0) {
            current.toolRuns.toMutableList().also { it[index] = run }
        } else {
            current.toolRuns + run
        }
        live = current.copy(toolRuns = runs)
        if (frame.delegated) submitUnsupportedDelegatedTool(current.generationId, frame.callId, frame.name)
    }

    private fun applyToolResult(frame: StreamFrame.ToolResult) {
        val current = live ?: return
        val index = current.toolRuns.indexOfFirst { it.callId == frame.callId }
        val existing = current.toolRuns.getOrNull(index)
        val run = ToolRun(
            callId = frame.callId,
            name = frame.name.ifEmpty { existing?.name.orEmpty() },
            arguments = existing?.arguments.orEmpty(),
            ok = frame.ok,
            content = frame.content,
            data = frame.data,
            cardKind = frame.cardKind ?: existing?.cardKind,
            pending = false,
            delegated = existing?.delegated ?: (frame.name !in BUILTIN_TOOL_NAMES),
        )
        val runs = if (index >= 0) {
            current.toolRuns.toMutableList().also { it[index] = run }
        } else {
            current.toolRuns + run
        }
        live = current.copy(toolRuns = runs)
    }

    private fun applyDone(frame: StreamFrame.Done) {
        val current = live
        live = null
        val history = chat
        val index = frame.messageIndex
        if (index == null) {
            pendingDraft = frame.text
            return
        }
        if (history != null) {
            val message = Message(
                name = history.characterName,
                isUser = false,
                isSystem = false,
                mes = frame.text,
                reasoning = current?.reasoning?.takeIf { it.isNotEmpty() },
                toolRuns = current?.toolRuns.orEmpty().map { it.copy(pending = false) },
            )
            chat = history.copy(messages = history.messages.toMutableList().also { list ->
                if (index < list.size) list[index] = message else list += message
            })
            open(history.fileName)
        } else {
            refreshInteractive()
        }
    }

    private fun submitUnsupportedDelegatedTool(generationId: String, callId: String, name: String) {
        val request = ToolResultSubmitRequest(
            callId = callId,
            ok = false,
            content = "Android 客户端未运行 Pi 扩展，无法执行扩展工具 $name",
            data = null,
            cardKind = null,
        )
        client.submitToolResult(generationId, request) { result ->
            if (result.isFailure) {
                handler.post {
                    if (live?.generationId == generationId) {
                        error = result.exceptionOrNull()?.message ?: "提交扩展工具结果失败"
                    }
                }
            }
        }
    }

    private fun maybeAutoReact() {
        val current = interactiveState ?: return
        if (current.reactionMode != ReactionMode.AUTO) return
        if (current.pendingEvents.isEmpty()) return
        if (live != null || reactionBusy) return
        val character = selected ?: return
        val file = chat?.fileName ?: return
        cancelAutoReaction()
        val runnable = Runnable {
            autoReaction = null
            val latest = interactiveState
            if (selected?.name == character.name &&
                chat?.fileName == file &&
                live == null &&
                !reactionBusy &&
                latest != null &&
                latest.reactionMode == ReactionMode.AUTO &&
                latest.pendingEvents.isNotEmpty()
            ) {
                triggerReactionToEvents()
            }
        }
        autoReaction = runnable
        handler.postDelayed(runnable, AUTO_REACTION_DELAY_MS)
    }

    private fun cancelAutoReaction() {
        autoReaction?.let { handler.removeCallbacks(it) }
        autoReaction = null
    }

    private fun loadCharacters() {
        client.listCharacters { result ->
            onMain(result) { list ->
                characters = list
                selected?.let { current ->
                    selected = list.firstOrNull { it.name == current.name } ?: current
                }
            }
        }
    }

    private fun loadPresets() {
        client.presets { result -> onMain(result) { presets = it } }
    }

    private fun loadSettings() {
        client.settings { result -> onMain(result) { applySettings(it) } }
    }

    private fun applyOverview(overview: ConnectionsOverview) {
        connectionsOverview = overview
        model = overview.active.model.takeIf { it.isNotBlank() }
        preset = overview.active.preset?.takeIf { it.isNotBlank() }
    }

    private fun applySettings(settings: JSONObject) {
        val oai = settings.optJSONObject("sillytavern")?.optJSONObject("oai_settings")
        model = oai?.optStringOrNull("custom_model")
        preset = oai?.optStringOrNull("preset_settings_openai")
    }
}
