package tt.client.ui

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color

// Cherry Studio / 猫箱 dark glass: near-black panels, violet user bubbles,
// slate assistant bubbles, one blue accent.
val Bg = Color(0xFF0F1116)
val Panel = Color(0xFF161920)
val Hover = Color(0xFF212631)
val TextMain = Color(0xFFE6E8EE)
val Muted = Color(0xFF8B93A7)
val Accent = Color(0xFF7C9CF5)
val AccentSoft = Color(0xFF2A334D)
val BubbleUser = Color(0xFF3D377A)
val BubbleAi = Color(0xFF1C2029)
val Border = Color(0xFF272C38)
val Reasoning = Color(0xFF9AA4C0)
val ErrorRed = Color(0xFFF2716C)
val OkGreen = Color(0xFF5CD18B)
val OkGreenSoft = Color(0xFF173326)
val NatGold = Color(0xFFFFB648)
val NatGoldSoft = Color(0xFF33280F)
val NatCrimson = Color(0xFFFF5C7A)
val NatCrimsonSoft = Color(0xFF351A22)

@Composable
fun RustTavernTheme(content: @Composable () -> Unit) {
    MaterialTheme(
        colorScheme = darkColorScheme(
            primary = Accent,
            onPrimary = Bg,
            background = Bg,
            surface = Panel,
            onBackground = TextMain,
            onSurface = TextMain,
            surfaceVariant = Hover,
            onSurfaceVariant = Muted,
            outline = Border,
            error = ErrorRed,
        ),
        content = content,
    )
}
