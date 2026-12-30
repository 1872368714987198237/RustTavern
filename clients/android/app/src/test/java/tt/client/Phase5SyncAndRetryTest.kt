package tt.client

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import tt.client.data.Connection
import tt.client.data.RustTavernApiClient
import tt.client.model.CreateBackupRequest
import tt.client.model.RetryNotice
import tt.client.model.formatBackupSize
import tt.client.model.parseColdBackups
import tt.client.model.restoreBackupBody
import tt.client.model.retryRemainingMs
import tt.client.sync.SseMessage
import tt.client.sync.StreamFrame
import tt.client.sync.SyncSlice
import tt.client.sync.parseFrame
import tt.client.sync.parseResourceChanged
import tt.client.sync.syncReconnectDelayMs
import tt.client.sync.syncSlicesFor

class Phase5SyncAndRetryTest {
    @Test
    fun retryScheduledFrameParsesAllFields() {
        val frame = parseFrame(
            """{"type":"retry_scheduled","attempt":2,"max_retries":3,"delay_ms":1500,"reason":"输出为空"}""",
        )
        assertEquals(
            StreamFrame.RetryScheduled(
                attempt = 2,
                maxRetries = 3,
                delayMs = 1500L,
                reason = "输出为空",
            ),
            frame,
        )
        assertEquals(
            StreamFrame.RetryScheduled(0, 0, 0L, ""),
            parseFrame("""{"type":"retry_scheduled"}"""),
        )
    }

    @Test
    fun retryRemainingMsClampsAtZeroAndCountsDown() {
        val notice = RetryNotice(
            attempt = 1,
            maxRetries = 3,
            delayMs = 1500L,
            reason = "API 错误",
            scheduledAtMs = 10_000L,
        )
        assertEquals(1500L, retryRemainingMs(notice, 10_000L))
        assertEquals(500L, retryRemainingMs(notice, 11_000L))
        assertEquals(0L, retryRemainingMs(notice, 12_000L))
    }

    @Test
    fun resourceChangedParsesContractPayload() {
        val message = SseMessage(
            event = "resource_changed",
            data = """{"resource":"characters","action":"updated","target":"Alice","origin_client_id":"android-1","timestamp":"2026-12-26T12:00:00Z","revision":7}""",
        )
        val changed = parseResourceChanged(message)
        assertEquals("characters", changed?.resource)
        assertEquals("updated", changed?.action)
        assertEquals("Alice", changed?.target)
        assertEquals("android-1", changed?.originClientId)
        assertEquals("2026-12-26T12:00:00Z", changed?.timestamp)
        assertEquals(7L, changed?.revision)
    }

    @Test
    fun resourceChangedIgnoresOtherEventsAndMalformedPayloads() {
        assertNull(parseResourceChanged(SseMessage("generation_done", """{"resource":"chats"}""")))
        assertNull(parseResourceChanged(SseMessage("resource_changed", "not json")))
        assertNull(parseResourceChanged(SseMessage("resource_changed", """{"action":"updated"}""")))
        val minimal = parseResourceChanged(SseMessage("resource_changed", """{"resource":"settings"}"""))
        assertEquals("settings", minimal?.resource)
        assertNull(minimal?.originClientId)
        assertNull(minimal?.target)
        assertNull(minimal?.revision)
    }

    @Test
    fun resourceNamesMapToLocalSlicesIncludingPluralForms() {
        assertEquals(setOf(SyncSlice.CHARACTERS), syncSlicesFor("characters"))
        assertEquals(setOf(SyncSlice.CHARACTERS), syncSlicesFor("character"))
        assertEquals(setOf(SyncSlice.CHATS), syncSlicesFor("chats"))
        assertEquals(setOf(SyncSlice.CHAT_MESSAGES), syncSlicesFor("chat_messages"))
        assertEquals(setOf(SyncSlice.SETTINGS), syncSlicesFor("settings"))
        assertEquals(setOf(SyncSlice.CONNECTIONS), syncSlicesFor("connections"))
        assertEquals(setOf(SyncSlice.PRESETS), syncSlicesFor("preset"))
        assertEquals(setOf(SyncSlice.BACKUPS), syncSlicesFor("backups"))
        assertEquals(setOf(SyncSlice.WORLD_INFO), syncSlicesFor("worldinfo"))
        assertTrue(syncSlicesFor("").isEmpty())
    }

    @Test
    fun reconnectBackoffDoublesAndCaps() {
        assertEquals(1_000L, syncReconnectDelayMs(0))
        assertEquals(1_000L, syncReconnectDelayMs(1))
        assertEquals(2_000L, syncReconnectDelayMs(2))
        assertEquals(8_000L, syncReconnectDelayMs(4))
        assertEquals(30_000L, syncReconnectDelayMs(6))
        assertEquals(30_000L, syncReconnectDelayMs(50))
    }

    @Test
    fun coldBackupsParseOptionalFieldsAndFallbackLabels() {
        val list = parseColdBackups(
            JSONObject(
                """
                {
                  "backups": [
                    {
                      "id": "b1",
                      "scope": "chat",
                      "target": "Story.jsonl",
                      "character": "Alice",
                      "chat_file": "Story.jsonl",
                      "created_at": "2026-12-26T12:00:00Z",
                      "size_bytes": 2048,
                      "reason": "manual_android"
                    },
                    {
                      "id": "b2",
                      "scope": "all",
                      "target": null,
                      "character": null,
                      "chat_file": null,
                      "created_at": "2026-12-26T12:05:00Z",
                      "size_bytes": 512
                    }
                  ]
                }
                """.trimIndent(),
            ),
        )
        assertEquals(2, list.size)
        assertEquals("b1", list[0].id)
        assertEquals("Alice", list[0].character)
        assertEquals("Story.jsonl", list[0].chatFile)
        assertEquals("manual_android", list[0].reason)
        assertEquals("Story.jsonl", list[0].label)
        assertNull(list[1].character)
        assertNull(list[1].chatFile)
        assertNull(list[1].reason)
        assertEquals("all", list[1].label)
        assertTrue(parseColdBackups(JSONObject("{}")).isEmpty())
    }

    @Test
    fun backupRequestBodiesMatchFrozenContract() {
        val all = CreateBackupRequest(scope = "all", reason = "manual_android").toJson()
        assertEquals("all", all.getString("scope"))
        assertEquals("manual_android", all.getString("reason"))
        assertFalse(all.has("target"))
        assertFalse(all.has("character"))
        assertFalse(all.has("chat_file"))

        val chat = CreateBackupRequest(
            scope = "chat",
            target = " Story.jsonl ",
            character = "Alice",
            chatFile = "Story.jsonl",
            reason = "manual_android",
        ).toJson()
        assertEquals(5, chat.length())
        assertEquals("Story.jsonl", chat.getString("target"))
        assertEquals("Story.jsonl", chat.getString("chat_file"))

        val restore = restoreBackupBody("b1")
        assertEquals("b1", restore.getString("backup_id"))
        assertTrue(restore.getBoolean("safety_backup"))
    }

    @Test
    fun backupSizesFormatReadably() {
        assertEquals("512 B", formatBackupSize(512))
        assertEquals("2.0 KB", formatBackupSize(2048))
        assertEquals("1.5 MB", formatBackupSize(1_572_864))
    }

    @Test
    fun clientIdIsStablePerProcessAndAttachedByDefault() {
        val first = RustTavernApiClient(Connection("http://127.0.0.1:8000"))
        val second = RustTavernApiClient(Connection("http://127.0.0.1:8000"))
        assertTrue(first.clientId.startsWith("android-"))
        assertEquals(first.clientId, second.clientId)
        assertTrue(first.clientId.removePrefix("android-").matches(Regex("[0-9a-f-]{36}")))
    }
}
