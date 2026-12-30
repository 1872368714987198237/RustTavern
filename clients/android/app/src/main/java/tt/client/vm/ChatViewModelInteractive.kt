package tt.client.vm

import tt.client.data.consumeInteractiveEvents
import tt.client.data.createBackup
import tt.client.data.ensureAssistant
import tt.client.data.interactiveCards
import tt.client.data.patchInteractiveState
import tt.client.data.promptAssemble
import tt.client.data.recordInteractiveEvent
import tt.client.data.restoreBackup
import tt.client.data.rollDice
import tt.client.data.rollbackInteractiveState
import tt.client.model.Character
import tt.client.model.ChatSummary
import tt.client.model.CreateBackupRequest
import tt.client.model.DiceRollRequest
import tt.client.model.MANUAL_BACKUP_REASON
import tt.client.model.PromptAssembleRequest
import tt.client.model.REACTION_QUIET_PROMPT
import tt.client.model.ReactionMode
import tt.client.model.StatePatchRequest
import tt.client.model.WidgetCardAction
import tt.client.model.WidgetEventRecordRequest
import tt.client.model.optLongOrNull
import tt.client.model.optStringOrNull
import tt.client.data.backups
import tt.client.data.interactiveState

fun ChatViewModel.refreshInteractive() {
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

private fun ChatViewModel.refreshCards(characterName: String, fileName: String) {
    client.interactiveCards(characterName, fileName) { result ->
        onMain(result) { cards ->
            if (selected?.name == characterName && chat?.fileName == fileName) {
                widgetCards = cards
            }
        }
    }
}

/* ── Phase 5: cold backups ─────────────────────────────────────────── */

fun ChatViewModel.loadBackups() {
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

fun ChatViewModel.createBackup(request: CreateBackupRequest) {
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

fun ChatViewModel.createBackupForCurrentChat() {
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

fun ChatViewModel.restoreBackup(backupId: String) {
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

/* ── Wave B: dice, interactive state, widget events ────────────────── */

fun ChatViewModel.rollDice(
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

fun ChatViewModel.setReactionMode(mode: ReactionMode) {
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

fun ChatViewModel.rollbackState(targetVersion: Long) {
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

fun ChatViewModel.clearWidgetEvents() {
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

fun ChatViewModel.triggerReactionToEvents() {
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

fun ChatViewModel.executeCardAction(action: WidgetCardAction) {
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

/* ── Prompt inspector & assistant topics ───────────────────────────── */

fun ChatViewModel.loadPromptInspect() {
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

fun ChatViewModel.createAssistantTopic(onDone: () -> Unit = {}) {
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
