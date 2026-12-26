package tt.client

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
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
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.json.JSONObject

/** Tavo-style drawer: the server connection, then the settings document. */
@Composable
fun SettingsScreen(vm: ChatViewModel, onBack: () -> Unit) {
    var baseUrl by remember { mutableStateOf(vm.connection.baseUrl) }
    var username by remember { mutableStateOf(vm.connection.username) }
    var password by remember { mutableStateOf(vm.connection.password) }
    var showThoughts by remember { mutableStateOf(false) }
    var patch by remember { mutableStateOf("{\n  \"oai_settings\": {}\n}") }

    Column(
        Modifier
            .fillMaxSize()
            .background(Panel)
            .statusBarsPadding()
            .verticalScroll(rememberScrollState()),
    ) {
        Row(Modifier.fillMaxWidth().padding(8.dp), verticalAlignment = Alignment.CenterVertically) {
            IconButton(onClick = onBack) { Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = "返回") }
            Text("连接与设置", fontWeight = FontWeight.Bold, color = TextMain, fontSize = 17.sp)
        }
        Caption("连接 RustTavern 服务器")
        Hint("本机默认 http://127.0.0.1:8000；连电脑上的服务器填电脑的局域网 IP。")
        Field("服务器地址", baseUrl, { baseUrl = it })
        Field("用户名（authMode: basic 时）", username, { username = it })
        Field("密码", password, { password = it }, secret = true)
        Spacer(Modifier.height(8.dp))
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(
                when (vm.link) {
                    Link.ONLINE -> "已连接"
                    Link.CHECKING -> "连接中…"
                    Link.OFFLINE -> "未连接"
                },
                color = when (vm.link) {
                    Link.ONLINE -> OkGreen
                    Link.CHECKING -> Muted
                    Link.OFFLINE -> ErrorRed
                },
                modifier = Modifier.weight(1f),
            )
            Button(
                onClick = { vm.saveConnection(Connection(baseUrl, username, password)) },
                colors = ButtonDefaults.buttonColors(containerColor = Accent, contentColor = Bg),
            ) { Text("保存并连接") }
        }
        HorizontalRule()
        Caption("聊天")
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) {
                Text("模型：${vm.model ?: "未设置"}", color = TextMain)
                Text("预设：${vm.preset ?: "未设置"}", color = Muted, fontSize = 13.sp)
            }
            Spacer(Modifier.width(8.dp))
            Text("收集思考过程", color = TextMain, fontSize = 13.sp)
            Switch(
                checked = showThoughts,
                onCheckedChange = { showThoughts = it },
                colors = SwitchDefaults.colors(checkedTrackColor = Accent),
            )
        }
        HorizontalRule()
        Caption("设置文档 · JSON 合并补丁")
        Hint("PATCH /api/v1/settings：对 sillytavern 设置做 merge patch")
        BasicTextField(
            value = patch,
            onValueChange = { patch = it },
            textStyle = TextStyle(color = TextMain, fontSize = 13.sp, fontFamily = FontFamily.Monospace),
            cursorBrush = SolidColor(Accent),
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 12.dp)
                .clip(RoundedCornerShape(10.dp))
                .background(Bg)
                .padding(12.dp)
                .height(220.dp),
        )
        Spacer(Modifier.height(8.dp))
        Row(Modifier.fillMaxWidth(), horizontalArrangement = androidx.compose.foundation.layout.Arrangement.End) {
            Button(
                onClick = {
                    runCatching { JSONObject(patch) }
                        .onSuccess { vm.patchSettings(it) }
                        .onFailure { vm.showError("PATCH 不是合法 JSON：${it.message}") }
                },
                colors = ButtonDefaults.buttonColors(containerColor = Accent, contentColor = Bg),
            ) { Text("应用 PATCH") }
        }
        Spacer(Modifier.height(24.dp))
    }
}

@Composable
private fun Caption(text: String) {
    Text(text, color = Muted, fontWeight = FontWeight.Bold, fontSize = 13.sp, modifier = Modifier.padding(horizontal = 12.dp, vertical = 6.dp))
}

@Composable
private fun Hint(text: String) {
    Text(text, color = Muted, fontSize = 12.sp, modifier = Modifier.padding(horizontal = 12.dp))
}

@Composable
private fun HorizontalRule() {
    Spacer(Modifier.height(16.dp))
    Row(Modifier.fillMaxWidth().height(1.dp).background(Border))
    Spacer(Modifier.height(8.dp))
}

@Composable
private fun Field(label: String, value: String, onChange: (String) -> Unit, secret: Boolean = false) {
    Text(label, color = Muted, fontSize = 12.sp, modifier = Modifier.padding(start = 12.dp, top = 8.dp))
    BasicTextField(
        value = value,
        onValueChange = onChange,
        singleLine = true,
        visualTransformation = if (secret) PasswordVisualTransformation() else androidx.compose.ui.text.input.VisualTransformation.None,
        keyboardOptions = KeyboardOptions(keyboardType = if (secret) KeyboardType.Password else KeyboardType.Uri),
        textStyle = TextStyle(color = TextMain, fontSize = 15.sp),
        cursorBrush = SolidColor(Accent),
        modifier = Modifier
            .fillMaxWidth()
            .padding(horizontal = 12.dp, vertical = 4.dp)
            .clip(RoundedCornerShape(10.dp))
            .background(Bg)
            .padding(horizontal = 12.dp, vertical = 10.dp),
    )
}
