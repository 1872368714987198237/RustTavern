package tt.client

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowRight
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
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** One bubble: author line, collapsible reasoning, tool run cards, Markdown body, copy. */
@Composable
fun MessageBubble(
    name: String,
    isUser: Boolean,
    meta: String,
    reasoning: String?,
    text: String,
    toolRuns: List<ToolRun> = emptyList(),
    streaming: Boolean = false,
    modifier: Modifier = Modifier,
) {
    val clipboard = LocalClipboardManager.current
    Box(
        modifier
            .fillMaxWidth()
            .padding(horizontal = 12.dp, vertical = 5.dp),
        contentAlignment = if (isUser) Alignment.CenterEnd else Alignment.CenterStart,
    ) {
        Column(
            Modifier
                .widthIn(max = 340.dp)
                .clip(RoundedCornerShape(16.dp))
                .background(if (isUser) BubbleUser else BubbleAi)
                .border(1.dp, if (isUser) Accent.copy(alpha = 0.5f) else Border, RoundedCornerShape(16.dp))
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
            MarkdownText(text, Modifier.padding(top = 4.dp))
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
                if (streaming) {
                    Text("▍", color = Accent, fontWeight = FontWeight.Bold)
                    Spacer(Modifier.width(6.dp))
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
