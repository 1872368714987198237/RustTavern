package tt.client.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import tt.client.vm.ChatViewModel
import tt.client.vm.createAssistantTopic

/**
 * Cherry Studio style: the character library on the left, the selected
 * character's chats on the right (a drawer on phones).
 */
@Composable
fun CharactersScreen(vm: ChatViewModel, onBack: () -> Unit) {
    var filter by remember { mutableStateOf("") }
    Column(Modifier.fillMaxSize().background(Panel).statusBarsPadding()) {
        Row(Modifier.fillMaxWidth().padding(8.dp), verticalAlignment = Alignment.CenterVertically) {
            IconButton(onClick = onBack) {
                Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = "返回")
            }
            Text(
                "角色与聊天",
                fontWeight = FontWeight.Bold,
                color = TextMain,
                fontSize = 17.sp,
                modifier = Modifier.weight(1f),
            )
            Row(
                Modifier
                    .clip(RoundedCornerShape(14.dp))
                    .background(if (vm.assistantCreating) Hover else AccentSoft)
                    .clickable(enabled = !vm.assistantCreating) {
                        vm.createAssistantTopic { onBack() }
                    }
                    .padding(horizontal = 10.dp, vertical = 6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    if (vm.assistantCreating) "创建中…" else "+ 纯助手话题",
                    color = if (vm.assistantCreating) Muted else Accent,
                    fontSize = 12.sp,
                    fontWeight = FontWeight.Bold,
                )
            }
        }
        vm.error?.let { message ->
            Row(
                Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 12.dp, vertical = 4.dp)
                    .clip(RoundedCornerShape(10.dp))
                    .background(ErrorRed.copy(alpha = 0.15f))
                    .padding(horizontal = 10.dp, vertical = 6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    message,
                    color = ErrorRed,
                    fontSize = 12.sp,
                    modifier = Modifier.weight(1f),
                )
                Text(
                    "×",
                    color = ErrorRed,
                    modifier = Modifier.clickable { vm.dismissError() }.padding(horizontal = 6.dp),
                )
            }
        }
        BasicTextField(
            value = filter,
            onValueChange = { filter = it },
            singleLine = true,
            textStyle = TextStyle(color = TextMain, fontSize = 15.sp),
            cursorBrush = SolidColor(Accent),
            decorationBox = { inner ->
                if (filter.isEmpty()) Text("搜索角色", color = Muted, fontSize = 15.sp)
                inner()
            },
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 12.dp)
                .clip(RoundedCornerShape(10.dp))
                .background(Bg)
                .padding(horizontal = 12.dp, vertical = 10.dp),
        )
        Spacer(Modifier.height(8.dp))
        LazyColumn(Modifier.weight(1f)) {
            items(vm.characters.filter { it.name.contains(filter, ignoreCase = true) }, key = { it.name }) { character ->
                val selected = character.name == vm.selected?.name
                Column(
                    Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 8.dp, vertical = 2.dp)
                        .clip(RoundedCornerShape(8.dp))
                        .background(if (selected) Hover else Panel)
                        .clickable { vm.select(character) }
                        .padding(horizontal = 10.dp, vertical = 8.dp),
                ) {
                    Text(character.name, color = if (selected) Accent else TextMain, fontSize = 15.sp)
                    if (selected) {
                        Spacer(Modifier.height(4.dp))
                        vm.chats.forEach { chat ->
                            Row(
                                Modifier
                                    .fillMaxWidth()
                                    .clip(RoundedCornerShape(8.dp))
                                    .background(if (vm.chat?.fileName == chat.fileName) Hover else Panel)
                                    .clickable { vm.open(chat.fileName) }
                                    .padding(horizontal = 6.dp, vertical = 6.dp),
                            ) {
                                Text(
                                    chat.fileName.removeSuffix(".jsonl"),
                                    fontSize = 13.sp,
                                    color = if (vm.chat?.fileName == chat.fileName) Accent else TextMain,
                                )
                                Spacer(Modifier.width(8.dp))
                                Text("${chat.messageCount} 条", fontSize = 12.sp, color = Muted)
                            }
                        }
                    }
                }
            }
        }
    }
}
