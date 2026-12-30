package tt.client.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/**
 * Blocks of a chat text. The server owns regex rules and HTML
 * (`POST /api/v1/render`); this lays the text out natively.
 */
sealed interface Block {
    data class Heading(val level: Int, val text: String) : Block
    data class Paragraph(val text: String) : Block
    data class Code(val lang: String, val code: String) : Block
    data class Quote(val text: String) : Block
    data class ListBlock(val items: List<String>) : Block
    data class Table(val rows: List<List<String>>) : Block
}

internal fun parseMarkdown(text: String): List<Block> {
    val lines = text.lines()
    val blocks = mutableListOf<Block>()
    var i = 0
    fun rule(line: String) = line.trim().let { t -> t.length >= 3 && t.all { it in "-*_" } }
    fun item(line: String) = line.trimStart().let { t ->
        t.startsWith("- ") || t.startsWith("* ") || t.startsWith("+ ") || Regex("^\\d+\\. ").containsMatchIn(t)
    }
    fun strip(line: String) = line.trimStart().let { t -> t.substringAfter(' ') }
    fun cells(line: String) = line.trim().trim('|').split('|').map(String::trim)
    while (i < lines.size) {
        val line = lines[i]
        val t = line.trimStart()
        when {
            t.startsWith("```") -> {
                val lang = t.removePrefix("```").trim()
                val code = mutableListOf<String>()
                i++
                while (i < lines.size && !lines[i].trimStart().startsWith("```")) { code += lines[i]; i++ }
                i++
                blocks += Block.Code(lang, code.joinToString("\n"))
            }
            t.startsWith("#") -> {
                val level = t.takeWhile { it == '#' }.length
                val body = t.drop(level).trim()
                if (level in 1..6 && body.isNotEmpty()) blocks += Block.Heading(level, body) else blocks += Block.Paragraph(line)
                i++
            }
            rule(line) -> i++
            t.startsWith(">") -> {
                val quote = mutableListOf<String>()
                while (i < lines.size && lines[i].trimStart().startsWith(">")) { quote += lines[i].trimStart().drop(1).trim(); i++ }
                blocks += Block.Quote(quote.joinToString("\n"))
            }
            item(line) -> {
                val items = mutableListOf<String>()
                while (i < lines.size && item(lines[i])) { items += strip(lines[i]); i++ }
                blocks += Block.ListBlock(items)
            }
            line.contains('|') && i + 1 < lines.size && cells(lines[i + 1]).all { c -> c.isNotEmpty() && c.all { it in "-:" } } -> {
                val rows = mutableListOf(cells(line))
                i += 2
                while (i < lines.size && lines[i].contains('|')) { rows += cells(lines[i]); i++ }
                blocks += Block.Table(rows)
            }
            t.isEmpty() -> i++
            else -> {
                val para = mutableListOf<String>()
                while (i < lines.size && lines[i].trim().isNotEmpty() && !item(lines[i]) &&
                    !lines[i].trimStart().startsWith("```") && !lines[i].trimStart().startsWith('#') && !lines[i].trimStart().startsWith('>')
                ) { para += lines[i].trimEnd(); i++ }
                blocks += Block.Paragraph(para.joinToString("\n"))
            }
        }
    }
    return blocks
}

/** `**bold**`, `*italic*`, `` `code` ``, `~~strike~~`, `$math$` (its source, see the plan). */
internal fun inline(text: String, base: SpanStyle): AnnotatedString = buildAnnotatedString {
    var i = 0
    var start = 0
    var bold = false
    var italic = false
    var code = false
    var strike = false
    var math = false
    fun flush(end: Int) {
        if (start >= end) return
        val style = SpanStyle(
            fontWeight = if (bold) FontWeight.Bold else base.fontWeight,
            fontStyle = if (italic || math) FontStyle.Italic else base.fontStyle,
            fontFamily = if (code) FontFamily.Monospace else base.fontFamily,
            background = if (code) Color(0xFF0B0D12) else base.background,
            color = if (math) Color(0xFF8FD3B6) else base.color,
            textDecoration = if (strike) TextDecoration.LineThrough else base.textDecoration,
        )
        withStyle(style) { append(text.substring(start, end)) }
    }
    while (i < text.length) {
        val two = text.startsWith("**", i) || text.startsWith("~~", i)
        val one = text[i] == '*' || text[i] == '`' || text[i] == '$'
        if (two || one) {
            flush(i)
            when {
                text.startsWith("**", i) -> bold = !bold
                text.startsWith("~~", i) -> strike = !strike
                text[i] == '*' -> italic = !italic
                text[i] == '`' -> code = !code
                text[i] == '$' -> math = !math
            }
            i += if (two) 2 else 1
            start = i
        } else i++
    }
    flush(text.length)
}

private const val MARKDOWN_CACHE_LIMIT = 64

private data class MarkdownCacheKey(val messageId: String?, val text: String)

private val markdownBlockCache = object : LinkedHashMap<MarkdownCacheKey, List<Block>>(16, 0.75f, true) {
    override fun removeEldestEntry(eldest: MutableMap.MutableEntry<MarkdownCacheKey, List<Block>>?): Boolean =
        size > MARKDOWN_CACHE_LIMIT
}

/** Bounded LRU cache of parsed Markdown blocks keyed by message id and exact text. */
internal fun cachedMarkdownBlocks(messageId: String?, text: String): List<Block> {
    val key = MarkdownCacheKey(messageId, text)
    synchronized(markdownBlockCache) {
        markdownBlockCache[key]?.let { return it }
    }
    val parsed = parseMarkdown(text)
    synchronized(markdownBlockCache) {
        markdownBlockCache[key] = parsed
    }
    return parsed
}

internal fun markdownCacheSize(): Int = synchronized(markdownBlockCache) { markdownBlockCache.size }

@Composable
fun MarkdownText(text: String, modifier: Modifier = Modifier, messageId: String? = null) {
    val blocks = remember(messageId, text) { cachedMarkdownBlocks(messageId, text) }
    val base = SpanStyle(color = TextMain, fontSize = 15.sp)
    Column(modifier) {
        blocks.forEachIndexed { n, block ->
            when (block) {
                is Block.Heading -> Text(
                    inline(block.text, base.copy(fontSize = (15 * when (block.level) { 1 -> 1.5; 2 -> 1.3; else -> 1.15 }).sp, fontWeight = FontWeight.Bold)),
                    modifier = Modifier.padding(vertical = 4.dp),
                )
                is Block.Paragraph -> Text(inline(block.text, base))
                is Block.Quote -> Row(
                    Modifier
                        .padding(vertical = 2.dp)
                        .clip(RoundedCornerShape(6.dp))
                        .background(Color(0xFF181D2B)),
                ) {
                    Box(Modifier.width(2.dp).heightIn(min = 20.dp).background(Accent))
                    Text(inline(block.text, base), Modifier.padding(horizontal = 10.dp, vertical = 8.dp))
                }
                is Block.ListBlock -> block.items.forEach { item ->
                    Row {
                        Text("•", color = Accent)
                        Text(inline(item, base), Modifier.padding(start = 6.dp))
                    }
                }
                is Block.Code -> Column(
                    Modifier
                        .padding(vertical = 4.dp)
                        .clip(RoundedCornerShape(10.dp))
                        .background(Color(0xFF0B0D12))
                        .padding(8.dp),
                ) {
                    Text(block.lang, fontSize = 12.sp, color = Muted, fontFamily = FontFamily.Monospace)
                    Text(
                        block.code,
                        fontSize = 13.sp,
                        color = Color(0xFFD6DAE4),
                        fontFamily = FontFamily.Monospace,
                        modifier = Modifier.horizontalScroll(rememberScrollState()),
                    )
                }
                is Block.Table -> block.rows.forEach { row ->
                    Row(Modifier.fillMaxWidth().padding(vertical = 2.dp).background(if (n % 2 == 0) Hover else Color.Transparent)) {
                        row.forEach { Text(inline(it, base.copy(fontSize = 12.sp)), Modifier.weight(1f).padding(horizontal = 6.dp)) }
                    }
                }
            }
        }
    }
}

