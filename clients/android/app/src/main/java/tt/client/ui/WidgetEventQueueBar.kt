package tt.client.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import tt.client.model.ReactionMode
import tt.client.model.WidgetEvent

/** Compact bar above the composer for pending widget events and the reaction mode. */
@Composable
fun WidgetEventQueueBar(
    events: List<WidgetEvent>,
    mode: ReactionMode,
    busy: Boolean,
    onTriggerReaction: () -> Unit,
    onClearEvents: () -> Unit,
    onChangeMode: (ReactionMode) -> Unit,
    modifier: Modifier = Modifier,
) {
    val pending = events.filter { !it.consumed }
    if (pending.isEmpty() && mode == ReactionMode.QUEUE) return

    Column(
        modifier
            .padding(horizontal = 12.dp, vertical = 4.dp)
            .fillMaxWidth()
            .clip(RoundedCornerShape(14.dp))
            .background(Panel)
            .border(1.dp, Border, RoundedCornerShape(14.dp))
            .padding(horizontal = 10.dp, vertical = 8.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            if (pending.isNotEmpty()) {
                Row(
                    Modifier
                        .weight(1f)
                        .horizontalScroll(rememberScrollState()),
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    pending.forEach { item -> EventChip(item) }
                }
                if (pending.size > 1) {
                    Text(
                        "${pending.size} 条",
                        color = Accent,
                        fontSize = 11.sp,
                        fontWeight = FontWeight.Bold,
                        modifier = Modifier.padding(horizontal = 4.dp),
                    )
                }
                Spacer(Modifier.width(6.dp))
                Button(
                    onClick = onTriggerReaction,
                    enabled = !busy,
                    contentPadding = PaddingValues(horizontal = 10.dp, vertical = 4.dp),
                    colors = ButtonDefaults.buttonColors(containerColor = Accent, contentColor = Bg),
                ) {
                    Text(if (busy) "回应中…" else "让 TA 回应", fontSize = 12.sp, fontWeight = FontWeight.Bold)
                }
                Spacer(Modifier.width(2.dp))
                TextButton(
                    onClick = onClearEvents,
                    enabled = !busy,
                    contentPadding = PaddingValues(horizontal = 6.dp, vertical = 2.dp),
                ) {
                    Text("清空", color = Muted, fontSize = 12.sp)
                }
            } else {
                Text(
                    "当前回应模式：${mode.label}",
                    color = Muted,
                    fontSize = 12.sp,
                    modifier = Modifier.weight(1f),
                )
            }
        }
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text("回应模式", color = Muted, fontSize = 11.sp)
            Spacer(Modifier.width(8.dp))
            Row(
                Modifier
                    .clip(RoundedCornerShape(12.dp))
                    .background(Bg)
                    .padding(2.dp),
                horizontalArrangement = Arrangement.spacedBy(2.dp),
            ) {
                ReactionMode.entries.forEach { option ->
                    val selected = option == mode
                    Text(
                        option.label,
                        color = if (selected) Bg else Muted,
                        fontSize = 11.sp,
                        fontWeight = if (selected) FontWeight.Bold else FontWeight.Normal,
                        modifier = Modifier
                            .clip(RoundedCornerShape(10.dp))
                            .background(if (selected) Accent else Color.Transparent)
                            .clickable { onChangeMode(option) }
                            .padding(horizontal = 10.dp, vertical = 4.dp),
                    )
                }
            }
        }
    }
}

@Composable
private fun EventChip(item: WidgetEvent) {
    val label = item.summary.trim().ifEmpty { item.event }
    Text(
        "${eventIcon(item)} $label",
        color = TextMain,
        fontSize = 12.sp,
        maxLines = 1,
        overflow = TextOverflow.Ellipsis,
        modifier = Modifier
            .clip(RoundedCornerShape(12.dp))
            .background(Hover)
            .border(1.dp, Border, RoundedCornerShape(12.dp))
            .padding(horizontal = 8.dp, vertical = 4.dp),
    )
}

internal fun eventIcon(item: WidgetEvent): String {
    val text = "${item.source} ${item.event} ${item.summary}".lowercase()
    return when {
        Regex("blackjack|21点|poker|牌|筹码|荷官").containsMatchIn(text) -> "🃏"
        Regex("dice|骰|roll").containsMatchIn(text) -> "🎲"
        else -> "⚡"
    }
}
