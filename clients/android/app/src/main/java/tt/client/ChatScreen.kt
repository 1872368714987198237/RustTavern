package tt.client

import androidx.compose.foundation.background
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
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.MenuBook
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.ArrowDropDown
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Text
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
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/**
 * The chat: top bar with the model / preset pills, a lazy message list (only
 * the bubbles in view are composed) and the capsule composer.
 */
@Composable
fun ChatScreen(vm: ChatViewModel, onCharacters: () -> Unit, onSettings: () -> Unit) {
    val chat = vm.chat
    val live = vm.live
    var draft by remember { mutableStateOf("") }

    // An impersonated reply comes back as a draft.
    val pending = vm.pendingDraft
    LaunchedEffect(pending) {
        pending?.let { draft = it; vm.takeDraft() }
    }

    val listState = rememberLazyListState()
    val last = chat?.messages?.size ?: 0
    LaunchedEffect(last, live?.text?.length) {
        if (last > 0) listState.animateScrollToItem(last + if (live != null) 0 else -1)
    }

    Column(Modifier.fillMaxSize().imePadding()) {
        TopBar(vm, onCharacters, onSettings)
        LazyColumn(Modifier.weight(1f).fillMaxWidth(), state = listState) {
            itemsIndexed(chat?.messages.orEmpty(), key = { index, m -> "$index-${m.mes.length}" }) { _, m ->
                when {
                    m.isSystem -> Text(
                        m.mes, fontSize = 12.sp, color = Muted,
                        modifier = Modifier.fillMaxWidth().padding(horizontal = 40.dp, vertical = 6.dp),
                    )
                    else -> MessageBubble(m.name, m.isUser, m.model.orEmpty(), m.reasoning, m.mes)
                }
            }
            live?.let { l ->
                item(key = "live") {
                    MessageBubble(chat?.characterName.orEmpty(), false, "生成中", l.reasoning, l.text, streaming = true)
                }
            }
            item { Spacer(Modifier.height(12.dp)) }
        }
        vm.error?.let { ErrorBar(it, vm::dismissError) }
        Composer(
            value = draft,
            onValueChange = { draft = it },
            streaming = live != null,
            onSend = { vm.send(draft); draft = "" },
            onAbort = vm::abort,
        )
    }
}

@Composable
private fun TopBar(vm: ChatViewModel, onCharacters: () -> Unit, onSettings: () -> Unit) {
    var presetMenu by remember { mutableStateOf(false) }
    Row(
        Modifier
            .fillMaxWidth()
            .background(Panel)
            .padding(horizontal = 12.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        IconButton(onClick = onCharacters) { Icon(Icons.AutoMirrored.Filled.MenuBook, contentDescription = "角色") }
        Box(Modifier.size(10.dp).clip(CircleShape).background(
            when (vm.link) {
                Link.ONLINE -> OkGreen
                Link.CHECKING -> Muted
                Link.OFFLINE -> ErrorRed
            },
        ))
        Spacer(Modifier.width(10.dp))
        Column(Modifier.weight(1f)) {
            Text(vm.selected?.name ?: "未选择角色", fontWeight = FontWeight.Bold, color = Accent, fontSize = 16.sp)
            vm.chat?.let { Text(it.fileName.removeSuffix(".jsonl"), fontSize = 12.sp, color = Muted) }
        }
        Pill(vm.model ?: "未设置模型")
        Spacer(Modifier.width(6.dp))
        Box {
            Pill(vm.preset ?: "预设", onClick = { presetMenu = true })
            DropdownMenu(expanded = presetMenu, onDismissRequest = { presetMenu = false }) {
                vm.presets.forEach { name ->
                    DropdownMenuItem(
                        text = { Text(name, color = if (name == vm.preset) Accent else TextMain) },
                        onClick = { presetMenu = false; vm.choosePreset(name) },
                    )
                }
            }
        }
        IconButton(onClick = onSettings) { Icon(Icons.Filled.Settings, contentDescription = "设置") }
    }
}

@Composable
private fun Pill(text: String, onClick: (() -> Unit)? = null) {
    Row(
        Modifier
            .clip(RoundedCornerShape(14.dp))
            .background(AccentSoft)
            .padding(horizontal = 12.dp, vertical = 6.dp)
            .then(if (onClick != null) Modifier.clickable(onClick = onClick) else Modifier),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(text, fontSize = 12.sp, color = Accent, maxLines = 1)
        if (onClick != null) Icon(Icons.Filled.ArrowDropDown, contentDescription = null, tint = Accent, modifier = Modifier.size(16.dp))
    }
}

private fun Modifier.clickableRow(onClick: () -> Unit): Modifier =
    this.then(androidx.compose.foundation.clickable(onClick = onClick).let { Modifier })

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
        Text("×", color = ErrorRed, modifier = Modifier.clickable(onClick = onDismiss).padding(horizontal = 6.dp))
    }
}

private fun Modifier.clickableText(onClick: () -> Unit): Modifier =
    this.then(androidx.compose.foundation.clickable(onClick = onClick).let { Modifier })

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
            BasicTextField(
                value = value,
                onValueChange = onValueChange,
                textStyle = TextStyle(color = TextMain, fontSize = 15.sp),
                cursorBrush = SolidColor(Accent),
                maxLines = 6,
                decorationBox = { inner ->
                    if (value.isEmpty()) Text("说点什么…  （/ 触发斜杠命令）", color = Muted, fontSize = 15.sp)
                    inner()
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
            Text(if (streaming) "■ 停止" else "发送 ➤", color = if (streaming) ErrorRed else Bg, fontWeight = FontWeight.Bold)
        }
    }
}
