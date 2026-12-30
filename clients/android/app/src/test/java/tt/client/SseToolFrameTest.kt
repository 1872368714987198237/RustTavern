package tt.client

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import tt.client.sync.StreamFrame
import tt.client.sync.parseFrame

class SseToolFrameTest {
    @Test
    fun toolCallRequestDecodesFieldsAndDefaults() {
        val frame = parseFrame(
            """{"type":"tool_call_request","call_id":"call_1","name":"roll_dice","arguments":"{\"formula\":\"1d20\"}","delegated":true}""",
        )
        assertEquals(
            StreamFrame.ToolCallRequest(
                callId = "call_1",
                name = "roll_dice",
                arguments = """{"formula":"1d20"}""",
                delegated = true,
            ),
            frame,
        )
        assertEquals(
            StreamFrame.ToolCallRequest("", "", "", false),
            parseFrame("""{"type":"tool_call_request"}"""),
        )
    }

    @Test
    fun toolResultDecodesCardDataAndOptionalCardKind() {
        val frame = parseFrame(
            """{"type":"tool_result","call_id":"call_1","name":"roll_dice","ok":true,"content":"15","data":{"total":15,"terms":[]},"card_kind":"dice"}""",
        )
        assertTrue(frame is StreamFrame.ToolResult)
        val result = frame as StreamFrame.ToolResult
        assertEquals("call_1", result.callId)
        assertEquals("roll_dice", result.name)
        assertTrue(result.ok)
        assertEquals("15", result.content)
        assertEquals("dice", result.cardKind)
        assertEquals(15, (result.data as JSONObject).getInt("total"))

        val withoutKind = parseFrame(
            """{"type":"tool_result","call_id":"c2","name":"calc","ok":false,"content":"bad","data":null}""",
        ) as StreamFrame.ToolResult
        assertFalse(withoutKind.ok)
        assertNull(withoutKind.cardKind)
        assertNull(withoutKind.data)
    }

    @Test
    fun toolResultKeepsArrayDataForRecall() {
        val result = parseFrame(
            """{"type":"tool_result","call_id":"c3","name":"recall_chat","ok":true,"content":"hit","data":[{"index":2,"author":"A","excerpt":"x"}],"card_kind":"recall"}""",
        ) as StreamFrame.ToolResult
        val data = result.data as JSONArray
        assertEquals(1, data.length())
        assertEquals(2, data.getJSONObject(0).getInt("index"))
        assertEquals("recall", result.cardKind)
    }
}
