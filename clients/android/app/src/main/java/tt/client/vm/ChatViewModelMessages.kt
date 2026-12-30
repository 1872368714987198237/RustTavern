package tt.client.vm

import tt.client.data.ApiException
import tt.client.data.RustTavernApiClient
import tt.client.model.ChatConflict
import tt.client.model.CheckpointRequest
import tt.client.model.Message
import tt.client.model.parseConflictDetails

/* ── Phase 6: pagination, message ops, conflict resolution ───────────── */

/** Loads the previous `tail` page and prepends it; dedupes by `message_id`. */
fun ChatViewModel.loadOlderMessages() {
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

fun ChatViewModel.editMessage(index: Int, newText: String) {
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

fun ChatViewModel.deleteMessage(index: Int) {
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

fun ChatViewModel.regenerateMessage(index: Int) {
    val current = chat ?: return
    if (index !in current.messages.indices) return
    if (index != current.messages.lastIndex) {
        showError("只能重新生成最后一条消息；更早的消息可用「回档到此并存分支」")
        return
    }
    runGeneration(if (current.messages[index].isUser) "regenerate" else "swipe")
}

fun ChatViewModel.continueGeneration() {
    runGeneration("continue")
}

fun ChatViewModel.impersonate() {
    runGeneration("impersonate")
}

/** Rolls the chat back to `index` (inclusive) and keeps the old tail as a branch. */
fun ChatViewModel.checkpointAt(index: Int, branchLabel: String? = null) {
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

fun ChatViewModel.dismissConflict() {
    conflict = null
}

/** Conflict resolution: drop local edits and show the server's latest chat. */
fun ChatViewModel.resolveConflictLoadLatest() {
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
fun ChatViewModel.resolveConflictKeepLocal() {
    val pending = conflict ?: return
    conflict = null
    val keepWindow = maxOf(CHAT_TAIL_PAGE, pending.localMessages.size)
    saveChat(pending.character, pending.fileName, pending.localMessages, pending.currentHash, keepWindow)
}

/** Conflict resolution: save local edits as a new sibling chat file. */
fun ChatViewModel.resolveConflictSaveAsBranch() {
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

fun ChatViewModel.send(text: String) {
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

private fun ChatViewModel.runGeneration(operation: String) {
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
private fun ChatViewModel.mutateChat(transform: (List<Message>) -> List<Message>) {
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
private fun ChatViewModel.saveChat(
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
