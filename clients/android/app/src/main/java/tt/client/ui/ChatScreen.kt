package tt.client.ui

import android.os.SystemClock
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.MenuBook
import androidx.compose.material.icons.filled.ArrowDropDown
import androidx.compose.material.icons.filled.CloudUpload
import androidx.compose.material.icons.filled.ReceiptLong
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import java.util.Locale
import kotlinx.coroutines.delay
import tt.client.model.ChatConflict
import tt.client.model.Link
import tt.client.model.Message
import tt.client.model.ReactionMode
import tt.client.model.RetryNotice
import tt.client.model.retryRemainingMs
import tt.client.vm.ChatViewModel
import tt.client.vm.checkpointAt
import tt.client.vm.clearWidgetEvents
import tt.client.vm.continueGeneration
import tt.client.vm.deleteMessage
import tt.client.vm.dismissConflict
import tt.client.vm.editMessage
import tt.client.vm.impersonate
import tt.client.vm.loadOlderMessages
import tt.client.vm.regenerateMessage
import tt.client.vm.resolveConflictKeepLocal
import tt.client.vm.resolveConflictLoadLatest
import tt.client.vm.resolveConflictSaveAsBranch
import tt.client.vm.send
import tt.client.vm.setReactionMode
import tt.client.vm.triggerReactionToEvents

/**
 * The chat: top bar with quick-switch / interactive / prompt inspector
 * triggers, a lazy message list keyed by stable `message_id` + contentType
 * with older-message pagination, the widget event queue bar, the capsule
 * composer and the 409 conflict resolution dialog.
 */
@Composable
fun ChatScreen(vm: ChatViewModel, onCharacters: () -> Unit, onSettings: () -> Unit) {
    val chat = vm.chat
    val live = vm.live
    var draft by remember { mutableStateOf("") }
    var showQuickSwitch by remember { mutableStateOf(false) }
    var showInteractive by remember { mutableStateOf(false) }
    var showBackups by remember { mutableStateOf(false) }
    var showPromptInspect by remember { mutableStateOf(false) }

    // An impersonated reply comes back as a draft.
    val pending = vm.pendingDraft
    LaunchedEffect(pending) {
        pending?.let { draft = it; vm.takeDraft() }
    }

    val listState = rememberLazyListState()
    val messages = chat?.messages.orEmpty()
    val hasOlder = chat?.hasMore == true
    val lastKey = messages.lastOrNull()?.stableKey
    val liveLength = live?.let { it.text.length + it.reasoning.length + it.toolRuns.size } ?: 0
    LaunchedEffect(lastKey, liveLength, chat?.fileName, chat?.totalMessages) {
        if (lastKey != null) {
            val header = if (chat?.hasMore == true) 1 else 0
            val liveItem = if (live != null) 1 else 0
            val lastIndex = header + messages.size + liveItem
            listState.animateScrollToItem(lastIndex.coerceAtLeast(0))
        }
    }

    Column(Modifier.fillMaxSize().imePadding()) {
        TopBar(
            vm = vm,
            onCharacters = onCharacters,
            onSettings = onSettings,
            onQuickSwitch = { showQuickSwitch = true },
            onInteractive = { showInteractive = true },
            onBackups = { showBackups = true },
            onPromptInspect = { showPromptInspect = true },
        )
        LazyColumn(Modifier.weight(1f).fillMaxWidth(), state = listState) {
            if (hasOlder) {
                item(key = "load_older") {
                    Box(
                        Modifier.fillMaxWidth().padding(vertical = 6.dp),
                        contentAlignment = Alignment.Center,
                    ) {
                        Text(
                            if (vm.loadingOlder) "正在加载更早消息…" else "加载更早消息",
                            color = Accent,
                            fontSize = 13.sp,
                            fontWeight = FontWeight.SemiBold,
                            modifier = Modifier
                                .clip(RoundedCornerShape(14.dp))
                                .background(AccentSoft)
                                .clickable(enabled = !vm.loadingOlder) { vm.loadOlderMessages() }
                                .padding(horizontal = 14.dp, vertical = 8.dp),
                        )
                    }
                }
            }
            itemsIndexed(
                items = messages,
                key = { index, m -> messageKey(index, m) },
                contentType = { _, m -> messageContentType(m) },
            ) { index, m ->
                when {
                    m.isSystem -> Text(
                        m.mes,
                        fontSize = 12.sp,
                        color = Muted,
                        modifier = Modifier.fillMaxWidth().padding(horizontal = 40.dp, vertical = 6.dp),
                    )
                    else -> MessageBubble(
                        name = m.name,
                        isUser = m.isUser,
                        meta = m.model.orEmpty(),
                        reasoning = m.reasoning,
                        text = m.mes,
                        messageId = m.messageId,
                        toolRuns = m.toolRuns,
                        onEdit = { newText -> vm.editMessage(index, newText) },
                        onDelete = { vm.deleteMessage(index) },
                        onRegenerate = { vm.regenerateMessage(index) },
                        onContinue = vm::continueGeneration,
                        onImpersonate = vm::impersonate,
                        onCheckpoint = { vm.checkpointAt(index) },
                    )
                }
            }
            live?.let { l ->
                item(key = "live-${l.generationId}") {
                    MessageBubble(
                        name = chat?.characterName.orEmpty(),
                        isUser = false,
                        meta = if (l.remote) "其他设备生成中" else "生成中",
                        reasoning = l.reasoning,
                        text = l.text,
                        messageId = "live-${l.generationId}",
                        toolRuns = l.toolRuns,
                        streaming = true,
                    )
                }
            }
            item(key = "bottom_spacer") { Spacer(Modifier.height(12.dp)) }
        }
        vm.retryNotice?.let { notice ->
            RetryBanner(notice = notice, onStop = vm::abort)
        }
        WidgetEventQueueBar(
            events = vm.interactiveState?.widgetEvents.orEmpty(),
            mode = vm.interactiveState?.reactionMode ?: ReactionMode.QUEUE,
            busy = vm.reactionBusy || live != null,
            onTriggerReaction = vm::triggerReactionToEvents,
            onClearEvents = vm::clearWidgetEvents,
            onChangeMode = vm::setReactionMode,
        )
        vm.notice?.let { NoticeBar(it, vm::dismissNotice) }
        vm.error?.let { ErrorBar(it, vm::dismissError) }
        Composer(
            value = draft,
            onValueChange = { draft = it },
            streaming = live != null,
            onSend = { vm.send(draft); draft = "" },
            onAbort = vm::abort,
        )
    }

    if (showQuickSwitch) {
        QuickSwitchSheet(vm = vm, onDismiss = { showQuickSwitch = false })
    }
    if (showInteractive) {
        InteractiveSheet(vm = vm, onDismiss = { showInteractive = false })
    }
    if (showBackups) {
        BackupsSheet(vm = vm, onDismiss = { showBackups = false })
    }
    if (showPromptInspect) {
        PromptInspectSheet(vm = vm, onDismiss = { showPromptInspect = false })
    }
    vm.conflict?.let { pending ->
        ConflictDialog(pending = pending, vm = vm)
    }
}

private fun messageContentType(m: Message): String = when {
    m.isSystem -> "system"
    m.isUser -> "user"
    else -> "assistant"
}

/** Stable `LazyColumn` key: server `message_id` (or safe fallback) + contentType. */
private fun messageKey(index: Int, m: Message): String {
    val contentType = messageContentType(m)
    val id = m.messageId?.takeIf { it.isNotBlank() }
        ?: "fallback-$index-${m.mes.length}-${m.mes.hashCode()}"
    return "$contentType:$id"
}

@Composable
private fun ConflictDialog(pending: ChatConflict, vm: ChatViewModel) {
    AlertDialog(
        onDismissRequest = vm::dismissConflict,
        title = { Text("聊天已被其他设备修改") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Text(
                    "服务器最新版本有 ${pending.latestMessages.size} 条消息，本地待保存版本有 ${pending.localMessages.size} 条消息。请选择处理方式：",
                    fontSize = 13.sp,
                )
                TextButton(onClick = vm::resolveConflictLoadLatest, modifier = Modifier.fillMaxWidth()) {
                    Text("加载最新", fontWeight = FontWeight.Bold)
                }
                TextButton(onClick = vm::resolveConflictKeepLocal, modifier = Modifier.fillMaxWidth()) {
                    Text("保留本地覆盖", fontWeight = FontWeight.Bold)
                }
                TextButton(onClick = vm::resolveConflictSaveAsBranch, modifier = Modifier.fillMaxWidth()) {
                    Text("另存分支", fontWeight = FontWeight.Bold)
                }
            }
        },
        confirmButton = {
            TextButton(onClick = vm::dismissConflict) { Text("取消") }
        },
    )
}

@Composable
private fun TopBar(
    vm: ChatViewModel,
    onCharacters: () -> Unit,
    onSettings: () -> Unit,
    onQuickSwitch: () -> Unit,
    onInteractive: () -> Unit,
    onBackups: () -> Unit,
    onPromptInspect: () -> Unit,
) {
    Row(
        Modifier
            .fillMaxWidth()
            .background(Panel)
            .padding(horizontal = 8.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        IconButton(onClick = onCharacters) {
            Icon(Icons.AutoMirrored.Filled.MenuBook, contentDescription = "角色")
        }
        Box(
            Modifier
                .size(10.dp)
                .clip(CircleShape)
                .background(
                    when (vm.link) {
                        Link.ONLINE -> OkGreen
                        Link.CHECKING -> Muted
                        Link.OFFLINE -> ErrorRed
                    },
                ),
        )
        Spacer(Modifier.width(8.dp))
        Column(Modifier.weight(1f)) {
            Text(
                vm.selected?.name ?: "未选择角色",
                fontWeight = FontWeight.Bold,
                color = Accent,
                fontSize = 16.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            vm.chat?.let {
                Text(
                    it.fileName.removeSuffix(".jsonl"),
                    fontSize = 12.sp,
                    color = Muted,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
        Spacer(Modifier.width(6.dp))
        Pill(
            text = "${vm.model ?: "未配置模型"} · ${vm.preset ?: "默认预设"}",
            onClick = onQuickSwitch,
        )
        Spacer(Modifier.width(4.dp))
        InteractiveButton(onClick = onInteractive)
        IconButton(onClick = onPromptInspect) {
            Icon(Icons.Filled.ReceiptLong, contentDescription = "Prompt 检查")
        }
        IconButton(onClick = onBackups) {
            Icon(Icons.Filled.CloudUpload, contentDescription = "冷备份")
        }
        IconButton(onClick = onSettings) {
            Icon(Icons.Filled.Settings, contentDescription = "设置")
        }
    }
}

@Composable
private fun Pill(text: String, onClick: () -> Unit) {
    Row(
        Modifier
            .widthIn(max = 120.dp)
            .clip(RoundedCornerShape(14.dp))
            .background(AccentSoft)
            .clickable(onClick = onClick)
            .padding(horizontal = 10.dp, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            text,
            fontSize = 12.sp,
            color = Accent,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f, fill = false),
        )
        Icon(
            Icons.Filled.ArrowDropDown,
            contentDescription = null,
            tint = Accent,
            modifier = Modifier.size(16.dp),
        )
    }
}

@Composable
private fun InteractiveButton(onClick: () -> Unit) {
    Row(
        Modifier
            .clip(RoundedCornerShape(14.dp))
            .background(Hover)
            .clickable(onClick = onClick)
            .padding(horizontal = 8.dp, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text("🎲", fontSize = 14.sp)
        Spacer(Modifier.width(3.dp))
        Text("互动", fontSize = 12.sp, color = TextMain)
    }
}

@Composable
private fun RetryBanner(notice: RetryNotice, onStop: () -> Unit) {
    var nowMs by remember(notice) { mutableStateOf(SystemClock.elapsedRealtime()) }
    LaunchedEffect(notice) {
        while (true) {
            nowMs = SystemClock.elapsedRealtime()
            if (retryRemainingMs(notice, nowMs) <= 0L) break
            delay(100)
        }
    }
    val remaining = retryRemainingMs(notice, nowMs)
    val countdown = String.format(Locale.US, "%.1f", remaining / 1000.0)
    val reason = notice.reason.trim().ifEmpty { "等待重试" }
    val attemptLabel = if (notice.maxRetries > 0) {
        "第 ${notice.attempt}/${notice.maxRetries} 次重试"
    } else {
        "第 ${notice.attempt} 次重试"
    }
    Row(
        Modifier
            .fillMaxWidth()
            .padding(horizontal = 12.dp, vertical = 4.dp)
            .clip(RoundedCornerShape(14.dp))
            .background(NatGoldSoft)
            .border(1.dp, NatGold.copy(alpha = 0.45f), RoundedCornerShape(14.dp))
            .padding(horizontal = 12.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text("⟳", color = NatGold, fontSize = 14.sp)
        Spacer(Modifier.width(8.dp))
        Text(
            "$attemptLabel · $reason · ${countdown}s 后自动重试",
            color = NatGold,
            fontSize = 12.sp,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f),
        )
        Spacer(Modifier.width(8.dp))
        Text(
            "停止",
            color = NatGold,
            fontSize = 12.sp,
            fontWeight = FontWeight.Bold,
            modifier = Modifier
                .clip(RoundedCornerShape(10.dp))
                .background(NatGold.copy(alpha = 0.18f))
                .clickable(onClick = onStop)
                .padding(horizontal = 10.dp, vertical = 4.dp),
        )
    }
}

@Composable
private fun NoticeBar(message: String, onDismiss: () -> Unit) {
    Row(
        Modifier
            .fillMaxWidth()
            .padding(horizontal = 12.dp, vertical = 4.dp)
            .clip(RoundedCornerShape(10.dp))
            .background(AccentSoft)
            .padding(horizontal = 12.dp, vertical = 8.dp),
        horizontalArrangement = Arrangement.SpaceBetween,
    ) {
        Text(message, color = Accent, fontSize = 13.sp, modifier = Modifier.weight(1f))
        Text(
            "×",
            color = Accent,
            modifier = Modifier.clickable(onClick = onDismiss).padding(horizontal = 6.dp),
        )
    }
}

@Composable
private fun ErrorBar(message: String, onDismiss: () -> Unit) {
    Row(
        Modifier
            .fillMaxWidth()
            .padding(horizontal = 12.dp, vertical = 4.dp)
            .clip(RoundedCornerShape(10.dp))
            .background(ErrorRed.copy(alpha = 0.15f))
            .padding(horizontal = 12.dp, vertical = 8.dp),
        horizontalArrangement = Arrangement.SpaceBetween,
    ) {
        Text(message, color = ErrorRed, fontSize = 13.sp, modifier = Modifier.weight(1f))
        Text(
            "×",
            color = ErrorRed,
            modifier = Modifier.clickable(onClick = onDismiss).padding(horizontal = 6.dp),
        )
    }
}

@Composable
private fun Composer(
    value: String,
    onValueChange: (String) -> Unit,
    streaming: Boolean,
    onSend: () -> Unit,
    onAbort: () -> Unit,
) {
    Row(
        Modifier
            .fillMaxWidth()
            .background(Bg)
            .padding(horizontal = 12.dp, vertical = 10.dp),
        verticalAlignment = Alignment.Bottom,
    ) {
        Column(
            Modifier
                .weight(1f)
                .clip(RoundedCornerShape(20.dp))
                .background(Panel)
                .padding(horizontal = 14.dp, vertical = 6.dp),
        ) {
            // Never toggle `enabled` or remount this field: doing so detaches
            // the HarmonyOS/Android IME session and breaks typing after
            // select-all + delete on Chinese keyboards.
            BasicTextField(
                value = value,
                onValueChange = onValueChange,
                enabled = true,
                modifier = Modifier.fillMaxWidth(),
                textStyle = TextStyle(color = TextMain, fontSize = 15.sp),
                cursorBrush = SolidColor(Accent),
                maxLines = 6,
                decorationBox = { inner ->
                    Box {
                        if (value.isEmpty()) {
                            Text("说点什么…  （/ 触发斜杠命令）", color = Muted, fontSize = 15.sp)
                        }
                        inner()
                    }
                },
            )
        }
        Spacer(Modifier.width(8.dp))
        Box(
            Modifier
                .clip(RoundedCornerShape(18.dp))
                .background(if (streaming) ErrorRed.copy(alpha = 0.2f) else Accent)
                .clickable(onClick = if (streaming) onAbort else onSend)
                .padding(horizontal = 18.dp, vertical = 10.dp),
        ) {
            Text(
                if (streaming) "■ 停止" else "发送 ➤",
                color = if (streaming) ErrorRed else Bg,
                fontWeight = FontWeight.Bold,
            )
        }
    }
}
