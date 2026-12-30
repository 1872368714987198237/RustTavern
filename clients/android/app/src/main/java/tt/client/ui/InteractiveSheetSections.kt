package tt.client.ui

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
import tt.client.model.WidgetCardAction
import tt.client.model.WidgetStateCard
import tt.client.vm.ChatViewModel
import tt.client.vm.executeCardAction
import tt.client.vm.refreshInteractive
import tt.client.vm.rollbackState

@Composable
internal fun StateTab(vm: ChatViewModel) {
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
internal fun CardsTab(vm: ChatViewModel) {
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