package tt.client

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import tt.client.model.QuickSwitchRequest
import tt.client.model.ReactionMode
import tt.client.model.StatePatchRequest
import tt.client.model.parseConnectionsOverview
import tt.client.model.parseReasoningEffort

class QuickSwitchTest {
    @Test
    fun quickSwitchPayloadOmitsNullsAndUsesSnakeCase() {
        val body = QuickSwitchRequest(
            profileId = "profile-1",
            model = " gpt-5 ",
            preset = "Story",
            reasoningEffort = "high",
            showThoughts = true,
        ).toJson()
        assertEquals("profile-1", body.getString("profile_id"))
        assertEquals("gpt-5", body.getString("model"))
        assertEquals("Story", body.getString("preset"))
        assertEquals("high", body.getString("reasoning_effort"))
        assertTrue(body.getBoolean("show_thoughts"))
        assertEquals(5, body.length())
    }

    @Test
    fun quickSwitchPayloadOnlyCarriesRequestedFields() {
        val profileOnly = QuickSwitchRequest(profileId = "p1").toJson()
        assertEquals("p1", profileOnly.getString("profile_id"))
        assertEquals(1, profileOnly.length())
        assertFalse(profileOnly.has("model"))
        assertFalse(profileOnly.has("preset"))
        assertFalse(profileOnly.has("reasoning_effort"))
        assertFalse(profileOnly.has("show_thoughts"))

        val thoughtsOff = QuickSwitchRequest(showThoughts = false).toJson()
        assertTrue(thoughtsOff.has("show_thoughts"))
        assertFalse(thoughtsOff.getBoolean("show_thoughts"))
        assertEquals(1, thoughtsOff.length())

        val blank = QuickSwitchRequest(model = "   ", preset = "").toJson()
        assertEquals(0, blank.length())
    }

    @Test
    fun statePatchSerializesReactionModeAndOmitsMissingPatch() {
        val body = StatePatchRequest(
            character = "Alice",
            chat = "chat.jsonl",
            reactionMode = ReactionMode.AUTO,
            reason = "reaction_mode",
            source = "android_panel",
        ).toJson()
        assertEquals("Alice", body.getString("character"))
        assertEquals("chat.jsonl", body.getString("chat"))
        assertEquals("auto", body.getString("reaction_mode"))
        assertEquals("reaction_mode", body.getString("reason"))
        assertEquals("android_panel", body.getString("source"))
        assertFalse(body.has("patch"))
    }

    @Test
    fun quickSwitchParsesConnectionsOverviewAndReasoningEffort() {
        val overview = parseConnectionsOverview(
            JSONObject(
                """
                {
                  "active_profile_id": "p1",
                  "active": {
                    "source": "custom",
                    "format": "openai_compat",
                    "url": "https://example.test/v1",
                    "reverse_proxy": "",
                    "model": "gpt-5",
                    "secret_id": "s1",
                    "preset": "Story",
                    "reasoning_effort": "HIGH",
                    "show_thoughts": true
                  },
                  "profiles": [
                    {
                      "id": "p1",
                      "name": "主连接",
                      "format": "openai_compat",
                      "url": "https://example.test/v1",
                      "model": "gpt-5",
                      "reverse_proxy": null,
                      "secret_id": "s1",
                      "reasoning_effort": "high",
                      "show_thoughts": true,
                      "models_cache": ["gpt-5", "gpt-5-mini"]
                    }
                  ],
                  "secrets": []
                }
                """.trimIndent(),
            ),
        )
        assertEquals("p1", overview.activeProfileId)
        assertEquals("gpt-5", overview.active.model)
        assertEquals("Story", overview.active.preset)
        assertEquals(1, overview.profiles.size)
        assertEquals(listOf("gpt-5", "gpt-5-mini"), overview.profiles[0].modelsCache)
        assertEquals("high", parseReasoningEffort(overview.active.reasoningEffort))
        assertEquals("auto", parseReasoningEffort(null))
        assertEquals("auto", parseReasoningEffort("turbo"))
        assertNull(overview.profiles[0].reverseProxy)
    }
}
