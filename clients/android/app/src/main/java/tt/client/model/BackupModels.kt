package tt.client.model

import org.json.JSONObject
import java.util.Locale

const val MANUAL_BACKUP_REASON = "manual_android"

/** One cold backup returned by `GET /api/v1/backups?scope=all`. */
data class ColdBackup(
    val id: String,
    val scope: String,
    val target: String,
    val character: String?,
    val chatFile: String?,
    val createdAt: String,
    val sizeBytes: Long,
    val reason: String?,
) {
    val label: String
        get() = target.ifBlank { chatFile.orEmpty().ifBlank { character.orEmpty() } }.ifBlank { scope }
}

fun parseColdBackup(o: JSONObject): ColdBackup = ColdBackup(
    id = o.optString("id").ifEmpty { o.optString("backup_id") },
    scope = o.optString("scope").ifEmpty { "chat" },
    target = o.optStringOrNull("target")
        ?: o.optStringOrNull("chat_file")
        ?: o.optStringOrNull("character")
        ?: "",
    character = o.optStringOrNull("character"),
    chatFile = o.optStringOrNull("chat_file"),
    createdAt = o.optString("created_at"),
    sizeBytes = o.optLong("size_bytes", 0L),
    reason = o.optStringOrNull("reason"),
)

fun parseColdBackups(o: JSONObject): List<ColdBackup> {
    val array = o.optJSONArray("backups") ?: return emptyList()
    return (0 until array.length()).mapNotNull { i -> array.optJSONObject(i)?.let(::parseColdBackup) }
}

/** `POST /api/v1/backups/create` body; blank optional fields are omitted. */
data class CreateBackupRequest(
    val scope: String,
    val target: String? = null,
    val character: String? = null,
    val chatFile: String? = null,
    val reason: String? = null,
) {
    fun toJson(): JSONObject = JSONObject().put("scope", scope.trim()).apply {
        target?.trim()?.takeIf { it.isNotEmpty() }?.let { put("target", it) }
        character?.trim()?.takeIf { it.isNotEmpty() }?.let { put("character", it) }
        chatFile?.trim()?.takeIf { it.isNotEmpty() }?.let { put("chat_file", it) }
        reason?.trim()?.takeIf { it.isNotEmpty() }?.let { put("reason", it) }
    }
}

/** `POST /api/v1/backups/restore` body: always snapshot the live chat first. */
fun restoreBackupBody(backupId: String): JSONObject =
    JSONObject().put("backup_id", backupId).put("safety_backup", true)

fun formatBackupSize(bytes: Long): String = when {
    bytes >= 1024L * 1024L -> String.format(Locale.US, "%.1f MB", bytes / (1024.0 * 1024.0))
    bytes >= 1024L -> String.format(Locale.US, "%.1f KB", bytes / 1024.0)
    else -> "$bytes B"
}
