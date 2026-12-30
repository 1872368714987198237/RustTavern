package tt.client.ui

import androidx.compose.animation.AnimatedVisibility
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
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Build
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material.icons.filled.KeyboardArrowUp
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.json.JSONArray
import org.json.JSONObject
import tt.client.model.ToolRun
import tt.client.model.diceRollFromData
import tt.client.model.optStringOrNull

/** Native collapsible card for live / persisted tool runs inside a chat bubble. */
@Composable
fun ToolRunCard(run: ToolRun, modifier: Modifier = Modifier) {
    val cardModifier = modifier.fillMaxWidth().padding(vertical = 2.dp)
    if (run.pending) {
        PendingToolRunCard(run, cardModifier)
        return
    }
    val dice = if (run.cardKind == "dice") diceRollFromData(run.data) else null
    if (dice != null) {
        DiceRollCard(roll = dice, compact = true, modifier = cardModifier)
        return
    }
    when (run.cardKind) {
        "state" -> StateToolRunCard(run, cardModifier)
        "recall" -> RecallToolRunCard(run, cardModifier)
        "calc" -> CalcToolRunCard(run, cardModifier)
        else -> GenericToolRunCard(run, cardModifier)
    }
}

@Composable
private fun RunContainer(modifier: Modifier, content: @Composable () -> Unit) {
    Column(
        modifier
            .clip(RoundedCornerShape(12.dp))
            .background(Color(0xFF12151E))
            .border(1.dp, Border, RoundedCornerShape(12.dp))
            .padding(8.dp),
    ) {
        content()
    }
}

@Composable
private fun RunHeader(run: ToolRun) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        Icon(Icons.Filled.Build, contentDescription = null, tint = Accent, modifier = Modifier.size(14.dp))
        Spacer(Modifier.width(6.dp))
        Text(
            run.name,
            color = TextMain,
            fontSize = 12.sp,
            fontFamily = FontFamily.Monospace,
            fontWeight = FontWeight.SemiBold,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f),
        )
        Spacer(Modifier.width(4.dp))
        ToolBadge(
            if (run.delegated) "扩展工具" else "内置工具",
            if (run.delegated) Accent else Muted,
            if (run.delegated) AccentSoft else Hover,
        )
        Spacer(Modifier.width(4.dp))
        ToolBadge(
            if (run.ok) "成功" else "失败",
            if (run.ok) OkGreen else ErrorRed,
            if (run.ok) OkGreenSoft else NatCrimsonSoft,
        )
    }
}

@Composable
private fun ExpandableHeader(run: ToolRun, open: Boolean, onToggle: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().clickable(onClick = onToggle),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(Icons.Filled.Build, contentDescription = null, tint = Accent, modifier = Modifier.size(14.dp))
        Spacer(Modifier.width(6.dp))
        Text(
            run.name,
            color = TextMain,
            fontSize = 12.sp,
            fontFamily = FontFamily.Monospace,
            fontWeight = FontWeight.SemiBold,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f),
        )
        Spacer(Modifier.width(4.dp))
        ToolBadge(
            if (run.delegated) "扩展工具" else "内置工具",
            if (run.delegated) Accent else Muted,
            if (run.delegated) AccentSoft else Hover,
        )
        Spacer(Modifier.width(4.dp))
        ToolBadge(
            if (run.ok) "成功" else "失败",
            if (run.ok) OkGreen else ErrorRed,
            if (run.ok) OkGreenSoft else NatCrimsonSoft,
        )
        Icon(
            if (open) Icons.Filled.KeyboardArrowUp else Icons.Filled.KeyboardArrowDown,
            contentDescription = null,
            tint = Muted,
            modifier = Modifier.size(18.dp),
        )
    }
}

@Composable
private fun ToolBadge(text: String, color: Color, background: Color) {
    Text(
        text,
        color = color,
        fontSize = 10.sp,
        fontWeight = FontWeight.SemiBold,
        maxLines = 1,
        modifier = Modifier
            .clip(RoundedCornerShape(8.dp))
            .background(background)
            .padding(horizontal = 5.dp, vertical = 2.dp),
    )
}

@Composable
private fun PendingToolRunCard(run: ToolRun, modifier: Modifier) {
    RunContainer(modifier) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Icon(Icons.Filled.Build, contentDescription = null, tint = Accent, modifier = Modifier.size(14.dp))
            Spacer(Modifier.width(6.dp))
            Text(
                run.name,
                color = TextMain,
                fontSize = 12.sp,
                fontFamily = FontFamily.Monospace,
                fontWeight = FontWeight.SemiBold,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f),
            )
            Spacer(Modifier.width(4.dp))
            ToolBadge(
                if (run.delegated) "扩展工具" else "内置工具",
                if (run.delegated) Accent else Muted,
                if (run.delegated) AccentSoft else Hover,
            )
            Spacer(Modifier.width(6.dp))
            CircularProgressIndicator(modifier = Modifier.size(12.dp), strokeWidth = 2.dp, color = Accent)
            Spacer(Modifier.width(4.dp))
            Text("运行中…", color = Accent, fontSize = 11.sp)
        }
        if (run.arguments.isNotBlank()) {
            Spacer(Modifier.height(4.dp))
            Text(
                run.arguments,
                color = Muted,
                fontSize = 11.sp,
                fontFamily = FontFamily.Monospace,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

@Composable
private fun GenericToolRunCard(run: ToolRun, modifier: Modifier) {
    var open by remember(run.callId, run.pending) { mutableStateOf(false) }
    val args = parseArgsObject(run.arguments)
    val dataText = formatJsonValue(run.data)
    RunContainer(modifier) {
        ExpandableHeader(run, open) { open = !open }
        val content = run.content.trim()
        if (content.isNotEmpty()) {
            Spacer(Modifier.height(4.dp))
            Text(
                content,
                color = if (run.ok) Muted else ErrorRed,
                fontSize = 11.sp,
                maxLines = if (open) 8 else 2,
                overflow = TextOverflow.Ellipsis,
            )
        }
        AnimatedVisibility(open) {
            Column(Modifier.padding(top = 6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Text("参数", color = Muted, fontSize = 10.sp, fontWeight = FontWeight.SemiBold)
                JsonBlock(args?.toString(2) ?: run.arguments.ifBlank { "{}" })
                if (dataText != null) {
                    Text("返回数据", color = Muted, fontSize = 10.sp, fontWeight = FontWeight.SemiBold)
                    JsonBlock(dataText)
                }
            }
        }
    }
}

@Composable
private fun StateToolRunCard(run: ToolRun, modifier: Modifier) {
    var open by remember(run.callId) { mutableStateOf(false) }
    val data = run.data as? JSONObject
    val args = parseArgsObject(run.arguments)
    val patch = args?.optJSONObject("patch")
    val reason = args?.optStringOrNull("reason")
    val version = data?.takeIf { it.has("version") }?.optLong("version")
    RunContainer(modifier) {
        ExpandableHeader(run, open) { open = !open }
        Spacer(Modifier.height(5.dp))
        Row(horizontalArrangement = Arrangement.spacedBy(5.dp), verticalAlignment = Alignment.CenterVertically) {
            version?.let { ToolBadge("v$it", Accent, AccentSoft) }
            reason?.takeIf { it.isNotBlank() }?.let { ToolBadge(it.take(24), TextMain, Hover) }
        }
        patch?.let {
            Spacer(Modifier.height(4.dp))
            Text(
                "补丁 ${truncateText(it.toString(), 96)}",
                color = Muted,
                fontSize = 11.sp,
                fontFamily = FontFamily.Monospace,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        if (!run.ok && run.content.isNotBlank()) {
            Spacer(Modifier.height(4.dp))
            Text(run.content, color = ErrorRed, fontSize = 11.sp)
        }
        AnimatedVisibility(open) {
            val stateJson = data?.optJSONObject("state") ?: data
            Column(Modifier.padding(top = 6.dp)) {
                Text("状态 JSON", color = Muted, fontSize = 10.sp, fontWeight = FontWeight.SemiBold)
                Spacer(Modifier.height(4.dp))
                JsonBlock(formatJsonValue(stateJson) ?: "{}")
            }
        }
    }
}

private data class RecallHitView(val index: Int, val author: String, val excerpt: String)

private fun recallHits(data: Any?): List<RecallHitView> {
    val array = data as? JSONArray ?: return emptyList()
    return (0 until array.length()).mapNotNull { position ->
        val item = array.optJSONObject(position) ?: return@mapNotNull null
        RecallHitView(
            index = if (item.has("index")) item.optInt("index", position) else position,
            author = item.optString("author"),
            excerpt = item.optString("excerpt"),
        )
    }
}

@Composable
private fun RecallToolRunCard(run: ToolRun, modifier: Modifier) {
    val hits = recallHits(run.data)
    RunContainer(modifier) {
        RunHeader(run)
        Spacer(Modifier.height(5.dp))
        if (hits.isEmpty()) {
            Text(
                run.content.ifBlank { "未找到匹配的历史消息。" },
                color = Muted,
                fontSize = 11.sp,
            )
        } else {
            Column(verticalArrangement = Arrangement.spacedBy(5.dp)) {
                hits.forEach { hit ->
                    Column(
                        Modifier
                            .fillMaxWidth()
                            .clip(RoundedCornerShape(8.dp))
                            .background(Bg)
                            .padding(horizontal = 8.dp, vertical = 5.dp),
                    ) {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            ToolBadge("楼层 #${hit.index + 1}", Accent, AccentSoft)
                            if (hit.author.isNotBlank()) {
                                Spacer(Modifier.width(5.dp))
                                Text(
                                    hit.author,
                                    color = Muted,
                                    fontSize = 10.sp,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            }
                        }
                        Spacer(Modifier.height(3.dp))
                        Text(
                            hit.excerpt.ifBlank { "（无摘录）" },
                            color = Muted,
                            fontSize = 11.sp,
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun CalcToolRunCard(run: ToolRun, modifier: Modifier) {
    val data = run.data as? JSONObject
    val args = parseArgsObject(run.arguments)
    val expression = data?.optStringOrNull("expression")
        ?: args?.optStringOrNull("expression")
        ?: run.arguments
    val value = data?.opt("value")
    val result = if (run.ok && value != null && value != JSONObject.NULL) {
        value.toString()
    } else {
        run.content.ifBlank { "计算失败" }
    }
    RunContainer(modifier) {
        RunHeader(run)
        Spacer(Modifier.height(5.dp))
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            Text(
                expression,
                color = Muted,
                fontSize = 12.sp,
                fontFamily = FontFamily.Monospace,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier
                    .weight(1f, fill = false)
                    .clip(RoundedCornerShape(8.dp))
                    .background(Bg)
                    .border(1.dp, Border, RoundedCornerShape(8.dp))
                    .padding(horizontal = 8.dp, vertical = 4.dp),
            )
            Text("=", color = Muted, fontSize = 13.sp)
            Text(
                result,
                color = if (run.ok) Accent else ErrorRed,
                fontSize = 14.sp,
                fontWeight = FontWeight.Bold,
                fontFamily = FontFamily.Monospace,
                modifier = Modifier
                    .clip(RoundedCornerShape(8.dp))
                    .background(if (run.ok) AccentSoft else NatCrimsonSoft)
                    .padding(horizontal = 8.dp, vertical = 4.dp),
            )
        }
    }
}

@Composable
private fun JsonBlock(text: String) {
    Box(
        Modifier
            .fillMaxWidth()
            .heightIn(max = 180.dp)
            .clip(RoundedCornerShape(8.dp))
            .background(Bg)
            .border(1.dp, Border, RoundedCornerShape(8.dp))
            .verticalScroll(rememberScrollState())
            .padding(8.dp),
    ) {
        Text(
            text,
            color = Muted,
            fontSize = 10.sp,
            fontFamily = FontFamily.Monospace,
            modifier = Modifier.horizontalScroll(rememberScrollState()),
        )
    }
}

private fun parseArgsObject(raw: String): JSONObject? = runCatching {
    val trimmed = raw.trim()
    if (trimmed.startsWith("{")) JSONObject(trimmed) else null
}.getOrNull()

private fun formatJsonValue(value: Any?): String? = when (value) {
    null, JSONObject.NULL -> null
    is JSONObject -> value.toString(2)
    is JSONArray -> value.toString(2)
    else -> value.toString()
}

private fun truncateText(text: String, max: Int): String {
    val trimmed = text.trim()
    return if (trimmed.length > max) trimmed.take(max) + "…" else trimmed
}
