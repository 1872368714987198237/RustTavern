package tt.client

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.runtime.DisposableEffect
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.viewmodel.compose.viewModel
import androidx.navigation.compose.NavHost
import androidx.navigation.compose.composable
import androidx.navigation.compose.rememberNavController
import tt.client.ui.CharactersScreen
import tt.client.ui.ChatScreen
import tt.client.ui.RustTavernTheme
import tt.client.ui.SettingsScreen
import tt.client.vm.ChatViewModel

/** Three destinations; no WebView anywhere in the view hierarchy. */
class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        setContent {
            RustTavernTheme {
                val vm: ChatViewModel = viewModel()
                val activityLifecycle = this@MainActivity.lifecycle
                // The `/api/v1/events` listener only runs while the app is visible.
                DisposableEffect(activityLifecycle) {
                    val observer = LifecycleEventObserver { _, event ->
                        when (event) {
                            Lifecycle.Event.ON_START -> vm.setHostActive(true)
                            Lifecycle.Event.ON_STOP -> vm.setHostActive(false)
                            else -> Unit
                        }
                    }
                    activityLifecycle.addObserver(observer)
                    if (activityLifecycle.currentState.isAtLeast(Lifecycle.State.STARTED)) {
                        vm.setHostActive(true)
                    }
                    onDispose { activityLifecycle.removeObserver(observer) }
                }
                val nav = rememberNavController()
                NavHost(nav, startDestination = "chat") {
                    composable("chat") { ChatScreen(vm, onCharacters = { nav.navigate("characters") }, onSettings = { nav.navigate("settings") }) }
                    composable("characters") { CharactersScreen(vm, onBack = { nav.popBackStack() }) }
                    composable("settings") { SettingsScreen(vm, onBack = { nav.popBackStack() }) }
                }
            }
        }
    }
}
