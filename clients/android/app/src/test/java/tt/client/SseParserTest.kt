package tt.client

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import tt.client.sync.SseMessage
import tt.client.sync.SseParser
import tt.client.sync.StreamFrame
import tt.client.sync.parseFrame
import tt.client.ui.Block
import tt.client.ui.parseMarkdown

class SseParserTest {
    private fun parse(vararg lines: String): List<SseMessage> {
        val parser = SseParser()
        val out = mutableListOf<SseMessage>()
        lines.forEach { parser.pushLine(it)?.let(out::add) }
        parser.finish()?.let(out::add)
        return out
    }

    @Test
    fun framesSplitOnBlankLines() {
        val frames = parse(
            """data: {"type":"started","generation_id":"a"}""",
            "",
            ": keepalive",
            """data: {"type":"delta","text":"你"}""",
            "",
        )
        assertEquals(2, frames.size)
        assertNull(frames[0].event)
        assertEquals("""{"type":"delta","text":"你"}""", frames[1].data)
    }

    @Test
    fun dataLinesJoinAndTornTailIsFlushed() {
        val frames = parse("event: note", "data: one", "data: two")
        assertEquals(1, frames.size)
        assertEquals("note", frames[0].event)
        assertEquals("one\ntwo", frames[0].data)
    }

    @Test
    fun commentOnlyTrafficYieldsNothing() {
        assertEquals(0, parse(": ping", "", "").size)
    }
}

class StreamFrameTest {
    @Test
    fun deltaReadsReasoningAndDoneReadsItsIndex() {
        assertEquals(StreamFrame.Delta("", "嗯"), parseFrame("""{"type":"delta","reasoning":"嗯"}"""))
        assertEquals(StreamFrame.Done("hi", 4), parseFrame("""{"type":"done","text":"hi","message_index":4,"persisted":true}"""))
        assertNull(StreamFrame.Done("", null).messageIndex)
        assertNull(parseFrame("""{"type":"usage"}"""))
        assertNull(parseFrame("not json"))
    }
}

class MarkdownTest {
    @Test
    fun blocksSplit() {
        val blocks = parseMarkdown("# 标题\n\n段落 **粗**\n第二行\n\n```rust\nfn main() {}\n```\n\n> 引用\n- 一\n- 二")
        assertEquals(5, blocks.size)
        assertEquals(Block.Heading(1, "标题"), blocks[0])
        assertEquals(Block.Paragraph("段落 **粗**\n第二行"), blocks[1])
        assertEquals(Block.Code("rust", "fn main() {}"), blocks[2])
        assertEquals(Block.Quote("引用"), blocks[3])
        assertEquals(Block.ListBlock(listOf("一", "二")), blocks[4])
    }
}
