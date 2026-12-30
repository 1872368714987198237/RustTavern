package tt.client.vm

import android.app.Application
import android.os.Handler
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import okhttp3.Call
import org.json.JSONObject
import tt.client.data.Connection
import tt.client.data.DiscoveredServer
import tt.client.data.LanDiscovery
import tt.client.data.RustTavernApiClient
import tt.client.model.Character
import tt.client.model.Chat
import tt.client.model.ChatConflict
import tt.client.model.ChatSummary
import tt.client.model.ColdBackup
import tt.client.model.ConnectionsOverview
import tt.client.model.DiceRoll
import tt.client.model.InteractiveState
import tt.client.model.Link
import tt.client.model.Live
import tt.client.model.PromptInspectResponse
import tt.client.model.QuickSwitchRequest
import tt.client.model.RetryNotice
import tt.client.model.WidgetCardsResponse
import tt.client.model.optStringOrNull
import tt.client.ui.RustTavernApp
import tt.client.data.connections
import tt.client.data.quickSwitch

/** Page size for `?tail=` chat loads and older-message pagination. */
const val CHAT_TAIL_PAGE = 80

/**
 * Screen state and the calls behind it. Every answer lands on the main
 * thread; a failed call is shown, never swallowed.
 */
class ChatViewModel(app: Application) : androidx.lifecycle.AndroidViewModel(app) {
    private val prefs = (app as RustTavernApp).prefs
    internal val handler = Handler(app.mainLooper)

    var connection by mutableStateOf(prefs.connection)
        internal set
    var link by mutableStateOf(Link.OFFLINE)
        internal set
    var error by mutableStateOf<String?>(null)
    internal set
    var characters by mutableStateOf<List<Character>>(emptyList())
        internal set
    var selected by mutableStateOf<Character?>(null)
        internal set
    var chats by mutableStateOf<List<ChatSummary>>(emptyList())
        internal set
    var chat by mutableStateOf<Chat?>(null)
        internal set
    var live by mutableStateOf<Live?>(null)
        internal set
    var model by mutableStateOf<String?>(null)
        internal set
    var preset by mutableStateOf<String?>(null)
        internal set
    var presets by mutableStateOf<List<String>>(emptyList())
        internal set
    var retryNotice by mutableStateOf<RetryNotice?>(null)
        internal set
    var conflict by mutableStateOf<ChatConflict?>(null)
        internal set
    var widgetCards by mutableStateOf<WidgetCardsResponse?>(null)
        internal set
    var promptInspect by mutableStateOf<PromptInspectResponse?>(null)
        internal set
    var promptInspectBusy by mutableStateOf(false)
        internal set
    var promptInspectError by mutableStateOf<String?>(null)
        internal set
    var loadingOlder by mutableStateOf(false)
        internal set
    var chatBusy by mutableStateOf(false)
        internal set
    var notice by mutableStateOf<String?>(null)
        internal set

    var backups by mutableStateOf<List<ColdBackup>>(emptyList())
        internal set
    var backupsLoading by mutableStateOf(false)
        internal set
    var backupsBusy by mutableStateOf(false)
        internal set
    var backupsError by mutableStateOf<String?>(null)
        internal set

    var connectionsOverview by mutableStateOf<ConnectionsOverview?>(null)
        internal set
    var quickSwitchBusy by mutableStateOf(false)
        internal set
    var interactiveState by mutableStateOf<InteractiveState?>(null)
        internal set
    var interactiveBusy by mutableStateOf(false)
        internal set
    var recentDiceRolls by mutableStateOf<List<DiceRoll>>(emptyList())
        internal set
    var diceBusy by mutableStateOf(false)
        internal set
    var reactionBusy by mutableStateOf(false)
        internal set
    var enableTools by mutableStateOf(prefs.enableTools)
        internal set
    var assistantCreating by mutableStateOf(false)
        internal set

    var scanningLan by mutableStateOf(false)
        internal set
    var lanScanned by mutableStateOf(false)
        internal set
    var discoveredServers by mutableStateOf<List<DiscoveredServer>>(emptyList())
        internal set

    /** An impersonated reply the composer picks up. */
    var pendingDraft by mutableStateOf<String?>(null)
        internal set

    internal var client = RustTavernApiClient(connection)
    internal var stream: Call? = null
    internal var events: Call? = null
    internal var eventsReconnect: Runnable? = null
    internal var eventsToken = 0
    internal var eventsFailures = 0
    internal var lastRevision = 0L
    private var openRequestToken = 0
    internal var hostActive = false
    internal var backupsLoaded = false
    internal var autoReaction: Runnable? = null
    internal var lanSession: LanDiscovery.Session? = null

    init {
        connect()
    }

    fun saveConnection(next: Connection) {
        val serverChanged = next.base != connection.base
        stopEvents()
        stream?.cancel()
        stream = null
        retryNotice = null
        cancelAutoReaction()
        cancelLanScan()
        connection = next
        prefs.connection = next
        client = RustTavernApiClient(next)
        live = null
        conflict = null
        widgetCards = null
        promptInspect = null
        promptInspectError = null
        notice = null
        if (serverChanged) {
            lastRevision = 0L
            selected = null
            chats = emptyList()
            chat = null
            interactiveState = null
            connectionsOverview = null
            recentDiceRolls = emptyList()
            backups = emptyList()
            backupsLoaded = false
            backupsError = null
        }
        link = Link.OFFLINE
        connect()
    }

    fun connect() {
        stopEvents()
        link = Link.CHECKING
        client.health { result ->
            handler.post {
                result.fold(
                    onSuccess = {
                        link = Link.ONLINE
                        if (hostActive) startEvents()
                        loadCharacters()
                        loadPresets()
                        loadSettings()
                        refreshConnections()
                        if (chat != null) refreshInteractive()
                    },
                    onFailure = {
                        link = Link.OFFLINE
                        error = it.message
                    },
                )
            }
        }
    }

    /** Ties the `/api/v1/events` listener to the activity's start/stop. */
    fun setHostActive(active: Boolean) {
        hostActive = active
        if (active) {
            if (link == Link.ONLINE) startEvents()
        } else {
            stopEvents()
        }
    }

    fun select(character: Character) {
        cancelAutoReaction()
        openRequestToken++
        selected = character
        chat = null
        chats = emptyList()
        interactiveState = null
        widgetCards = null
        conflict = null
        promptInspect = null
        promptInspectError = null
        recentDiceRolls = emptyList()
        client.chats(character.name) { result ->
            onMain(result) { list ->
                chats = list
                list.maxByOrNull(ChatSummary::date)?.let { open(it.fileName) }
            }
        }
    }

    fun open(file: String) {
        val character = selected ?: return
        val characterName = character.name
        val token = ++openRequestToken
        val sameChat = chat?.fileName == file && chat?.characterName == characterName
        if (!sameChat) {
            cancelAutoReaction()
            interactiveState = null
            widgetCards = null
            recentDiceRolls = emptyList()
            conflict = null
            promptInspect = null
            promptInspectError = null
        }
        client.chat(characterName, file, tail = CHAT_TAIL_PAGE) { result ->
            onMain(result) { loaded ->
                if (token == openRequestToken && selected?.name == characterName) {
                    chat = loaded
                    refreshInteractive()
                }
            }
        }
    }

    fun refreshConnections() {
        client.connections { result -> onMain(result) { applyOverview(it) } }
    }

    fun quickSwitch(request: QuickSwitchRequest) {
        if (request.toJson().length() == 0 || quickSwitchBusy) return
        quickSwitchBusy = true
        client.quickSwitch(request) { result ->
            handler.post {
                quickSwitchBusy = false
                result.fold(
                    onSuccess = { overview ->
                        applyOverview(overview)
                        if (request.profileId != null) loadSettings()
                    },
                    onFailure = { error = it.message },
                )
            }
        }
    }

    fun updateEnableTools(enabled: Boolean) {
        enableTools = enabled
        prefs.enableTools = enabled
    }

    fun abort() {
        cancelAutoReaction()
        retryNotice = null
        client.abort(live?.generationId) { result -> onMain(result) { if (!it) error = "没有正在进行的生成" } }
    }

    fun patchSettings(patch: JSONObject) {
        client.patchSettings(patch) { result -> onMain(result) { applySettings(it) } }
    }

    fun showError(message: String) {
        error = message
    }

    fun dismissError() {
        error = null
    }

    fun dismissNotice() {
        notice = null
    }

    fun takeDraft(): String? = pendingDraft.also { pendingDraft = null }

    override fun onCleared() {
        stream?.cancel()
        stopEvents()
        cancelAutoReaction()
        cancelLanScan()
        super.onCleared()
    }

    /** Posts to the main thread and shows a failure in `error`. */
    internal fun <T> onMain(result: Result<T>, then: (T) -> Unit) {
        handler.post {
            result.fold(then) { error = it.message }
        }
    }

    internal fun refreshChatsForSelected() {
        val character = selected ?: return
        val name = character.name
        client.chats(name) { result ->
            onMain(result) { list ->
                if (selected?.name == name) chats = list
            }
        }
    }

    internal fun refreshOpenChat() {
        val character = selected ?: return
        val current = chat ?: return
        val characterName = character.name
        val fileName = current.fileName
        val window = maxOf(CHAT_TAIL_PAGE, current.messages.size)
        client.chat(characterName, fileName, tail = window) { result ->
            onMain(result) { loaded ->
                if (selected?.name == characterName && chat?.fileName == fileName) {
                    chat = loaded
                    refreshInteractive()
                }
            }
        }
    }

    internal fun loadCharacters() {
        client.listCharacters { result ->
            onMain(result) { list ->
                characters = list
                selected?.let { current ->
                    selected = list.firstOrNull { it.name == current.name } ?: current
                }
            }
        }
    }

    internal fun loadPresets() {
        client.presets { result -> onMain(result) { presets = it } }
    }

    internal fun loadSettings() {
        client.settings { result -> onMain(result) { applySettings(it) } }
    }

    internal fun applyOverview(overview: ConnectionsOverview) {
        connectionsOverview = overview
        model = overview.active.model.takeIf { it.isNotBlank() }
        preset = overview.active.preset?.takeIf { it.isNotBlank() }
    }

    internal fun applySettings(settings: JSONObject) {
        val oai = settings.optJSONObject("sillytavern")?.optJSONObject("oai_settings")
        model = oai?.optStringOrNull("custom_model")
        preset = oai?.optStringOrNull("preset_settings_openai")
    }
}
