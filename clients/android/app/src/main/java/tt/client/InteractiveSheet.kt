package tt.client

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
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
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.json.JSONArray
import org.json.JSONObject

enum class InteractiveTab(val label: String) {
    DICE("🎲 骰子"),
    CARDS("🃏 状态卡"),
    STATE("📊 状态"),
    TOOLS("⚡ 工具"),
}

private data class QuickDie(val label: String, val formula: String)

private val QUICK_DICE = listOf(
    QuickDie("d4", "1d4"),
    QuickDie("d6", "1d6"),
    QuickDie("d8", "1d8"),
    QuickDie("d10", "1d10"),
    QuickDie("d12", "1d12"),
    QuickDie("d20", "1d20"),
    QuickDie("d100", "1d100"),
    QuickDie("优势", "2d20kh1"),
    QuickDie("劣势", "2d20kl1"),
)

/** Material 3 bottom sheet: dice tray, live interactive state + rollback, and tool toggle. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun InteractiveSheet(
    vm: ChatViewModel,
    onDismiss: () -> Unit,
    initialTab: InteractiveTab = InteractiveTab.DICE,
) {
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    var tab by remember { mutableStateOf(initialTab) }
    LaunchedEffect(Unit) { vm.refreshInteractive() }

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
            Text(
                "互动面板 · 状态 v${vm.interactiveState?.version ?: 0}",
                fontWeight = FontWeight.Bold,
                color = TextMain,
                fontSize = 17.sp,
            )
            Spacer(Modifier.height(10.dp))
            InteractiveTabs(tab) { tab = it }
            Spacer(Modifier.height(12.dp))
            when (tab) {
                InteractiveTab.DICE -> DiceTrayTab(vm)
                InteractiveTab.CARDS -> CardsTab(vm)
                InteractiveTab.STATE -> StateTab(vm)
                InteractiveTab.TOOLS -> ToolsTab(vm)
            }
        }
    }
}

@Composable
private fun InteractiveTabs(selected: InteractiveTab, onSelect: (InteractiveTab) -> Unit) {
    Row(
        Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(14.dp))
            .background(Hover)
            .padding(4.dp),
        horizontalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        InteractiveTab.entries.forEach { item ->
            val active = item == selected
            Box(
                Modifier
                    .weight(1f)
                    .clip(RoundedCornerShape(10.dp))
                    .background(if (active) AccentSoft else Color.Transparent)
                    .clickable { onSelect(item) }
                    .padding(vertical = 8.dp),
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

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun DiceTrayTab(vm: ChatViewModel) {
    var formula by remember { mutableStateOf("1d20") }
    var label by remember { mutableStateOf("") }
    var dcText by remember { mutableStateOf("") }
    var cocText by remember { mutableStateOf("") }
    var recordEvent by remember { mutableStateOf(true) }
    var inputError by remember { mutableStateOf<String?>(null) }

    Text("快捷骰子", color = Muted, fontSize = 12.sp, fontWeight = FontWeight.SemiBold)
    Spacer(Modifier.height(6.dp))
    FlowRow(
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        QUICK_DICE.forEach { die ->
            val selected = formula == die.formula
            Box(
                Modifier
                    .clip(RoundedCornerShape(12.dp))
                    .background(if (selected) AccentSoft else Hover)
                    .border(1.dp, if (selected) Accent else Border, RoundedCornerShape(12.dp))
                    .clickable {
                        formula = die.formula
                        inputError = null
                    }
                    .padding(horizontal = 12.dp, vertical = 8.dp),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    die.label,
                    color = if (selected) Accent else TextMain,
                    fontSize = 13.sp,
                    fontWeight = FontWeight.Medium,
                )
            }
        }
    }
    Spacer(Modifier.height(10.dp))
    TrayField("骰子公式", formula) {
        formula = it
        inputError = null
    }
    Spacer(Modifier.height(6.dp))
    TrayField("检定标签（可选）", label) { label = it }
    Spacer(Modifier.height(6.dp))
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Box(Modifier.weight(1f)) {
            TrayField("DC 难度（可选）", dcText) {
                dcText = it
                inputError = null
            }
        }
        Box(Modifier.weight(1f)) {
            TrayField("COC 目标值（可选）", cocText) {
                cocText = it
                inputError = null
            }
        }
    }
    Spacer(Modifier.height(8.dp))
    Row(verticalAlignment = Alignment.CenterVertically) {
        Text("记入互动事件", color = TextMain, fontSize = 13.sp, modifier = Modifier.weight(1f))
        Switch(
            checked = recordEvent,
            onCheckedChange = { recordEvent = it },
            colors = SwitchDefaults.colors(checkedTrackColor = Accent),
        )
    }
    inputError?.let {
        Text(it, color = ErrorRed, fontSize = 12.sp, modifier = Modifier.padding(top = 2.dp))
    }
    Spacer(Modifier.height(8.dp))
    Button(
        onClick = {
            val trimmed = formula.trim()
            val dcResult = parseOptionalLong(dcText)
            val targetResult = parseOptionalLong(cocText)
            when {
                trimmed.isEmpty() -> inputError = "请输入骰子公式"
                !dcResult.second || !targetResult.second -> inputError = "DC / COC 目标值必须是整数"
                else -> {
                    inputError = null
                    vm.rollDice(
                        formula = trimmed,
                        label = label.trim().takeIf { it.isNotEmpty() },
                        dc = dcResult.first,
                        targetUnder = targetResult.first,
                        recordEvent = recordEvent,
                    )
                }
            }
        },
        enabled = !vm.diceBusy,
        colors = ButtonDefaults.buttonColors(containerColor = Accent, contentColor = Bg),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Text(if (vm.diceBusy) "掷骰中…" else "🎲 掷骰", fontWeight = FontWeight.Bold)
    }
    Spacer(Modifier.height(12.dp))
    Row(verticalAlignment = Alignment.CenterVertically) {
        Text(
            "最近掷骰",
            color = Muted,
            fontSize = 12.sp,
            fontWeight = FontWeight.SemiBold,
            modifier = Modifier.weight(1f),
        )
        if (vm.recentDiceRolls.isNotEmpty()) {
            Text("${vm.recentDiceRolls.size} 次", color = Muted, fontSize = 11.sp)
        }
    }
    Spacer(Modifier.height(6.dp))
    if (vm.recentDiceRolls.isEmpty()) {
        Text(
            "还没有掷骰记录。",
            color = Muted,
            fontSize = 12.sp,
            modifier = Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(12.dp))
                .background(Bg)
                .border(1.dp, Border, RoundedCornerShape(12.dp))
                .padding(vertical = 16.dp),
        )
    } else {
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            vm.recentDiceRolls.forEachIndexed { index, roll ->
                DiceRollCard(roll = roll, compact = index > 0)
            }
        }
    }
}

@Composable
private fun TrayField(label: String, value: String, onValueChange: (String) -> Unit) {
    Column {
        Text(label, color = Muted, fontSize = 11.sp, modifier = Modifier.padding(bottom = 3.dp))
        BasicTextField(
            value = value,
            onValueChange = onValueChange,
            singleLine = true,
            textStyle = TextStyle(color = TextMain, fontSize = 13.sp, fontFamily = FontFamily.Monospace),
            cursorBrush = SolidColor(Accent),
            modifier = Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(10.dp))
                .background(Bg)
                .border(1.dp, Border, RoundedCornerShape(10.dp))
                .padding(horizontal = 10.dp, vertical = 8.dp),
        )
    }
}

private fun parseOptionalLong(raw: String): Pair<Long?, Boolean> {
    val trimmed = raw.trim()
    if (trimmed.isEmpty()) return null to true
    val value = trimmed.toLongOrNull() ?: return null to false
    return value to true
}

@Composable
private fun StateTab(vm: ChatViewModel) {
    val current = vm.interactiveState
    if (current == null) {
        Text("正在读取互动状态…", color = Muted, fontSize = 13.sp)
        Spacer(Modifier.height(8.dp))
        Text(
            "重试",
            color = Accent,
            fontSize = 13.sp,
            modifier = Modifier.clickable { vm.refreshInteractive() },
        )
        return
    }
    Row(verticalAlignment = Alignment.CenterVertically) {
        Text("当前状态", color = Muted, fontSize = 12.sp, fontWeight = FontWeight.SemiBold)
        Spacer(Modifier.width(6.dp))
        BadgePill("v${current.version}", Accent, AccentSoft)
        Spacer(Modifier.width(6.dp))
        Text(
            "${current.state.length()} 个字段",
            color = Muted,
            fontSize = 11.sp,
            modifier = Modifier.weight(1f),
        )
        Text("刷新", color = Accent, fontSize = 12.sp, modifier = Modifier.clickable { vm.refreshInteractive() })
    }
    Spacer(Modifier.height(6.dp))
    val keys = stateKeys(current.state)
    if (keys.isEmpty()) {
        Text(
            "当前状态为空。",
            color = Muted,
            fontSize = 12.sp,
            modifier = Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(12.dp))
                .background(Bg)
                .border(1.dp, Border, RoundedCornerShape(12.dp))
                .padding(vertical = 16.dp),
        )
    } else {
        Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
            keys.forEach { key ->
                Column(
                    Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(10.dp))
                        .background(Bg)
                        .border(1.dp, Border, RoundedCornerShape(10.dp))
                        .padding(horizontal = 10.dp, vertical = 7.dp),
                ) {
                    Text(key, color = Accent, fontSize = 11.sp, fontFamily = FontFamily.Monospace)
                    Spacer(Modifier.height(2.dp))
                    Text(
                        stateValueText(current.state.opt(key)),
                        color = TextMain,
                        fontSize = 13.sp,
                        fontFamily = FontFamily.Monospace,
                    )
                }
            }
        }
    }
    Spacer(Modifier.height(14.dp))
    Row(verticalAlignment = Alignment.CenterVertically) {
        Text("版本历史", color = Muted, fontSize = 12.sp, fontWeight = FontWeight.SemiBold)
        Spacer(Modifier.width(6.dp))
        BadgePill("${current.history.size} 个快照", Muted, Hover)
    }
    Spacer(Modifier.height(6.dp))
    if (current.history.isEmpty()) {
        Text(
            "暂无历史版本。",
            color = Muted,
            fontSize = 12.sp,
            modifier = Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(12.dp))
                .background(Bg)
                .border(1.dp, Border, RoundedCornerShape(12.dp))
                .padding(vertical = 16.dp),
        )
    } else {
        Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
            current.history.reversed().forEach { snapshot ->
                Row(
                    Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(10.dp))
                        .background(Bg)
                        .border(1.dp, Border, RoundedCornerShape(10.dp))
                        .padding(horizontal = 10.dp, vertical = 7.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Column(Modifier.weight(1f)) {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            BadgePill("v${snapshot.version}", Accent, AccentSoft)
                            Spacer(Modifier.width(6.dp))
                            Text(
                                snapshot.reason.ifBlank { "未命名变更" },
                                color = TextMain,
                                fontSize = 12.sp,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                        Spacer(Modifier.height(2.dp))
                        Text(
                            listOfNotNull(
                                snapshot.source.takeIf { it.isNotBlank() },
                                snapshot.timestamp.takeIf { it.isNotBlank() },
                            ).joinToString(" · "),
                            color = Muted,
                            fontSize = 10.sp,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                    Spacer(Modifier.width(6.dp))
                    Button(
                        onClick = { vm.rollbackState(snapshot.version) },
                        enabled = !vm.interactiveBusy,
                        contentPadding = PaddingValues(horizontal = 8.dp, vertical = 4.dp),
                        colors = ButtonDefaults.buttonColors(containerColor = Hover, contentColor = Accent),
                    ) { Text("回滚", fontSize = 11.sp, fontWeight = FontWeight.Bold) }
                }
            }
        }
    }
}

private fun stateKeys(state: JSONObject): List<String> {
    val keys = mutableListOf<String>()
    val iterator = state.keys()
    while (iterator.hasNext()) keys += iterator.next()
    return keys.sorted()
}

private fun stateValueText(value: Any?): String = when (value) {
    null, JSONObject.NULL -> "null"
    is String -> value
    is JSONObject -> value.toString(2)
    is JSONArray -> value.toString(2)
    else -> value.toString()
}

@Composable
private fun BadgePill(text: String, color: Color, background: Color) {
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

@Composable
private fun ToolsTab(vm: ChatViewModel) {
    Row(
        Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(12.dp))
            .background(Bg)
            .border(1.dp, Border, RoundedCornerShape(12.dp))
            .padding(horizontal = 12.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Text("启用对话工具环", color = TextMain, fontSize = 14.sp, fontWeight = FontWeight.SemiBold)
            Text(
                "生成时发送 enable_tools = ${vm.enableTools}",
                color = Muted,
                fontSize = 11.sp,
                fontFamily = FontFamily.Monospace,
            )
        }
        Switch(
            checked = vm.enableTools,
            onCheckedChange = vm::updateEnableTools,
            colors = SwitchDefaults.colors(checkedTrackColor = Accent),
        )
    }
    Spacer(Modifier.height(10.dp))
    Text(
        "内置工具（开启后随每次生成发送 enable_tools=true）",
        color = Muted,
        fontSize = 12.sp,
        fontWeight = FontWeight.SemiBold,
    )
    Spacer(Modifier.height(6.dp))
    val descriptions = listOf(
        "roll_dice" to "TRPG / D&D 骰子公式、DC 与 COC 检定",
        "get_state" to "读取当前聊天的结构化互动状态",
        "update_state" to "以 RFC 7396 JSON 合并补丁更新互动状态",
        "recall_chat" to "在较早的消息中检索相关片段",
        "calc" to "安全计算数学表达式",
    )
    Column(verticalArrangement = Arrangement.spacedBy(5.dp)) {
        descriptions.forEach { (name, desc) ->
            Row(
                Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(10.dp))
                    .background(Bg)
                    .border(1.dp, Border, RoundedCornerShape(10.dp))
                    .padding(horizontal = 10.dp, vertical = 7.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    name,
                    color = if (vm.enableTools) Accent else Muted,
                    fontSize = 12.sp,
                    fontFamily = FontFamily.Monospace,
                    fontWeight = FontWeight.SemiBold,
                )
                Spacer(Modifier.width(8.dp))
                Text(desc, color = Muted, fontSize = 11.sp, modifier = Modifier.weight(1f))
            }
        }
    }
    Spacer(Modifier.height(8.dp))
    Text(
        "提示：关闭后仍可通过互动面板手动掷骰与回滚状态；AI 回复不会再调用工具。",
        color = Muted,
        fontSize = 11.sp,
    )
}

/* ── Native structured widget state cards (zero WebView) ──────────────── */

private fun toneColor(tone: String?): Color = when (tone?.lowercase()) {
    "accent" -> Accent
    "success" -> OkGreen
    "warning" -> NatGold
    "danger" -> ErrorRed
    else -> Muted
}

private fun toneBackground(tone: String?): Color = when (tone?.lowercase()) {
    "accent" -> AccentSoft
    "success" -> OkGreen.copy(alpha = 0.16f)
    "warning" -> NatGoldSoft
    "danger" -> ErrorRed.copy(alpha = 0.16f)
    else -> Hover
}

@Composable
private fun CardsTab(vm: ChatViewModel) {
    val response = vm.widgetCards
    Row(verticalAlignment = Alignment.CenterVertically) {
        Text("结构化状态卡", color = Muted, fontSize = 12.sp, fontWeight = FontWeight.SemiBold)
        Spacer(Modifier.width(6.dp))
        if (response != null) {
            BadgePill("v${response.version}", Accent, AccentSoft)
            if (response.pendingEventCount > 0) {
                Spacer(Modifier.width(6.dp))
                BadgePill("${response.pendingEventCount} 待处理", NatGold, NatGoldSoft)
            }
        }
        Spacer(Modifier.weight(1f))
        Text(
            "刷新",
            color = Accent,
            fontSize = 12.sp,
            modifier = Modifier.clickable { vm.refreshInteractive() },
        )
    }
    Spacer(Modifier.height(8.dp))
    if (response == null) {
        Text("正在读取状态卡…", color = Muted, fontSize = 13.sp)
        Spacer(Modifier.height(8.dp))
        Text(
            "重试",
            color = Accent,
            fontSize = 13.sp,
            modifier = Modifier.clickable { vm.refreshInteractive() },
        )
        return
    }
    if (response.cards.isEmpty()) {
        Text(
            "当前聊天还没有可渲染的状态卡。",
            color = Muted,
            fontSize = 12.sp,
            modifier = Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(12.dp))
                .background(Bg)
                .border(1.dp, Border, RoundedCornerShape(12.dp))
                .padding(vertical = 16.dp),
        )
        return
    }
    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
        response.cards.forEach { card ->
            WidgetStateCardView(
                card = card,
                busy = vm.interactiveBusy || vm.diceBusy,
                onAction = vm::executeCardAction,
            )
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun WidgetStateCardView(
    card: WidgetStateCard,
    busy: Boolean,
    onAction: (WidgetCardAction) -> Unit,
) {
    Column(
        Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(14.dp))
            .background(Bg)
            .border(1.dp, Border, RoundedCornerShape(14.dp))
            .padding(12.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) {
                Text(
                    card.title.ifBlank { card.kind.ifBlank { "状态卡" } },
                    color = TextMain,
                    fontSize = 15.sp,
                    fontWeight = FontWeight.Bold,
                )
                card.subtitle?.takeIf { it.isNotBlank() }?.let {
                    Text(
                        it,
                        color = Muted,
                        fontSize = 11.sp,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
            BadgePill("v${card.version}", Accent, AccentSoft)
        }
        if (card.badges.isNotEmpty()) {
            Spacer(Modifier.height(8.dp))
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                card.badges.forEach { badge ->
                    val color = toneColor(badge.tone)
                    Column(
                        Modifier
                            .clip(RoundedCornerShape(10.dp))
                            .background(toneBackground(badge.tone))
                            .border(1.dp, color.copy(alpha = 0.35f), RoundedCornerShape(10.dp))
                            .padding(horizontal = 8.dp, vertical = 5.dp),
                    ) {
                        Text(badge.label, color = Muted, fontSize = 10.sp, maxLines = 1)
                        Text(
                            badge.value,
                            color = color,
                            fontSize = 13.sp,
                            fontWeight = FontWeight.Bold,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
            }
        }
        if (card.rows.isNotEmpty()) {
            Spacer(Modifier.height(8.dp))
            Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                card.rows.forEach { row ->
                    Row(
                        Modifier
                            .fillMaxWidth()
                            .clip(RoundedCornerShape(8.dp))
                            .background(Hover.copy(alpha = 0.5f))
                            .padding(horizontal = 8.dp, vertical = 6.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(
                            row.key,
                            color = Muted,
                            fontSize = 12.sp,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                            modifier = Modifier.weight(0.4f),
                        )
                        Text(
                            row.value,
                            color = if (row.tone != null) toneColor(row.tone) else TextMain,
                            fontSize = 12.sp,
                            fontFamily = FontFamily.Monospace,
                            fontWeight = FontWeight.SemiBold,
                            modifier = Modifier.weight(0.6f),
                        )
                    }
                }
            }
        }
        if (card.actions.isNotEmpty()) {
            Spacer(Modifier.height(8.dp))
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                card.actions.forEach { action ->
                    val color = toneColor(action.tone)
                    Box(
                        Modifier
                            .clip(RoundedCornerShape(10.dp))
                            .background(if (busy) Hover else toneBackground(action.tone))
                            .border(1.dp, color.copy(alpha = 0.45f), RoundedCornerShape(10.dp))
                            .clickable(enabled = !busy) { onAction(action) }
                            .padding(horizontal = 10.dp, vertical = 7.dp),
                    ) {
                        Text(
                            action.label.ifBlank { action.summary.ifBlank { action.id } },
                            color = color,
                            fontSize = 12.sp,
                            fontWeight = FontWeight.SemiBold,
                        )
                    }
                }
            }
        }
    }
}
