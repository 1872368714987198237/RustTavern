package tt.client

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNotSame
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test
import tt.client.data.ApiException
import tt.client.data.RustTavernApiClient
import tt.client.model.CheckpointRequest
import tt.client.model.Message
import tt.client.model.PromptAssembleRequest
import tt.client.model.ToolRun
import tt.client.model.parseCheckpointResponse
import tt.client.model.parseConflictDetails
import tt.client.model.parsePromptInspectResponse
import tt.client.model.parseWidgetCardsResponse
import tt.client.model.toWireJson
import tt.client.sync.SseMessage
import tt.client.sync.SseParser
import tt.client.sync.SyncSlice
import tt.client.sync.chatTargetMatches
import tt.client.sync.parseResourceChanged
import tt.client.sync.parseResync
import tt.client.sync.syncReconnectDelayMs
import tt.client.sync.syncSlicesFor
import tt.client.ui.cachedMarkdownBlocks
import tt.client.ui.markdownCacheSize

class Phase6AndroidUpgradeTest {
    /* ── #2/#3 target-scoped sync & generation_started ─────────────────── */

    @Test
    fun chatTargetMatchesOnlyTheOpenChat() {
        assertTrue(chatTargetMatches("Alice/Story.jsonl", "Alice", "Story.jsonl"))
        assertTrue(chatTargetMatches(null, "Alice", "Story.jsonl"))
        assertTrue(chatTargetMatches("", "Alice", "Story.jsonl"))
        assertTrue(chatTargetMatches("Story.jsonl", "Alice", "Story.jsonl"))
        assertFalse(chatTargetMatches("Bob/Story.jsonl", "Alice", "Story.jsonl"))
        assertFalse(chatTargetMatches("Alice/Other.jsonl", "Alice", "Story.jsonl"))
    }

    @Test
    fun syncSlicesMapPhase6ResourcesCleanly() {
        assertEquals(setOf(SyncSlice.WORLD_INFO), syncSlicesFor("worldinfo"))
        assertEquals(setOf(SyncSlice.WORLD_INFO), syncSlicesFor("world_info"))
        assertEquals(setOf(SyncSlice.GROUPS), syncSlicesFor("group"))
        assertEquals(setOf(SyncSlice.VARIABLES), syncSlicesFor("variables"))
        assertEquals(setOf(SyncSlice.QUICK_REPLIES), syncSlicesFor("quick_replies"))
        assertEquals(setOf(SyncSlice.EXTENSIONS), syncSlicesFor("extensions"))
        assertTrue(syncSlicesFor("unknown_resource").isEmpty())
    }

    @Test
    fun sseParserCapturesEventIdForResumableSync() {
        val parser = SseParser()
        assertNull(parser.pushLine("id: 42"))
        assertNull(parser.pushLine("event: resource_changed"))
        assertNull(
            parser.pushLine(
                """data: {"resource":"chat","action":"updated","target":"Alice/Story.jsonl","revision":42}""",
            ),
        )
        val message = parser.pushLine("")
        assertNotNull(message)
        assertEquals("42", message?.id)
        assertEquals("resource_changed", message?.event)
        val changed = parseResourceChanged(message!!)
        assertEquals(42L, changed?.revision)
        assertEquals("Alice/Story.jsonl", changed?.target)
    }

    @Test
    fun generationStartedCarriesStreamIdForCrossDeviceFollow() {
        val message = SseMessage(
            event = "resource_changed",
            data = """{"resource":"chat","action":"generation_started","target":"Alice/Story.jsonl","origin_client_id":"pc-1","generation_id":"gen-9","timestamp":"2026-12-26T12:00:00Z","revision":9}""",
            id = "9",
        )
        val changed = parseResourceChanged(message)
        assertEquals("chat", changed?.resource)
        assertEquals("generation_started", changed?.action)
        assertEquals("gen-9", changed?.generationId)
        assertEquals("pc-1", changed?.originClientId)
        assertEquals(9L, changed?.revision)
        assertTrue(chatTargetMatches(changed?.target, "Alice", "Story.jsonl"))
        assertFalse(chatTargetMatches(changed?.target, "Bob", "Story.jsonl"))
    }

    @Test
    fun resyncNoticeParsesReasonAndRevision() {
        val resync = parseResync(
            SseMessage("resync", """{"reason":"history_gap","current_revision":50}"""),
        )
        assertEquals("history_gap", resync?.reason)
        assertEquals(50L, resync?.currentRevision)
        assertNull(resync?.skipped)
        assertNull(parseResync(SseMessage("resource_changed", """{"reason":"history_gap"}""")))
        val lagged = parseResync(SseMessage("resync", """{"reason":"lagged","skipped":3}"""))
        assertEquals("lagged", lagged?.reason)
        assertEquals(3, lagged?.skipped)
    }

    @Test
    fun reconnectBackoffAddsBoundedJitter() {
        assertEquals(1_000L, syncReconnectDelayMs(1, 0.0))
        assertEquals(1_250L, syncReconnectDelayMs(1, 1.0))
        assertEquals(4_500L, syncReconnectDelayMs(3, 0.5))
        assertEquals(30_000L, syncReconnectDelayMs(50, 0.0))
        assertEquals(37_500L, syncReconnectDelayMs(50, 1.0))
        val jittered = syncReconnectDelayMs(2, Math.random())
        assertTrue(jittered in 2_000L..2_500L)
    }

    /* ── #1 optimistic lock, 409 conflict & pagination ─────────────────── */

    @Test
    fun conflictDetailsParseLatestMessagesAndMetadata() {
        val details = parseConflictDetails(
            JSONObject(
                """
                {
                  "current_hash": "abc123",
                  "latest_metadata": {"extensions": {"rusttavern": {"interactive": {"version": 2}}}},
                  "latest_messages": [
                    {
                      "name": "Alice",
                      "is_user": false,
                      "is_system": false,
                      "mes": "最新回复",
                      "message_id": "m-1",
                      "extra": {
                        "model": "gpt-x",
                        "reasoning": "想一下",
                        "tool_runs": [
                          {"call_id":"c1","name":"roll_dice","arguments":"{}","ok":true,"content":"12","data":{"formula":"1d20","total":12,"terms":[]},"card_kind":"dice"}
                        ]
                      }
                    },
                    {"name": "Bob", "is_user": true, "is_system": false, "mes": "你好", "message_id": "m-2"}
                  ]
                }
                """.trimIndent(),
            ),
        )
        assertEquals("abc123", details.currentHash)
        assertEquals(2, details.latestMessages.size)
        val first = details.latestMessages[0]
        assertEquals("m-1", first.messageId)
        assertEquals("最新回复", first.mes)
        assertEquals("gpt-x", first.model)
        assertEquals("想一下", first.reasoning)
        assertEquals(1, first.toolRuns.size)
        assertEquals("roll_dice", first.toolRuns[0].name)
        assertEquals(true, first.toolRuns[0].ok)
        assertTrue(details.latestMessages[1].isUser)
        assertEquals("m-2", details.latestMessages[1].messageId)
        assertEquals(2, details.latestMetadata?.getJSONObject("extensions")?.getJSONObject("rusttavern")?.getJSONObject("interactive")?.getInt("version"))
    }

    @Test
    fun apiExceptionCarriesConflictStatusAndDetails() {
        val error = ApiException(
            code = "conflict",
            message = "Chat was modified on another device",
            status = 409,
            details = JSONObject("""{"current_hash":"h2","latest_messages":[],"latest_metadata":null}"""),
        )
        assertEquals(409, error.status)
        assertEquals("conflict", error.code)
        assertEquals("h2", error.details?.getString("current_hash"))
    }

    @Test
    fun readChatParsesHashPaginationAndMessageId() {
        val chat = RustTavernApiClient.readChat(
            JSONObject(
                """
                {
                  "file_name": "Story.jsonl",
                  "character_name": "Alice",
                  "user_name": "Bob",
                  "chat_hash": "hash-full",
                  "total_messages": 120,
                  "offset": 40,
                  "has_more": true,
                  "messages": [
                    {"name":"Alice","is_user":false,"is_system":false,"mes":"hi","message_id":"m-40"}
                  ]
                }
                """.trimIndent(),
            ),
        )
        assertEquals("Story.jsonl", chat.fileName)
        assertEquals("hash-full", chat.chatHash)
        assertEquals(120, chat.totalMessages)
        assertEquals(40, chat.offset)
        assertTrue(chat.hasMore)
        assertEquals(1, chat.messages.size)
        assertEquals("m-40", chat.messages[0].messageId)
    }

    @Test
    fun messageWireJsonPreservesIdModelReasoningAndToolRuns() {
        val wire = Message(
            name = "Alice",
            isUser = false,
            isSystem = false,
            mes = "hi",
            messageId = "m-1",
            model = "gpt-x",
            reasoning = "r",
            toolRuns = listOf(ToolRun("c1", "roll_dice", "{}", true, "12", null, "dice")),
        ).toWireJson()
        assertEquals("m-1", wire.getString("message_id"))
        assertFalse(wire.getBoolean("is_user"))
        val extra = wire.getJSONObject("extra")
        assertEquals("gpt-x", extra.getString("model"))
        assertEquals("r", extra.getString("reasoning"))
        val run = extra.getJSONArray("tool_runs").getJSONObject(0)
        assertEquals("roll_dice", run.getString("name"))
        assertEquals("dice", run.getString("card_kind"))
    }

    /* ── #4 native widget cards ────────────────────────────────────────── */

    @Test
    fun widgetCardsResponseParsesBadgesRowsAndActions() {
        val response = parseWidgetCardsResponse(
            JSONObject(
                """
                {
                  "version": 4,
                  "pending_event_count": 2,
                  "cards": [
                    {
                      "id": "card-trpg",
                      "kind": "stats",
                      "title": "冒险者状态",
                      "subtitle": "TRPG 实时面板",
                      "version": 4,
                      "badges": [
                        {"label": "HP", "value": "12/15", "tone": "danger"},
                        {"label": "Gold", "value": "30", "tone": "warning"}
                      ],
                      "rows": [
                        {"key": "location", "value": "酒馆"},
                        {"key": "hp", "value": "12", "tone": "danger"}
                      ],
                      "actions": [
                        {
                          "id": "drink",
                          "label": "喝一杯",
                          "event_type": "interactive_event",
                          "summary": "在酒馆喝一杯",
                          "payload": {"source": "native_cards", "event": "drink", "summary": "在酒馆喝一杯"},
                          "tone": "accent"
                        },
                        {
                          "id": "roll-d20",
                          "label": "掷 d20",
                          "event_type": "dice_roll",
                          "summary": "敏捷检定",
                          "payload": {"formula": "1d20", "label": "敏捷检定"},
                          "tone": "neutral"
                        }
                      ]
                    }
                  ]
                }
                """.trimIndent(),
            ),
        )
        assertEquals(4L, response.version)
        assertEquals(2, response.pendingEventCount)
        assertEquals(1, response.cards.size)
        val card = response.cards[0]
        assertEquals("card-trpg", card.id)
        assertEquals("stats", card.kind)
        assertEquals("冒险者状态", card.title)
        assertEquals("TRPG 实时面板", card.subtitle)
        assertEquals(4L, card.version)
        assertEquals(2, card.badges.size)
        assertEquals("HP", card.badges[0].label)
        assertEquals("12/15", card.badges[0].value)
        assertEquals("danger", card.badges[0].tone)
        assertEquals(2, card.rows.size)
        assertEquals("location", card.rows[0].key)
        assertNull(card.rows[0].tone)
        assertEquals("danger", card.rows[1].tone)
        assertEquals(2, card.actions.size)
        val eventAction = card.actions[0]
        assertEquals("interactive_event", eventAction.eventType)
        assertEquals("drink", eventAction.payload.getString("event"))
        assertEquals("native_cards", eventAction.payload.getString("source"))
        val diceAction = card.actions[1]
        assertEquals("dice_roll", diceAction.eventType)
        assertEquals("1d20", diceAction.payload.getString("formula"))
        assertTrue(parseWidgetCardsResponse(JSONObject("{}")).cards.isEmpty())
    }

    /* ── #3/#7 checkpoint branching ────────────────────────────────────── */

    @Test
    fun checkpointRequestAndResponseMatchContract() {
        val body = CheckpointRequest(
            character = "Alice",
            chatFile = "Story.jsonl",
            keepUntilIndex = 3,
            saveBranch = true,
            branchLabel = "before-edit",
        ).toJson()
        assertEquals("Alice", body.getString("character"))
        assertEquals("Story.jsonl", body.getString("chat_file"))
        assertEquals(3, body.getInt("keep_until_index"))
        assertTrue(body.getBoolean("save_branch"))
        assertEquals("before-edit", body.getString("branch_label"))

        val blankLabel = CheckpointRequest("Alice", "Story.jsonl", 0, branchLabel = "  ").toJson()
        assertFalse(blankLabel.has("branch_label"))

        val response = parseCheckpointResponse(
            JSONObject(
                """
                {
                  "restored": true,
                  "character": "Alice",
                  "chat_file": "Story.jsonl",
                  "remaining_messages": 4,
                  "chat_hash": "newhash",
                  "branch_file": "Story#branch-20261226-120000-before-edit.jsonl"
                }
                """.trimIndent(),
            ),
        )
        assertTrue(response.restored)
        assertEquals("Alice", response.character)
        assertEquals("Story.jsonl", response.chatFile)
        assertEquals(4, response.remainingMessages)
        assertEquals("newhash", response.chatHash)
        assertEquals("Story#branch-20261226-120000-before-edit.jsonl", response.branchFile)

        val noBranch = parseCheckpointResponse(
            JSONObject(
                """{"restored":true,"character":"Alice","chat_file":"Story.jsonl","remaining_messages":2,"chat_hash":"h"}""",
            ),
        )
        assertNull(noBranch.branchFile)
    }

    /* ── #5 prompt & payload inspector ─────────────────────────────────── */

    @Test
    fun promptInspectResponseParsesAllFiveTabs() {
        val response = parsePromptInspectResponse(
            JSONObject(
                """
                {
                  "messages": [
                    {"role": "system", "content": "你是 Alice", "name": "Alice", "source": "main"},
                    {"role": "user", "content": "你好"}
                  ],
                  "total_tokens": 321,
                  "max_context": 8192,
                  "preset_entries": [
                    {"identifier":"main","name":"Main Prompt","role":"system","enabled":true,"activated":true,"skip_reason":null,"injection_position":0,"injection_depth":4,"token_count":50,"content_preview":"你是 {{char}}"}
                  ],
                  "world_info_entries": [
                    {"uid":7,"comment":"酒馆","keys":["酒馆","tavern"],"activated":true,"skip_reason":null,"position":"before_char","depth":4,"token_count":30,"content_preview":"酒馆里的传闻…"}
                  ],
                  "macro_effects": [
                    {"macro_name":"{{user}}","raw":"{{user}}","resolved":"Bob","changed":true}
                  ],
                  "regex_effects": [
                    {"script_name":"清理空格","placement":"ai_output","matched":true,"before_preview":"a  b","after_preview":"a b"}
                  ],
                  "wire_payload_preview": {
                    "model": "gpt-x",
                    "messages": [{"role": "system", "content": "你是 Alice"}]
                  }
                }
                """.trimIndent(),
            ),
        )
        assertEquals(2, response.messages.size)
        assertEquals("system", response.messages[0].role)
        assertEquals("你是 Alice", response.messages[0].content)
        assertEquals("Alice", response.messages[0].name)
        assertEquals("main", response.messages[0].source)
        assertNull(response.messages[1].name)
        assertEquals(321, response.totalTokens)
        assertEquals(8192, response.maxContext)

        assertEquals(1, response.presetEntries.size)
        val preset = response.presetEntries[0]
        assertEquals("main", preset.identifier)
        assertEquals("Main Prompt", preset.name)
        assertTrue(preset.enabled)
        assertTrue(preset.activated)
        assertNull(preset.skipReason)
        assertEquals(4, preset.injectionDepth)
        assertEquals(50, preset.tokenCount)
        assertEquals("你是 {{char}}", preset.contentPreview)

        assertEquals(1, response.worldInfoEntries.size)
        val worldInfo = response.worldInfoEntries[0]
        assertEquals(7L, worldInfo.uid)
        assertEquals("酒馆", worldInfo.comment)
        assertEquals(listOf("酒馆", "tavern"), worldInfo.keys)
        assertTrue(worldInfo.activated)
        assertEquals("before_char", worldInfo.position)
        assertEquals(4, worldInfo.depth)
        assertEquals(30, worldInfo.tokenCount)

        assertEquals(1, response.macroEffects.size)
        assertEquals("{{user}}", response.macroEffects[0].macroName)
        assertEquals("Bob", response.macroEffects[0].resolved)
        assertTrue(response.macroEffects[0].changed)

        assertEquals(1, response.regexEffects.size)
        assertEquals("清理空格", response.regexEffects[0].scriptName)
        assertEquals("ai_output", response.regexEffects[0].placement)
        assertTrue(response.regexEffects[0].matched)
        assertEquals("a b", response.regexEffects[0].afterPreview)

        val wire = response.wirePayloadText()
        assertTrue(wire.contains("gpt-x"))
        assertTrue(wire.contains("你是 Alice"))
        assertTrue(response.wirePayloadPreview is JSONObject)
    }

    @Test
    fun promptAssembleRequestSerializesScope() {
        val body = PromptAssembleRequest(character = "Alice", chat = "Story.jsonl").toJson()
        assertEquals("Alice", body.getString("character"))
        assertEquals("Story.jsonl", body.getString("chat"))
        assertEquals("normal", body.getString("generation_type"))
        assertFalse(body.has("preset"))
    }

    /* ── #6 Markdown parse cache ───────────────────────────────────────── */

    @Test
    fun markdownBlocksAreCachedAndLruIsBounded() {
        val first = cachedMarkdownBlocks("lru-key-0", "# 标题\n正文")
        val same = cachedMarkdownBlocks("lru-key-0", "# 标题\n正文")
        assertSame(first, same)
        val edited = cachedMarkdownBlocks("lru-key-0", "# 新标题")
        assertNotSame(first, edited)
        assertTrue(edited.isNotEmpty())

        for (i in 1..90) {
            cachedMarkdownBlocks("lru-key-$i", "段落 $i")
        }
        assertTrue(markdownCacheSize() <= 64)
        val evicted = cachedMarkdownBlocks("lru-key-0", "# 标题\n正文")
        assertNotSame(first, evicted)
    }
}
