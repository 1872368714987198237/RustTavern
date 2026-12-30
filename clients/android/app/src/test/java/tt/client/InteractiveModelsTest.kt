package tt.client

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import tt.client.model.DiceRollRequest
import tt.client.model.ReactionMode
import tt.client.model.diceRollFromData
import tt.client.model.parseDiceRoll
import tt.client.model.parseDiceRollResponse
import tt.client.model.parseInteractiveState
import tt.client.model.parsePersistedToolRuns

class InteractiveModelsTest {
    @Test
    fun diceRollParsesTermsKeptIndicesAndCriticalFlags() {
        val json = JSONObject(
            """
            {
              "formula": "2d20kh1+3",
              "normalized": "2d20kh1+3",
              "label": "力量检定",
              "secret": false,
              "total": 22,
              "terms": [
                {"kind":"dice","expression":"2d20kh1","negative":false,"rolls":[19,7],"kept_indices":[0],"subtotal":19},
                {"kind":"constant","expression":"3","negative":false,"rolls":[],"kept_indices":[],"subtotal":3}
              ],
              "is_critical_success": false,
              "is_critical_failure": false,
              "dc": 15,
              "target_under": null,
              "success": true,
              "tier": "成功",
              "summary": "力量检定: 2d20kh1+3 = 22"
            }
            """.trimIndent(),
        )
        val roll = parseDiceRoll(json)
        assertEquals("2d20kh1+3", roll.formula)
        assertEquals("力量检定", roll.label)
        assertEquals(22L, roll.total)
        assertEquals(2, roll.terms.size)
        assertEquals(listOf(19L, 7L), roll.terms[0].rolls)
        assertEquals(listOf(0), roll.terms[0].keptIndices)
        assertTrue(roll.isKept(roll.terms[0], 0))
        assertFalse(roll.isKept(roll.terms[0], 1))
        assertEquals("constant", roll.terms[1].kind)
        assertEquals(15L, roll.dc)
        assertNull(roll.targetUnder)
        assertEquals(true, roll.success)
        assertEquals("成功", roll.tier)
    }

    @Test
    fun diceRollResponseParsesNatTwentyAndWidgetEvent() {
        val json = JSONObject(
            """
            {
              "result": {
                "formula": "1d20",
                "normalized": "1d20",
                "secret": false,
                "total": 20,
                "terms": [{"kind":"dice","expression":"1d20","negative":false,"rolls":[20],"kept_indices":[0],"subtotal":20}],
                "is_critical_success": true,
                "is_critical_failure": false,
                "summary": "1d20 = 20"
              },
              "widget_event": {
                "id": "evt-1",
                "source": "dice",
                "event": "dice_rolled",
                "summary": "1d20 = 20",
                "state_patch": null,
                "reaction": null,
                "created_at": "2026-12-26T00:00:00.000Z",
                "consumed": false
              }
            }
            """.trimIndent(),
        )
        val response = parseDiceRollResponse(json)
        assertTrue(response.result.isCriticalSuccess)
        assertNull(response.result.dc)
        assertEquals("evt-1", response.widgetEvent?.id)
        assertEquals("dice_rolled", response.widgetEvent?.event)
        assertFalse(response.widgetEvent?.consumed ?: true)
    }

    @Test
    fun interactiveStateParsesVersionHistoryAndWidgetEvents() {
        val state = parseInteractiveState(
            JSONObject(
                """
                {
                  "state": {"hp": 12, "location": "酒馆"},
                  "version": 3,
                  "reaction_mode": "auto",
                  "history": [
                    {"version": 2, "reason": "damage", "source": "pi_tool", "timestamp": "t", "state": {"hp": 15}}
                  ],
                  "widget_events": [
                    {"id": "e1", "source": "dice", "event": "dice_rolled", "summary": "1d20", "state_patch": null, "reaction": "queue", "created_at": "t", "consumed": false},
                    {"id": "e2", "source": "statusbar", "event": "clicked", "summary": "ok", "state_patch": {"hp": 12}, "reaction": null, "created_at": "t", "consumed": true}
                  ]
                }
                """.trimIndent(),
            ),
        )
        assertEquals(3L, state.version)
        assertEquals(ReactionMode.AUTO, state.reactionMode)
        assertEquals(12, state.state.getInt("hp"))
        assertEquals("酒馆", state.state.getString("location"))
        assertEquals(1, state.history.size)
        assertEquals("damage", state.history[0].reason)
        assertEquals(2, state.widgetEvents.size)
        assertEquals(ReactionMode.QUEUE, state.widgetEvents[0].reaction)
        assertNull(state.widgetEvents[1].reaction)
        assertEquals(1, state.pendingEvents.size)
        assertEquals("e1", state.pendingEvents[0].id)
        val consumed = state.withConsumed(setOf("e1"))
        assertTrue(consumed.pendingEvents.isEmpty())
        // e2 was already consumed in the fixture; marking e1 keeps both flags.
        assertEquals(2, consumed.widgetEvents.count { it.consumed })
    }

    @Test
    fun persistedToolRunsSkipMalformedEntriesAndReadCardKind() {
        val runs = parsePersistedToolRuns(
            JSONArray(
                """
                [
                  {"call_id":"c1","name":"roll_dice","arguments":"{}","ok":true,"content":"15","data":{"formula":"1d20","total":15,"terms":[]},"card_kind":"dice"},
                  {"call_id":"c2","name":"custom_ext_tool","arguments":"{\"x\":1}","ok":false,"content":"boom","data":null,"card_kind":null},
                  {"call_id":"c3","name":"","ok":true}
                ]
                """.trimIndent(),
            ),
        )
        assertEquals(2, runs.size)
        val dice = runs[0]
        assertEquals("roll_dice", dice.name)
        assertFalse(dice.delegated)
        assertEquals("dice", dice.cardKind)
        assertNotNull(diceRollFromData(dice.data))
        assertEquals(15L, diceRollFromData(dice.data)?.total)
        val custom = runs[1]
        assertTrue(custom.delegated)
        assertFalse(custom.ok)
        assertNull(custom.cardKind)
    }

    @Test
    fun diceRollRequestSerializesSnakeCaseOptionalFields() {
        val body = DiceRollRequest(
            formula = "2d6+3",
            label = "伤害",
            dc = 12,
            targetUnder = null,
            character = "Alice",
            chat = "chat.jsonl",
            recordEvent = true,
        ).toJson()
        assertEquals("2d6+3", body.getString("formula"))
        assertEquals("伤害", body.getString("label"))
        assertEquals(12L, body.getLong("dc"))
        assertEquals("Alice", body.getString("character"))
        assertEquals("chat.jsonl", body.getString("chat"))
        assertTrue(body.getBoolean("record_event"))
        assertFalse(body.has("target_under"))
    }
}
