package tt.client.ui

import android.content.Context
import android.net.Uri
import androidx.browser.customtabs.CustomTabsIntent

/**
 * The escape hatch for interactive HTML status-bar cards: the one place
 * the app hands a page to the browser. Normal chat never opens it, so the
 * system WebView (Huawei's modified build on HarmonyOS 4.2) is never
 * loaded for chat. Called only when the user taps such a card.
 */
object StatusBarCustomTab {
    /** Opens the rendered card in a Chrome Custom Tab (the user's browser). */
    fun open(context: Context, url: String) {
        CustomTabsIntent.Builder()
            .setShowTitle(true)
            .setUrlBarHidingEnabled(false)
            .build()
            .launchUrl(context, Uri.parse(url))
    }
}
