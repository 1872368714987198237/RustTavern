package tt.client

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.lifecycle.viewmodel.compose.viewModel
import androidx.navigation.compose.NavHost
import androidx.navigation.compose.composable
import androidx.navigation.compose.rememberNavController

/** Three destinations; no WebView anywhere in the view hierarchy. */
class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        setContent {
            RustTavernTheme {
                val nav = rememberNavController()
                val vm: ChatViewModel = viewModel()
                NavHost(nav, startDestination = "chat") {
                    composable("chat") { ChatScreen(vm, onCharacters = { nav.navigate("characters") }, onSettings = { nav.navigate("settings") }) }
                    composable("characters") { CharactersScreen(vm, onBack = { nav.popBackStack() }) }
                    composable("settings") { SettingsScreen(vm, onBack = { nav.popBackStack() }) }
                }
            }
        }
    }
}
