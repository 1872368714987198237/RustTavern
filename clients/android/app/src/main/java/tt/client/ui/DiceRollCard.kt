package tt.client.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import tt.client.model.DiceRoll

/** Tactile D&D / COC dice card with kept/dropped chips and NAT 20 / NAT 1 badges. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun DiceRollCard(roll: DiceRoll, compact: Boolean = false, modifier: Modifier = Modifier) {
    val crit = roll.isCriticalSuccess
    val fumble = roll.isCriticalFailure
    val d20 = hasD20(roll)
    val title = roll.label?.trim()?.takeIf { it.isNotEmpty() }
        ?: roll.formula.ifBlank { roll.normalized }
    val borderColor = when {
        crit -> NatGold.copy(alpha = 0.7f)
        fumble -> NatCrimson.copy(alpha = 0.7f)
        else -> Border
    }
    val background = when {
        crit -> NatGoldSoft
        fumble -> NatCrimsonSoft
        else -> Color(0xFF12151E)
    }

    Column(
        modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(14.dp))
            .background(background)
            .border(1.dp, borderColor, RoundedCornerShape(14.dp))
            .padding(if (compact) 10.dp else 14.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text("🎲", fontSize = 16.sp)
            Spacer(Modifier.width(6.dp))
            Text(
                title,
                color = TextMain,
                fontWeight = FontWeight.Bold,
                fontSize = 14.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f),
            )
            Spacer(Modifier.width(6.dp))
            Text(
                roll.normalized,
                color = Muted,
                fontSize = 11.sp,
                fontFamily = FontFamily.Monospace,
                modifier = Modifier
                    .clip(RoundedCornerShape(6.dp))
                    .background(Bg)
                    .padding(horizontal = 6.dp, vertical = 2.dp),
            )
            if (roll.secret) {
                Spacer(Modifier.width(4.dp))
                DiceChip("秘密", Muted, Hover)
            }
        }
        if (crit || fumble) {
            Spacer(Modifier.height(6.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                if (crit) {
                    DiceChip(if (d20) "✨ 大成功 · NAT 20" else "✨ 大成功", NatGold, NatGoldSoft)
                }
                if (fumble) {
                    DiceChip(if (d20) "大失败 · NAT 1" else "大失败", NatCrimson, NatCrimsonSoft)
                }
            }
        }
        Spacer(Modifier.height(8.dp))
        Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
            roll.terms.forEach { term ->
                if (term.kind != "dice") {
                    Text(
                        "${if (term.negative) "-" else "+"}${term.expression}",
                        color = if (term.negative) ErrorRed else Muted,
                        fontSize = 12.sp,
                        fontFamily = FontFamily.Monospace,
                        modifier = Modifier
                            .clip(RoundedCornerShape(8.dp))
                            .background(Bg)
                            .border(1.dp, Border, RoundedCornerShape(8.dp))
                            .padding(horizontal = 8.dp, vertical = 3.dp),
                    )
                } else {
                    FlowRow(
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                        verticalArrangement = Arrangement.spacedBy(4.dp),
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Text(
                            "${if (term.negative) "-" else ""}${term.expression}",
                            color = Muted,
                            fontSize = 11.sp,
                            fontFamily = FontFamily.Monospace,
                            modifier = Modifier.padding(top = 4.dp),
                        )
                        term.rolls.forEachIndexed { index, value ->
                            val kept = roll.isKept(term, index)
                            Text(
                                "[$value]",
                                color = if (kept) TextMain else Muted.copy(alpha = 0.65f),
                                fontSize = 12.sp,
                                fontFamily = FontFamily.Monospace,
                                fontWeight = if (kept) FontWeight.Bold else FontWeight.Normal,
                                style = TextStyle(
                                    textDecoration = if (kept) TextDecoration.None else TextDecoration.LineThrough,
                                ),
                                modifier = Modifier
                                    .clip(RoundedCornerShape(7.dp))
                                    .background(if (kept) AccentSoft else Bg)
                                    .border(
                                        1.dp,
                                        if (kept) Accent.copy(alpha = 0.6f) else Color.Transparent,
                                        RoundedCornerShape(7.dp),
                                    )
                                    .padding(horizontal = 6.dp, vertical = 3.dp),
                            )
                        }
                    }
                }
            }
        }
        Spacer(Modifier.height(10.dp))
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.Bottom) {
            Text("合计", color = Muted, fontSize = 11.sp)
            Spacer(Modifier.width(8.dp))
            Text(
                roll.total.toString(),
                color = when {
                    crit -> NatGold
                    fumble -> NatCrimson
                    else -> TextMain
                },
                fontSize = if (compact) 24.sp else 34.sp,
                fontWeight = FontWeight.Bold,
                fontFamily = FontFamily.Monospace,
            )
            Spacer(Modifier.weight(1f))
            resultPillText(roll)?.let { text ->
                val (fg, bg) = resultColors(roll)
                DiceChip(text, fg, bg)
            }
        }
        if (roll.summary.isNotBlank()) {
            Spacer(Modifier.height(6.dp))
            Text(roll.summary, color = Muted, fontSize = 12.sp, lineHeight = 17.sp)
        }
    }
}

@Composable
private fun DiceChip(text: String, color: Color, background: Color) {
    Text(
        text,
        color = color,
        fontSize = 11.sp,
        fontWeight = FontWeight.SemiBold,
        maxLines = 1,
        modifier = Modifier
            .clip(RoundedCornerShape(12.dp))
            .background(background)
            .padding(horizontal = 8.dp, vertical = 3.dp),
    )
}

internal fun hasD20(roll: DiceRoll): Boolean {
    val pattern = Regex("d20", RegexOption.IGNORE_CASE)
    return pattern.containsMatchIn(roll.normalized) ||
        roll.terms.any { pattern.containsMatchIn(it.expression) }
}

internal fun resultPillText(roll: DiceRoll): String? {
    val tier = roll.tier ?: when (roll.success) {
        true -> "成功"
        false -> "失败"
        null -> null
    }
    return when {
        roll.targetUnder != null -> if (tier != null) "目标 ${roll.targetUnder} $tier" else "目标 ${roll.targetUnder}"
        roll.dc != null -> if (tier != null) "DC ${roll.dc} $tier" else "DC ${roll.dc}"
        else -> tier
    }
}

internal fun resultColors(roll: DiceRoll): Pair<Color, Color> = when {
    roll.isCriticalSuccess -> NatGold to NatGoldSoft
    roll.isCriticalFailure -> NatCrimson to NatCrimsonSoft
    roll.success == true -> OkGreen to OkGreenSoft
    roll.success == false -> ErrorRed to NatCrimsonSoft
    else -> Muted to Hover
}
