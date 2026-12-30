package tt.client.ui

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
import tt.client.vm.ChatViewModel
import tt.client.vm.loadPromptInspect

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
