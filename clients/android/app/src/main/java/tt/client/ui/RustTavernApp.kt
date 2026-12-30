package tt.client.ui

import android.app.Application
import android.content.Context
import tt.client.data.Connection

/** Process-wide: the saved connection, on the main thread only. */
class RustTavernApp : Application() {
    lateinit var prefs: Prefs
        private set

    override fun onCreate() {
        super.onCreate()
        prefs = Prefs(getSharedPreferences("rusttavern", Context.MODE_PRIVATE))
    }
}

/** The client's own settings, kept apart from the server's data. */
class Prefs(private val storage: android.content.SharedPreferences) {
    var connection: Connection
        get() = Connection(
            baseUrl = storage.getString("baseUrl", "http://127.0.0.1:8000")!!,
            username = storage.getString("username", "")!!,
            password = storage.getString("password", "")!!,
        )
        set(value) = storage.edit()
            .putString("baseUrl", value.baseUrl)
            .putString("username", value.username)
            .putString("password", value.password)
            .apply()

    var enableTools: Boolean
        get() = storage.getBoolean("enableTools", true)
        set(value) = storage.edit().putBoolean("enableTools", value).apply()
}
