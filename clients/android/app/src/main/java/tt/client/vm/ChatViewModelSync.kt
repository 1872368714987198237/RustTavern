package tt.client.vm

import android.os.SystemClock
import tt.client.data.LanDiscovery
import tt.client.data.events
import tt.client.data.stream
import tt.client.data.submitToolResult
import tt.client.model.AUTO_REACTION_DELAY_MS
import tt.client.model.BUILTIN_TOOL_NAMES
import tt.client.model.Link
import tt.client.model.Live
import tt.client.model.Message
import tt.client.model.ReactionMode
import tt.client.sync.ResourceChanged
import tt.client.model.RetryNotice
import tt.client.model.ToolResultSubmitRequest
import tt.client.model.ToolRun
import tt.client.sync.SseMessage
import tt.client.sync.StreamFrame
import tt.client.sync.SyncSlice
import tt.client.sync.chatTargetMatches
import tt.client.sync.parseResync
import tt.client.sync.parseResourceChanged
import tt.client.sync.syncReconnectDelayMs
import tt.client.sync.syncSlicesFor
import tt.client.ui.RustTavernApp

/* ── Global sync events ────────────────────────────────────────────── */

internal fun ChatViewModel.startEvents() {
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

internal fun ChatViewModel.stopEvents() {
    eventsToken++
    events?.cancel()
    events = null
    eventsReconnect?.let { handler.removeCallbacks(it) }
    eventsReconnect = null
    eventsFailures = 0
}

private fun ChatViewModel.scheduleEventsReconnect() {
    if (eventsReconnect != null) return
    eventsFailures += 1
    val runnable = Runnable {
        eventsReconnect = null
        if (hostActive && link == Link.ONLINE) startEvents()
    }
    eventsReconnect = runnable
    handler.postDelayed(runnable, syncReconnectDelayMs(eventsFailures, Math.random()))
}

private fun ChatViewModel.handleSyncEvent(message: SseMessage) {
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

private fun ChatViewModel.handleGenerationStarted(changed: ResourceChanged) {
    val generationId = changed.generationId ?: return
    if (!targetAffectsOpenChat(changed)) return
    if (live != null || reactionBusy) return
    cancelAutoReaction()
    follow(generationId, remote = true)
}

private fun ChatViewModel.targetAffectsOpenChat(changed: ResourceChanged): Boolean {
    val character = selected ?: return false
    val file = chat?.fileName ?: return false
    return chatTargetMatches(changed.target, character.name, file)
}

private fun ChatViewModel.targetBelongsToSelected(target: String?): Boolean {
    val value = target?.trim().orEmpty()
    if (value.isEmpty()) return true
    val name = selected?.name ?: return false
    return value == name || value.startsWith("$name/")
}

private fun ChatViewModel.refreshAll() {
    loadCharacters()
    refreshChatsForSelected()
    refreshOpenChat()
    loadPresets()
    loadSettings()
    refreshConnections()
    if (backupsLoaded) loadBackups()
    refreshInteractive()
}

/* ── Generation stream ─────────────────────────────────────────────── */

internal fun ChatViewModel.follow(id: String, remote: Boolean = false) {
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

private fun ChatViewModel.applyFrame(frame: StreamFrame) {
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

private fun ChatViewModel.applyToolCallRequest(frame: StreamFrame.ToolCallRequest) {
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

private fun ChatViewModel.applyToolResult(frame: StreamFrame.ToolResult) {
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

private fun ChatViewModel.applyDone(frame: StreamFrame.Done) {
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

private fun ChatViewModel.submitUnsupportedDelegatedTool(generationId: String, callId: String, name: String) {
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

/* ── Auto reaction & LAN scan ──────────────────────────────────────── */

internal fun ChatViewModel.maybeAutoReact() {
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

internal fun ChatViewModel.cancelAutoReaction() {
    autoReaction?.let { handler.removeCallbacks(it) }
    autoReaction = null
}

fun ChatViewModel.scanLan() {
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

internal fun ChatViewModel.cancelLanScan() {
    lanSession?.cancel()
    lanSession = null
    scanningLan = false
}
