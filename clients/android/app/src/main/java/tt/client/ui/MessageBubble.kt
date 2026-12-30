package tt.client.ui

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowRight
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import tt.client.model.ToolRun
import tt.client.vm.impersonate

/**
 * One bubble: author line, collapsible reasoning, tool run cards, Markdown body,
 * copy and a long-press / 操作 menu for edit, delete, regenerate/swipe, continue,
 * impersonate and checkpoint branching.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun MessageBubble(
    name: String,
    isUser: Boolean,
    meta: String,
    reasoning: String?,
    text: String,
    messageId: String? = null,
    toolRuns: List<ToolRun> = emptyList(),
    streaming: Boolean = false,
    onEdit: ((String) -> Unit)? = null,
    onDelete: (() -> Unit)? = null,
    onRegenerate: (() -> Unit)? = null,
    onContinue: (() -> Unit)? = null,
    onImpersonate: (() -> Unit)? = null,
    onCheckpoint: (() -> Unit)? = null,
    modifier: Modifier = Modifier,
) {
    val clipboard = LocalClipboardManager.current
    var showMenu by remember { mutableStateOf(false) }
    var showEdit by remember { mutableStateOf(false) }
    var showCheckpoint by remember { mutableStateOf(false) }
    var editText by remember { mutableStateOf(text) }
    val hasActions = !streaming && (
        onEdit != null || onDelete != null || onRegenerate != null ||
            onContinue != null || onImpersonate != null || onCheckpoint != null
        )

    Box(
        modifier
            .fillMaxWidth()
            .padding(horizontal = 12.dp, vertical = 5.dp),
        contentAlignment = if (isUser) Alignment.CenterEnd else Alignment.CenterStart,
    ) {
        Box {
            Column(
                Modifier
                    .widthIn(max = 340.dp)
                    .clip(RoundedCornerShape(16.dp))
                    .background(if (isUser) BubbleUser else BubbleAi)
                    .border(1.dp, if (isUser) Accent.copy(alpha = 0.5f) else Border, RoundedCornerShape(16.dp))
                    .combinedClickable(
                        onClick = {},
                        onLongClick = if (hasActions) ({ showMenu = true }) else null,
                    )
                    .padding(horizontal = 14.dp, vertical = 10.dp),
            ) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(name, fontSize = 12.sp, fontWeight = FontWeight.Bold, color = if (isUser) TextMain else Accent)
                    Spacer(Modifier.width(8.dp))
                    Text(meta, fontSize = 12.sp, color = Muted)
                }
                if (!reasoning.isNullOrBlank()) {
                    ReasoningBlock(reasoning, expanded = streaming)
                }
                if (toolRuns.isNotEmpty()) {
                    Column(
                        Modifier.padding(top = 4.dp),
                        verticalArrangement = Arrangement.spacedBy(4.dp),
                    ) {
                        toolRuns.forEach { run -> ToolRunCard(run) }
                    }
                }
                MarkdownText(text, Modifier.padding(top = 4.dp), messageId = messageId)
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
                    if (streaming) {
                        Text("▍", color = Accent, fontWeight = FontWeight.Bold)
                        Spacer(Modifier.width(6.dp))
                    }
                    if (hasActions) {
                        Text(
                            "操作",
                            fontSize = 12.sp,
                            color = Accent,
                            modifier = Modifier
                                .clip(CircleShape)
                                .clickable { showMenu = true }
                                .padding(horizontal = 6.dp, vertical = 2.dp),
                        )
                        Spacer(Modifier.width(4.dp))
                    }
                    Text(
                        "复制",
                        fontSize = 12.sp,
                        color = Muted,
                        modifier = Modifier
                            .clip(CircleShape)
                            .clickable { clipboard.setText(AnnotatedString(text)) }
                            .padding(horizontal = 6.dp, vertical = 2.dp),
                    )
                }
            }

            DropdownMenu(expanded = showMenu, onDismissRequest = { showMenu = false }) {
                onEdit?.let { edit ->
                    DropdownMenuItem(
                        text = { Text("编辑") },
                        onClick = {
                            showMenu = false
                            editText = text
                            showEdit = true
                        },
                    )
                }
                onRegenerate?.let { regenerate ->
                    DropdownMenuItem(
                        text = { Text("重新生成 / Swipe") },
                        onClick = {
                            showMenu = false
                            regenerate()
                        },
                    )
                }
                onContinue?.let { continueRun ->
                    DropdownMenuItem(
                        text = { Text("续写") },
                        onClick = {
                            showMenu = false
                            continueRun()
                        },
                    )
                }
                onImpersonate?.let { impersonate ->
                    DropdownMenuItem(
                        text = { Text("扮演 (Impersonate)") },
                        onClick = {
                            showMenu = false
                            impersonate()
                        },
                    )
                }
                onCheckpoint?.let {
                    DropdownMenuItem(
                        text = { Text("回档到此并存分支") },
                        onClick = {
                            showMenu = false
                            showCheckpoint = true
                        },
                    )
                }
                onDelete?.let { delete ->
                    DropdownMenuItem(
                        text = { Text("删除", color = ErrorRed) },
                        onClick = {
                            showMenu = false
                            delete()
                        },
                    )
                }
            }

            onEdit?.let { edit ->
                if (showEdit) {
                    AlertDialog(
                        onDismissRequest = { showEdit = false },
                        title = { Text("编辑消息") },
                        text = {
                            OutlinedTextField(
                                value = editText,
                                onValueChange = { editText = it },
                                modifier = Modifier.fillMaxWidth(),
                                label = { Text("消息内容") },
                                maxLines = 8,
                            )
                        },
                        confirmButton = {
                            TextButton(
                                onClick = {
                                    showEdit = false
                                    edit(editText)
                                },
                            ) { Text("保存") }
                        },
                        dismissButton = {
                            TextButton(onClick = { showEdit = false }) { Text("取消") }
                        },
                    )
                }
            }

            onCheckpoint?.let { checkpoint ->
                if (showCheckpoint) {
                    AlertDialog(
                        onDismissRequest = { showCheckpoint = false },
                        title = { Text("回档到此并存分支") },
                        text = { Text("保留到这条消息（含），之后的对话会先另存为分支文件，再从当前聊天移除。") },
                        confirmButton = {
                            TextButton(
                                onClick = {
                                    showCheckpoint = false
                                    checkpoint()
                                },
                            ) { Text("回档并保存分支") }
                        },
                        dismissButton = {
                            TextButton(onClick = { showCheckpoint = false }) { Text("取消") }
                        },
                    )
                }
            }
        }
    }
}

/** The thinking block: collapsed once the reply is done, one tap to open. */
@Composable
fun ReasoningBlock(reasoning: String, expanded: Boolean) {
    var open by remember { mutableStateOf(expanded) }
    Column(
        Modifier
            .padding(top = 4.dp)
            .clip(RoundedCornerShape(10.dp))
            .background(Color(0xFF151822))
            .clickable { open = !open }
            .padding(horizontal = 8.dp, vertical = 6.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Icon(
                Icons.AutoMirrored.Filled.KeyboardArrowRight,
                contentDescription = null,
                tint = Reasoning,
                modifier = Modifier.width(18.dp),
            )
            Text("思考过程", fontSize = 12.sp, color = Reasoning)
        }
        AnimatedVisibility(open) {
            Text(reasoning, fontSize = 12.sp, color = Reasoning, modifier = Modifier.padding(top = 4.dp))
        }
    }
}
