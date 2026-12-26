package tt.client

import android.app.Application
import android.os.Handler
import android.os.SystemClock
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import okhttp3.Call
import org.json.JSONObject

/** Page size for `?tail=` chat loads and older-message pagination. */
const val CHAT_TAIL_PAGE = 80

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
    var conflict by mutableStateOf<ChatConflict?>(null)
        private set
    var widgetCards by mutableStateOf<WidgetCardsResponse?>(null)
        private set
    var promptInspect by mutableStateOf<PromptInspectResponse?>(null)
        private set
    var promptInspectBusy by mutableStateOf(false)
        private set
    var promptInspectError by mutableStateOf<String?>(null)
        private set
    var loadingOlder by mutableStateOf(false)
        private set
    var chatBusy by mutableStateOf(false)
        private set
    var notice by mutableStateOf<String?>(null)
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
    private var lastRevision = 0L
    private var openRequestToken = 0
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
        conflict = null
        widgetCards = null
        promptInspect = null
        promptInspectError = null
        notice = null
        if (serverChanged) {
            lastRevision = 0L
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
        openRequestToken++
        selected = character
        chat = null
        chats = emptyList()
        interactiveState = null
        widgetCards = null
        conflict = null
        promptInspect = null
        promptInspectError = null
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
        val characterName = character.name
        val token = ++openRequestToken
        val sameChat = chat?.fileName == file && chat?.characterName == characterName
        if (!sameChat) {
            cancelAutoReaction()
            interactiveState = null
            widgetCards = null
            recentDiceRolls = emptyList()
            conflict = null
            promptInspect = null
            promptInspectError = null
        }
        client.chat(characterName, file, tail = CHAT_TAIL_PAGE) { result ->
            onMain(result) { loaded ->
                if (token == openRequestToken && selected?.name == characterName) {
                    chat = loaded
                    refreshInteractive()
                }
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
        refreshCards(characterName, file)
    }

    private fun refreshCards(characterName: String, fileName: String) {
        client.interactiveCards(characterName, fileName) { result ->
            onMain(result) { cards ->
                if (selected?.name == characterName && chat?.fileName == fileName) {
                    widgetCards = cards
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
                refreshOpenChat()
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

    fun dismissNotice() {
        notice = null
    }

    /* ── Phase 6: pagination, message ops, conflict resolution, cards ──── */

    /** Loads the previous `tail` page and prepends it; dedupes by `message_id`. */
    fun loadOlderMessages() {
        val character = selected ?: return
        val current = chat ?: return
        if (loadingOlder || !current.hasMore) return
        val characterName = character.name
        val fileName = current.fileName
        val before = if (current.offset > 0) current.offset else current.messages.size
        loadingOlder = true
        client.chat(characterName, fileName, tail = CHAT_TAIL_PAGE, before = before) { result ->
            handler.post {
                loadingOlder = false
                result.fold(
                    onSuccess = { page ->
                        val latest = chat
                        if (latest != null && selected?.name == characterName && latest.fileName == fileName) {
                            val knownIds = latest.messages.mapNotNull { it.messageId }.toSet()
                            val prefix = if (knownIds.isEmpty()) {
                                page.messages
                            } else {
                                page.messages.filter { it.messageId == null || it.messageId !in knownIds }
                            }
                            chat = latest.copy(
                                messages = prefix + latest.messages,
                                offset = page.offset,
                                hasMore = page.hasMore,
                                totalMessages = maxOf(latest.totalMessages, page.totalMessages),
                                chatHash = page.chatHash.ifEmpty { latest.chatHash },
                            )
                        }
                    },
                    onFailure = { error = it.message },
                )
            }
        }
    }

    fun editMessage(index: Int, newText: String) {
        val current = chat ?: return
        if (index !in current.messages.indices) return
        val absolute = current.offset + index
        mutateChat { full ->
            if (absolute !in full.indices) {
                full
            } else {
                full.toMutableList().also { it[absolute] = it[absolute].copy(mes = newText) }
            }
        }
    }

    fun deleteMessage(index: Int) {
        val current = chat ?: return
        if (index !in current.messages.indices) return
        val absolute = current.offset + index
        mutateChat { full ->
            if (absolute !in full.indices) {
                full
            } else {
                full.toMutableList().also { it.removeAt(absolute) }
            }
        }
    }

    fun regenerateMessage(index: Int) {
        val current = chat ?: return
        if (index !in current.messages.indices) return
        if (index != current.messages.lastIndex) {
            showError("只能重新生成最后一条消息；更早的消息可用「回档到此并存分支」")
            return
        }
        runGeneration(if (current.messages[index].isUser) "regenerate" else "swipe")
    }

    fun continueGeneration() {
        runGeneration("continue")
    }

    fun impersonate() {
        runGeneration("impersonate")
    }

    /** Rolls the chat back to `index` (inclusive) and keeps the old tail as a branch. */
    fun checkpointAt(index: Int, branchLabel: String? = null) {
        val character = selected ?: return showError("先选择角色")
        val current = chat ?: return showError("这个角色还没有聊天")
        if (index !in current.messages.indices) return
        if (chatBusy) return
        val characterName = character.name
        val fileName = current.fileName
        val keepUntil = current.offset + index
        chatBusy = true
        client.checkpoint(
            CheckpointRequest(
                character = characterName,
                chatFile = fileName,
                keepUntilIndex = keepUntil,
                saveBranch = true,
                branchLabel = branchLabel?.trim()?.takeIf { it.isNotEmpty() },
            ),
        ) { result ->
            handler.post {
                chatBusy = false
                result.fold(
                    onSuccess = { response ->
                        if (selected?.name == characterName && chat?.fileName == fileName) {
                            refreshChatsForSelected()
                            refreshOpenChat()
                        }
                        val branch = response.branchFile
                        notice = if (branch != null) {
                            "已回档到第 ${keepUntil + 1} 条，原对话已存为分支：$branch"
                        } else {
                            "已回档到第 ${keepUntil + 1} 条（剩余 ${response.remainingMessages} 条）"
                        }
                    },
                    onFailure = { error = it.message },
                )
            }
        }
    }

    fun dismissConflict() {
        conflict = null
    }

    /** Conflict resolution: drop local edits and show the server's latest chat. */
    fun resolveConflictLoadLatest() {
        val pending = conflict ?: return
        conflict = null
        val current = chat
        if (current == null || current.fileName != pending.fileName || selected?.name != pending.character) {
            open(pending.fileName)
            return
        }
        chat = current.copy(
            messages = pending.latestMessages,
            chatHash = pending.currentHash,
            totalMessages = pending.latestMessages.size,
            offset = 0,
            hasMore = false,
        )
        refreshInteractive()
    }

    /** Conflict resolution: overwrite the server with local edits using its new hash. */
    fun resolveConflictKeepLocal() {
        val pending = conflict ?: return
        conflict = null
        val keepWindow = maxOf(CHAT_TAIL_PAGE, pending.localMessages.size)
        saveChat(pending.character, pending.fileName, pending.localMessages, pending.currentHash, keepWindow)
    }

    /** Conflict resolution: save local edits as a new sibling chat file. */
    fun resolveConflictSaveAsBranch() {
        val pending = conflict ?: return
        if (chatBusy) return
        chatBusy = true
        client.createChat(pending.character, pending.localMessages) { result ->
            handler.post {
                chatBusy = false
                result.fold(
                    onSuccess = { created ->
                        conflict = null
                        refreshChatsForSelected()
                        if (selected?.name == pending.character) open(created.fileName)
                        notice = "本地内容已另存为分支：${created.fileName}"
                    },
                    onFailure = { error = it.message },
                )
            }
        }
    }

    fun executeCardAction(action: WidgetCardAction) {
        val character = selected ?: return showError("先选择角色")
        val file = chat?.fileName ?: return showError("这个角色还没有聊天")
        val characterName = character.name
        val payload = action.payload
        when (action.eventType) {
            "dice_roll" -> {
                val formula = payload.optString("formula").trim()
                if (formula.isEmpty()) return showError("卡片动作缺少骰子公式")
                rollDice(
                    formula = formula,
                    label = payload.optStringOrNull("label") ?: action.summary.takeIf { it.isNotBlank() },
                    dc = payload.optLongOrNull("dc"),
                    targetUnder = payload.optLongOrNull("target_under"),
                    recordEvent = true,
                )
            }
            else -> {
                if (interactiveBusy) return
                interactiveBusy = true
                val request = WidgetEventRecordRequest(
                    character = characterName,
                    chat = file,
                    source = payload.optStringOrNull("source") ?: "native_cards",
                    event = payload.optStringOrNull("event") ?: action.id,
                    summary = payload.optStringOrNull("summary") ?: action.summary,
                    statePatch = payload.optJSONObject("state_patch"),
                    reaction = payload.optStringOrNull("reaction")?.let { wire ->
                        ReactionMode.entries.firstOrNull { it.wire == wire }
                    },
                )
                client.recordInteractiveEvent(request) { result ->
                    handler.post {
                        interactiveBusy = false
                        result.fold(
                            onSuccess = { recorded ->
                                if (selected?.name == characterName && chat?.fileName == file) {
                                    interactiveState = recorded.state
                                }
                                refreshCards(characterName, file)
                                maybeAutoReact()
                            },
                            onFailure = { error = it.message },
                        )
                    }
                }
            }
        }
    }

    fun loadPromptInspect() {
        val character = selected ?: return showError("先选择角色")
        val file = chat?.fileName ?: return showError("这个角色还没有聊天")
        if (promptInspectBusy) return
        promptInspectBusy = true
        promptInspectError = null
        val characterName = character.name
        client.promptAssemble(PromptAssembleRequest(character = characterName, chat = file)) { result ->
            handler.post {
                promptInspectBusy = false
                result.fold(
                    onSuccess = {
                        if (selected?.name == characterName && chat?.fileName == file) {
                            promptInspect = it
                        }
                    },
                    onFailure = { promptInspectError = it.message ?: "Prompt 组装失败" },
                )
            }
        }
    }

    private fun runGeneration(operation: String) {
        if (live != null) return showError("正在生成中")
        val character = selected ?: return showError("先选择角色")
        val file = chat?.fileName ?: return showError("这个角色还没有聊天")
        cancelAutoReaction()
        client.start(
            character = character.name,
            chat = file,
            operation = operation,
            text = null,
            enableTools = enableTools,
        ) { result ->
            onMain(result) { id ->
                refreshOpenChat()
                follow(id)
            }
        }
    }

    /** Applies [transform] to the full chat, fetching missing pages when paginated. */
    private fun mutateChat(transform: (List<Message>) -> List<Message>) {
        val character = selected ?: return showError("先选择角色")
        val current = chat ?: return showError("这个角色还没有聊天")
        if (chatBusy) return
        val characterName = character.name
        val fileName = current.fileName
        val keepWindow = maxOf(CHAT_TAIL_PAGE, current.messages.size)
        if (current.hasMore || current.offset > 0) {
            chatBusy = true
            client.chat(characterName, fileName) { result ->
                handler.post {
                    if (result.isFailure) {
                        chatBusy = false
                        error = result.exceptionOrNull()?.message
                        return@post
                    }
                    val full = result.getOrNull() ?: return@post
                    saveChat(characterName, fileName, transform(full.messages), full.chatHash, keepWindow)
                }
            }
        } else {
            saveChat(characterName, fileName, transform(current.messages), current.chatHash, keepWindow)
        }
    }

    /** Sends `PUT /api/v1/chats/{character}/{file}` with `base_hash`; 409 opens the dialog. */
    private fun saveChat(
        character: String,
        file: String,
        messages: List<Message>,
        baseHash: String?,
        keepWindow: Int,
    ) {
        chatBusy = true
        client.saveChat(character, file, messages, baseHash) { result ->
            handler.post {
                chatBusy = false
                result.fold(
                    onSuccess = { saved ->
                        val current = chat
                        if (selected?.name == character && current?.fileName == file) {
                            val window = messages.takeLast(keepWindow.coerceAtLeast(1))
                            val offset = messages.size - window.size
                            chat = current.copy(
                                messages = window,
                                offset = offset,
                                hasMore = offset > 0,
                                totalMessages = messages.size,
                                chatHash = saved.chatHash.ifEmpty { current.chatHash },
                            )
                        }
                        conflict = null
                        refreshChatsForSelected()
                    },
                    onFailure = { failure ->
                        val api = failure as? ApiException
                        val details = api?.details
                        if (api?.code == "conflict" && details != null) {
                            val parsed = parseConflictDetails(details)
                            conflict = ChatConflict(
                                character = character,
                                fileName = file,
                                localMessages = messages,
                                currentHash = parsed.currentHash,
                                latestMessages = parsed.latestMessages,
                                latestMetadata = parsed.latestMetadata,
                            )
                        } else {
                            error = failure.message
                        }
                    },
                )
            }
        }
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
            sinceRevision = lastRevision,
            onOpen = {
                handler.post {
                    if (token == eventsToken) {
                        val reconnected = eventsFailures > 0
                        eventsFailures = 0
                        if (reconnected) refreshAll()
                    }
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
        handler.postDelayed(runnable, syncReconnectDelayMs(eventsFailures, Math.random()))
    }

    private fun handleSyncEvent(message: SseMessage) {
        message.id?.toLongOrNull()?.let { if (it > lastRevision) lastRevision = it }
        parseResync(message)?.let { resync ->
            resync.currentRevision?.let { if (it > lastRevision) lastRevision = it }
            refreshAll()
            return
        }
        val changed = parseResourceChanged(message) ?: return
        changed.revision?.let { if (it > lastRevision) lastRevision = it }
        if (changed.originClientId == client.clientId) return
        if (changed.action == "generation_started") {
            handleGenerationStarted(changed)
            return
        }
        for (slice in syncSlicesFor(changed.resource)) {
            when (slice) {
                SyncSlice.CHARACTERS -> loadCharacters()
                SyncSlice.CHATS -> {
                    if (targetBelongsToSelected(changed.target)) refreshChatsForSelected()
                    if (targetAffectsOpenChat(changed)) refreshOpenChat()
                }
                SyncSlice.CHAT_MESSAGES -> if (targetAffectsOpenChat(changed)) refreshOpenChat()
                SyncSlice.SETTINGS -> loadSettings()
                SyncSlice.CONNECTIONS -> refreshConnections()
                SyncSlice.PRESETS -> loadPresets()
                SyncSlice.BACKUPS -> if (backupsLoaded) loadBackups()
                SyncSlice.WORLD_INFO -> Unit
                SyncSlice.GROUPS -> Unit
                SyncSlice.VARIABLES -> refreshInteractive()
                SyncSlice.QUICK_REPLIES -> Unit
                SyncSlice.EXTENSIONS -> refreshInteractive()
            }
        }
    }

    private fun handleGenerationStarted(changed: ResourceChanged) {
        val generationId = changed.generationId ?: return
        if (!targetAffectsOpenChat(changed)) return
        if (live != null || reactionBusy) return
        cancelAutoReaction()
        follow(generationId, remote = true)
    }

    private fun targetAffectsOpenChat(changed: ResourceChanged): Boolean {
        val character = selected ?: return false
        val file = chat?.fileName ?: return false
        return chatTargetMatches(changed.target, character.name, file)
    }

    private fun targetBelongsToSelected(target: String?): Boolean {
        val value = target?.trim().orEmpty()
        if (value.isEmpty()) return true
        val name = selected?.name ?: return false
        return value == name || value.startsWith("$name/")
    }

    private fun refreshAll() {
        loadCharacters()
        refreshChatsForSelected()
        refreshOpenChat()
        loadPresets()
        loadSettings()
        refreshConnections()
        if (backupsLoaded) loadBackups()
        refreshInteractive()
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
        val current = chat ?: return
        val characterName = character.name
        val fileName = current.fileName
        val window = maxOf(CHAT_TAIL_PAGE, current.messages.size)
        client.chat(characterName, fileName, tail = window) { result ->
            onMain(result) { loaded ->
                if (selected?.name == characterName && chat?.fileName == fileName) {
                    chat = loaded
                    refreshInteractive()
                }
            }
        }
    }

    private fun follow(id: String, remote: Boolean = false) {
        stream?.cancel()
        live = Live(id, remote = remote)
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
        retryNotice = null
        if (current?.remote == true) {
            // Another device persisted the reply; reload the open chat window.
            refreshOpenChat()
            return
        }
        val history = chat
        val index = frame.messageIndex
        if (index == null) {
            pendingDraft = frame.text
            return
        }
        if (history != null) {
            val local = index - history.offset
            val message = Message(
                name = history.characterName,
                isUser = false,
                isSystem = false,
                mes = frame.text,
                reasoning = current?.reasoning?.takeIf { it.isNotEmpty() },
                toolRuns = current?.toolRuns.orEmpty().map { it.copy(pending = false) },
            )
            chat = history.copy(messages = history.messages.toMutableList().also { list ->
                if (local in list.indices) list[local] = message else list += message
            })
            refreshOpenChat()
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
