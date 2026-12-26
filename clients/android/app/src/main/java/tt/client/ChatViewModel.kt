package tt.client

import android.app.Application
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import okhttp3.Call
import org.json.JSONObject

/**
 * Screen state and the calls behind it. Every answer lands on the main
 * thread; a failed call is shown, never swallowed.
 */
class ChatViewModel(app: Application) : androidx.lifecycle.AndroidViewModel(app) {
    private val prefs = (app as RustTavernApp).prefs

    var connection by mutableStateOf(prefs.connection)
        private set
    var link by mutableStateOf(Link.OFFLINE)
        private set
    var error by mutableStateOf<String?>(null)
    var characters by mutableStateOf<List<Character>>(emptyList())
        private set
    var selected by mutableStateOf<Character?>(null)
        private set
    var chats by mutableStateOf<List<ChatSummary>>(emptyList())
        private set
    var chat by mutableStateOf<Chat?>(null)
        private set
    var live by mutableStateOf<Live?>(null)
        private set
    var model by mutableStateOf<String?>(null)
        private set
    var preset by mutableStateOf<String?>(null)
        private set
    var presets by mutableStateOf<List<String>>(emptyList())
        private set

    private var client = RustTavernApiClient(connection)
    private var stream: Call? = null

    fun saveConnection(next: Connection) {
        connection = next
        prefs.connection = next
        client = RustTavernApiClient(next)
        connect()
    }

    fun connect() {
        link = Link.CHECKING
        client.health { result -> onMain(result) { link = Link.ONLINE; loadCharacters(); loadPresets(); loadSettings() } }
    }

    fun select(character: Character) {
        selected = character
        chat = null
        client.chats(character.name) { result -> onMain(result) { chats = it; it.maxByOrNull(ChatSummary::date)?.let { open(it.fileName) } } }
    }

    fun open(file: String) {
        val character = selected ?: return
        client.chat(character.name, file) { result -> onMain(result) { chat = it } }
    }

    fun send(text: String) {
        val character = selected ?: return error("先选择角色")
        val chat = chat ?: return error("这个角色还没有聊天")
        val trimmed = text.trim()
        if (trimmed.isEmpty()) return
        if (trimmed.startsWith("/") && !trimmed.startsWith("//")) {
            client.slash(character.name, chat.fileName, trimmed) { result ->
                onMain(result) {
                    val r = it.getJSONObject("result")
                    if (r.optBoolean("is_error")) error = r.optString("error_message")
                    else it.optJSONObject("chat")?.let { c -> this.chat = RustTavernApiClient.readChat(c) }
                }
            }
            return
        }
        client.start(character.name, chat.fileName, "normal", trimmed) { result -> onMain(result) { follow(it) } }
    }

    fun abort() {
        client.abort(live?.generationId) { result -> onMain(result) { if (!it) error = "没有正在进行的生成" } }
    }

    fun patchSettings(patch: JSONObject) {
        client.patchSettings(patch) { result -> onMain(result) { applySettings(it) } }
    }

    fun choosePreset(name: String) {
        client.patchSettings(JSONObject().put("oai_settings", JSONObject().put("preset_settings_openai", name))) {
            onMain(it) { applySettings(it) }
        }
    }

    fun showError(message: String) {
        error = message
    }

    fun dismissError() {
        error = null
    }

    /** Posts to the main thread and shows a failure in `error`. */
    private fun <T> onMain(result: Result<T>, then: (T) -> Unit) {
        val app = getApplication<RustTavernApp>()
        android.os.Handler(app.mainLooper).post {
            result.fold(then) { error = it.message }
        }
    }

    private fun follow(id: String) {
        live = Live(id)
        stream = client.stream(id, onFrame = { frame -> onMain(Result.success(frame)) { applyFrame(it) } },
            onClosed = { result -> if (result.isFailure) onMain(result) { live = null; error = (result.exceptionOrNull()?.message) } })
    }

    private fun applyFrame(frame: StreamFrame) {
        when (frame) {
            StreamFrame.Started -> Unit
            is StreamFrame.Delta -> live = live?.copy(text = live!!.text + frame.text, reasoning = live!!.reasoning + frame.reasoning)
            is StreamFrame.Done -> {
                val current = live
                live = null
                val history = chat
                if (frame.messageIndex == null) {
                    // Impersonate writes nothing: the draft goes back to the composer.
                    pendingDraft = frame.text
                    return
                }
                if (history != null) {
                    val index = frame.messageIndex
                    val message = Message(history.characterName, false, false, frame.text, reasoning = current?.reasoning?.takeIf { it.isNotEmpty() })
                    chat = history.copy(messages = history.messages.toMutableList().also { list ->
                        if (index < list.size) list[index] = message else list += message
                    })
                }
            }
            is StreamFrame.Error -> {
                live = null
                error = "[${frame.code}] ${frame.message}"
            }
        }
    }

    /** An impersonated reply the composer picks up. */
    var pendingDraft by mutableStateOf<String?>(null)
        private set

    fun takeDraft(): String? = pendingDraft.also { pendingDraft = null }

    private fun loadCharacters() {
        client.listCharacters { result -> onMain(result) { characters = it; selected?.let(this::select) } }
    }

    private fun loadPresets() {
        client.presets { result -> onMain(result) { presets = it } }
    }

    private fun loadSettings() {
        client.settings { result -> onMain(result) { applySettings(it) } }
    }

    private fun applySettings(settings: JSONObject) {
        val oai = settings.optJSONObject("sillytavern")?.optJSONObject("oai_settings")
        model = oai?.optString("custom_model")?.takeIf { it.isNotEmpty() && it != "null" }
        preset = oai?.optString("preset_settings_openai")?.takeIf { it.isNotEmpty() && it != "null" }
    }
}
