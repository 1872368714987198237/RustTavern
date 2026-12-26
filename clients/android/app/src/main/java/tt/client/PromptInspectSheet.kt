package tt.client

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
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
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

enum class PromptInspectTab(val label: String) {
    TIMELINE("时间线"),
    PRESET("预设条目"),
    WORLD_INFO("世界书"),
    MACROS("宏与正则"),
    WIRE("原始载荷"),
}

/**
 * Material 3 bottom sheet for `POST /api/v1/prompt/assemble`: shows the
 * outgoing message timeline, preset entries, world-info activations, macro /
 * regex effects and the raw wire payload preview.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun PromptInspectSheet(vm: ChatViewModel, onDismiss: () -> Unit) {
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    var tab by remember { mutableStateOf(PromptInspectTab.TIMELINE) }
    LaunchedEffect(Unit) { vm.loadPromptInspect() }

    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = sheetState,
        containerColor = Panel,
        contentColor = TextMain,
    ) {
        Column(
            Modifier
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .navigationBarsPadding()
                .imePadding()
                .padding(horizontal = 16.dp)
                .padding(bottom = 24.dp),
        ) {
            val inspect = vm.promptInspect
            Row(verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.weight(1f)) {
                    Text(
                        "Prompt 与载荷检查器",
                        fontWeight = FontWeight.Bold,
                        color = TextMain,
                        fontSize = 17.sp,
                    )
                    val summary = when {
                        vm.promptInspectBusy -> "正在组装 Prompt…"
                        inspect != null -> "${inspect.totalTokens} / ${inspect.maxContext} tokens · ${inspect.messages.size} 条消息"
                        else -> "POST /api/v1/prompt/assemble"
                    }
                    Text(
                        summary,
                        color = Muted,
                        fontSize = 11.sp,
                        fontFamily = FontFamily.Monospace,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                Text(
                    "刷新",
                    color = Accent,
                    fontSize = 12.sp,
                    fontWeight = FontWeight.SemiBold,
                    modifier = Modifier
                        .clip(RoundedCornerShape(10.dp))
                        .background(AccentSoft)
                        .clickable(enabled = !vm.promptInspectBusy) { vm.loadPromptInspect() }
                        .padding(horizontal = 10.dp, vertical = 6.dp),
                )
            }
            Spacer(Modifier.height(10.dp))
            vm.promptInspectError?.let { message ->
                Row(
                    Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(10.dp))
                        .background(ErrorRed.copy(alpha = 0.15f))
                        .padding(horizontal = 10.dp, vertical = 8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        message,
                        color = ErrorRed,
                        fontSize = 12.sp,
                        modifier = Modifier.weight(1f),
                    )
                    Text(
                        "重试",
                        color = Accent,
                        fontSize = 12.sp,
                        fontWeight = FontWeight.Bold,
                        modifier = Modifier
                            .clickable(enabled = !vm.promptInspectBusy) { vm.loadPromptInspect() }
                            .padding(horizontal = 8.dp, vertical = 2.dp),
                    )
                }
                Spacer(Modifier.height(8.dp))
            }
            if (inspect != null) {
                PromptTabs(tab) { tab = it }
                Spacer(Modifier.height(12.dp))
                when (tab) {
                    PromptInspectTab.TIMELINE -> TimelineTab(inspect)
                    PromptInspectTab.PRESET -> PresetTab(inspect)
                    PromptInspectTab.WORLD_INFO -> WorldInfoTab(inspect)
                    PromptInspectTab.MACROS -> MacroRegexTab(inspect)
                    PromptInspectTab.WIRE -> WireTab(inspect)
                }
            } else if (!vm.promptInspectBusy) {
                EmptyInspect("尚未加载 Prompt 检查结果，点击右上角「刷新」重试。")
            }
        }
    }
}

@Composable
private fun PromptTabs(selected: PromptInspectTab, onSelect: (PromptInspectTab) -> Unit) {
    Row(
        Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(14.dp))
            .background(Hover)
            .horizontalScroll(rememberScrollState())
            .padding(4.dp),
        horizontalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        PromptInspectTab.entries.forEach { item ->
            val active = item == selected
            Box(
                Modifier
                    .clip(RoundedCornerShape(10.dp))
                    .background(if (active) AccentSoft else Color.Transparent)
                    .clickable { onSelect(item) }
                    .padding(horizontal = 12.dp, vertical = 8.dp),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    item.label,
                    color = if (active) Accent else Muted,
                    fontSize = 12.sp,
                    fontWeight = if (active) FontWeight.Bold else FontWeight.Normal,
                    maxLines = 1,
                )
            }
        }
    }
}

@Composable
private fun EmptyInspect(message: String) {
    Text(
        message,
        color = Muted,
        fontSize = 12.sp,
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(12.dp))
            .background(Bg)
            .border(1.dp, Border, RoundedCornerShape(12.dp))
            .padding(horizontal = 12.dp, vertical = 16.dp),
    )
}

@Composable
private fun InspectBadge(text: String, color: Color, background: Color) {
    Text(
        text,
        color = color,
        fontSize = 10.sp,
        fontWeight = FontWeight.SemiBold,
        maxLines = 1,
        modifier = Modifier
            .clip(RoundedCornerShape(8.dp))
            .background(background)
            .padding(horizontal = 6.dp, vertical = 2.dp),
    )
}

private fun roleColor(role: String): Color = when (role.lowercase()) {
    "system" -> NatGold
    "user" -> Accent
    "assistant" -> OkGreen
    else -> Muted
}

private fun roleBackground(role: String): Color = when (role.lowercase()) {
    "system" -> NatGoldSoft
    "user" -> AccentSoft
    "assistant" -> OkGreen.copy(alpha = 0.16f)
    else -> Hover
}

@Composable
private fun InspectSection(title: String) {
    Text(title, color = Muted, fontSize = 12.sp, fontWeight = FontWeight.SemiBold)
    Spacer(Modifier.height(6.dp))
}

@Composable
private fun TimelineTab(inspect: PromptInspectResponse) {
    InspectSection("发送给上游的 ${inspect.messages.size} 条消息（最旧在前）")
    if (inspect.messages.isEmpty()) {
        EmptyInspect("没有组装出任何消息。")
        return
    }
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        inspect.messages.forEachIndexed { index, message ->
            Column(
                Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(12.dp))
                    .background(Bg)
                    .border(1.dp, Border, RoundedCornerShape(12.dp))
                    .padding(10.dp),
            ) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    InspectBadge("#${index + 1}", Accent, AccentSoft)
                    Spacer(Modifier.width(6.dp))
                    InspectBadge(
                        message.role.ifBlank { "unknown" },
                        roleColor(message.role),
                        roleBackground(message.role),
                    )
                    message.name?.let { name ->
                        Spacer(Modifier.width(6.dp))
                        Text(
                            name,
                            color = Muted,
                            fontSize = 11.sp,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                    Spacer(Modifier.weight(1f))
                    message.source?.let { source ->
                        Text(
                            source,
                            color = Muted,
                            fontSize = 10.sp,
                            fontFamily = FontFamily.Monospace,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                            modifier = Modifier.widthIn(max = 110.dp),
                        )
                    }
                }
                Spacer(Modifier.height(6.dp))
                Text(message.content, color = TextMain, fontSize = 13.sp)
            }
        }
    }
}

@Composable
private fun PresetTab(inspect: PromptInspectResponse) {
    InspectSection("预设条目 ${inspect.presetEntries.size} 条")
    if (inspect.presetEntries.isEmpty()) {
        EmptyInspect("没有预设条目信息。")
        return
    }
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        inspect.presetEntries.forEach { entry ->
            Column(
                Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(12.dp))
                    .background(Bg)
                    .border(1.dp, Border, RoundedCornerShape(12.dp))
                    .padding(10.dp),
            ) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(
                        entry.name.ifBlank { entry.identifier },
                        color = TextMain,
                        fontSize = 13.sp,
                        fontWeight = FontWeight.SemiBold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f),
                    )
                    InspectBadge("${entry.tokenCount} tok", Muted, Hover)
                    Spacer(Modifier.width(4.dp))
                    val status = when {
                        entry.activated -> "已激活"
                        entry.skipReason != null -> "已跳过"
                        entry.enabled -> "未激活"
                        else -> "已禁用"
                    }
                    val color = when {
                        entry.activated -> OkGreen
                        entry.skipReason != null -> NatGold
                        else -> Muted
                    }
                    val background = when {
                        entry.activated -> OkGreen.copy(alpha = 0.16f)
                        entry.skipReason != null -> NatGoldSoft
                        else -> Hover
                    }
                    InspectBadge(status, color, background)
                }
                Spacer(Modifier.height(3.dp))
                Text(
                    "id=${entry.identifier} · role=${entry.role} · pos=${entry.injectionPosition} · depth=${entry.injectionDepth}",
                    color = Muted,
                    fontSize = 10.sp,
                    fontFamily = FontFamily.Monospace,
                )
                entry.skipReason?.let {
                    Spacer(Modifier.height(3.dp))
                    Text("跳过原因：$it", color = NatGold, fontSize = 11.sp)
                }
                if (entry.contentPreview.isNotBlank()) {
                    Spacer(Modifier.height(5.dp))
                    Text(entry.contentPreview, color = TextMain, fontSize = 12.sp)
                }
            }
        }
    }
}

@Composable
private fun WorldInfoTab(inspect: PromptInspectResponse) {
    InspectSection("世界书条目 ${inspect.worldInfoEntries.size} 条")
    if (inspect.worldInfoEntries.isEmpty()) {
        EmptyInspect("没有世界书条目信息。")
        return
    }
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        inspect.worldInfoEntries.forEach { entry ->
            Column(
                Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(12.dp))
                    .background(Bg)
                    .border(1.dp, Border, RoundedCornerShape(12.dp))
                    .padding(10.dp),
            ) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(
                        entry.comment.ifBlank { "uid ${entry.uid}" },
                        color = TextMain,
                        fontSize = 13.sp,
                        fontWeight = FontWeight.SemiBold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f),
                    )
                    InspectBadge("${entry.tokenCount} tok", Muted, Hover)
                    Spacer(Modifier.width(4.dp))
                    val color = when {
                        entry.activated -> OkGreen
                        entry.skipReason != null -> NatGold
                        else -> Muted
                    }
                    val background = when {
                        entry.activated -> OkGreen.copy(alpha = 0.16f)
                        entry.skipReason != null -> NatGoldSoft
                        else -> Hover
                    }
                    InspectBadge(if (entry.activated) "已激活" else "未激活", color, background)
                }
                Spacer(Modifier.height(3.dp))
                Text(
                    "uid=${entry.uid} · pos=${entry.position} · depth=${entry.depth}",
                    color = Muted,
                    fontSize = 10.sp,
                    fontFamily = FontFamily.Monospace,
                )
                if (entry.keys.isNotEmpty()) {
                    Spacer(Modifier.height(3.dp))
                    Text("关键词：${entry.keys.joinToString("、")}", color = Muted, fontSize = 11.sp)
                }
                entry.skipReason?.let {
                    Spacer(Modifier.height(3.dp))
                    Text("跳过原因：$it", color = NatGold, fontSize = 11.sp)
                }
                if (entry.contentPreview.isNotBlank()) {
                    Spacer(Modifier.height(5.dp))
                    Text(entry.contentPreview, color = TextMain, fontSize = 12.sp)
                }
            }
        }
    }
}

@Composable
private fun MacroRegexTab(inspect: PromptInspectResponse) {
    InspectSection("宏改写 ${inspect.macroEffects.size} 条")
    if (inspect.macroEffects.isEmpty()) {
        EmptyInspect("没有宏改写记录。")
    } else {
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            inspect.macroEffects.forEach { effect ->
                Column(
                    Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(12.dp))
                        .background(Bg)
                        .border(1.dp, Border, RoundedCornerShape(12.dp))
                        .padding(10.dp),
                ) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(
                            effect.macroName,
                            color = Accent,
                            fontSize = 12.sp,
                            fontFamily = FontFamily.Monospace,
                            fontWeight = FontWeight.SemiBold,
                        )
                        Spacer(Modifier.width(6.dp))
                        InspectBadge(
                            if (effect.changed) "已改写" else "未变化",
                            if (effect.changed) OkGreen else Muted,
                            if (effect.changed) OkGreen.copy(alpha = 0.16f) else Hover,
                        )
                    }
                    Spacer(Modifier.height(4.dp))
                    Text("原文：${effect.raw}", color = Muted, fontSize = 11.sp)
                    Spacer(Modifier.height(2.dp))
                    Text("结果：${effect.resolved}", color = TextMain, fontSize = 12.sp)
                }
            }
        }
    }
    Spacer(Modifier.height(14.dp))
    InspectSection("正则效果 ${inspect.regexEffects.size} 条")
    if (inspect.regexEffects.isEmpty()) {
        EmptyInspect("没有命中提示词的正则规则。")
    } else {
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            inspect.regexEffects.forEach { effect ->
                Column(
                    Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(12.dp))
                        .background(Bg)
                        .border(1.dp, Border, RoundedCornerShape(12.dp))
                        .padding(10.dp),
                ) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(
                            effect.scriptName.ifBlank { "未命名规则" },
                            color = TextMain,
                            fontSize = 13.sp,
                            fontWeight = FontWeight.SemiBold,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                            modifier = Modifier.weight(1f),
                        )
                        InspectBadge(
                            if (effect.matched) "命中" else "未命中",
                            if (effect.matched) OkGreen else Muted,
                            if (effect.matched) OkGreen.copy(alpha = 0.16f) else Hover,
                        )
                    }
                    Spacer(Modifier.height(3.dp))
                    Text(
                        "placement=${effect.placement}",
                        color = Muted,
                        fontSize = 10.sp,
                        fontFamily = FontFamily.Monospace,
                    )
                    Spacer(Modifier.height(4.dp))
                    Text("前：${effect.beforePreview}", color = Muted, fontSize = 11.sp)
                    Spacer(Modifier.height(2.dp))
                    Text("后：${effect.afterPreview}", color = TextMain, fontSize = 12.sp)
                }
            }
        }
    }
}

@Composable
private fun WireTab(inspect: PromptInspectResponse) {
    val clipboard = LocalClipboardManager.current
    val payload = inspect.wirePayloadText()
    Row(verticalAlignment = Alignment.CenterVertically) {
        Text(
            "发往上游的请求体预览（凭据已替换）",
            color = Muted,
            fontSize = 12.sp,
            fontWeight = FontWeight.SemiBold,
            modifier = Modifier.weight(1f),
        )
        Text(
            "复制",
            color = Accent,
            fontSize = 12.sp,
            fontWeight = FontWeight.SemiBold,
            modifier = Modifier
                .clip(RoundedCornerShape(10.dp))
                .background(AccentSoft)
                .clickable(enabled = payload.isNotBlank()) {
                    clipboard.setText(AnnotatedString(payload))
                }
                .padding(horizontal = 10.dp, vertical = 4.dp),
        )
    }
    Spacer(Modifier.height(6.dp))
    if (payload.isBlank()) {
        EmptyInspect("没有载荷预览。")
    } else {
        Text(
            payload,
            color = TextMain,
            fontSize = 11.sp,
            fontFamily = FontFamily.Monospace,
            modifier = Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(12.dp))
                .background(Bg)
                .border(1.dp, Border, RoundedCornerShape(12.dp))
                .padding(10.dp),
        )
    }
}
