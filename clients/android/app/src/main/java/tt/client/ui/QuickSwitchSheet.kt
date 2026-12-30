package tt.client.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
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
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import tt.client.model.ConnectionsOverview
import tt.client.model.QuickSwitchRequest
import tt.client.model.REASONING_EFFORTS
import tt.client.model.REASONING_LABELS
import tt.client.model.parseReasoningEffort
import tt.client.vm.ChatViewModel

/** Top-bar quick switch: connection profile, model, preset, reasoning effort in one tap. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun QuickSwitchSheet(vm: ChatViewModel, onDismiss: () -> Unit) {
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    var customModel by remember { mutableStateOf("") }
    var customError by remember { mutableStateOf<String?>(null) }

    LaunchedEffect(Unit) { vm.refreshConnections() }

    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = sheetState,
        containerColor = Panel,
        contentColor = TextMain,
    ) {
        Column(
            Modifier
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .navigationBarsPadding()
                .imePadding()
                .padding(horizontal = 16.dp)
                .padding(bottom = 24.dp),
        ) {
            Text("快速切换", fontWeight = FontWeight.Bold, color = TextMain, fontSize = 17.sp)
            Spacer(Modifier.height(10.dp))
            val overview = vm.connectionsOverview
            if (overview == null) {
                Text("正在读取连接信息…", color = Muted, fontSize = 13.sp)
                Spacer(Modifier.height(8.dp))
                TextButton(onClick = { vm.refreshConnections() }) {
                    Text("重试", color = Accent)
                }
            } else {
                QuickSwitchProfileSection(vm, overview)
                Spacer(Modifier.height(14.dp))
                QuickSwitchModelSection(
                    vm = vm,
                    overview = overview,
                    customModel = customModel,
                    onCustomModelChange = { customModel = it },
                    customError = customError,
                    onCustomError = { customError = it },
                )
                Spacer(Modifier.height(14.dp))
                QuickSwitchPresetSection(vm, overview.active.preset ?: vm.preset)
                Spacer(Modifier.height(14.dp))
                QuickSwitchEffortSection(vm, overview.active.reasoningEffort)
                Spacer(Modifier.height(14.dp))
                Row(
                    Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(12.dp))
                        .background(Hover)
                        .padding(horizontal = 12.dp, vertical = 8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Column(Modifier.weight(1f)) {
                        Text("显示推理过程", color = TextMain, fontSize = 14.sp)
                        Text("在消息中展示模型返回的思考内容", color = Muted, fontSize = 11.sp)
                    }
                    Switch(
                        checked = overview.active.showThoughts ?: true,
                        onCheckedChange = { vm.quickSwitch(QuickSwitchRequest(showThoughts = it)) },
                        enabled = !vm.quickSwitchBusy,
                        colors = SwitchDefaults.colors(checkedTrackColor = Accent),
                    )
                }
            }
        }
    }
}

@Composable
private fun QuickSwitchProfileSection(vm: ChatViewModel, overview: ConnectionsOverview) {
    SectionTitle("连接档案")
    if (overview.profiles.isEmpty()) {
        Text("还没有连接档案。", color = Muted, fontSize = 12.sp)
        return
    }
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        overview.profiles.forEach { profile ->
            val active = profile.id == overview.activeProfileId
            Row(
                Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(12.dp))
                    .background(if (active) AccentSoft else Hover)
                    .border(1.dp, if (active) Accent.copy(alpha = 0.6f) else Border, RoundedCornerShape(12.dp))
                    .clickable(enabled = !vm.quickSwitchBusy) {
                        vm.quickSwitch(QuickSwitchRequest(profileId = profile.id))
                    }
                    .padding(horizontal = 12.dp, vertical = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column(Modifier.weight(1f)) {
                    Text(
                        profile.name,
                        color = if (active) Accent else TextMain,
                        fontSize = 14.sp,
                        fontWeight = FontWeight.Medium,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Text(
                        profile.model.ifBlank { "未指定模型" },
                        color = Muted,
                        fontSize = 11.sp,
                        fontFamily = FontFamily.Monospace,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                if (active) Text("当前", color = Accent, fontSize = 11.sp)
            }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun QuickSwitchModelSection(
    vm: ChatViewModel,
    overview: ConnectionsOverview,
    customModel: String,
    onCustomModelChange: (String) -> Unit,
    customError: String?,
    onCustomError: (String?) -> Unit,
) {
    val activeProfile = overview.profiles.firstOrNull { it.id == overview.activeProfileId }
    val cached = activeProfile?.modelsCache.orEmpty()
    val currentModel = overview.active.model.ifBlank { vm.model.orEmpty() }
    SectionTitle("模型")
    if (cached.isEmpty()) {
        Text("该连接档案暂无模型缓存；输入自定义模型 ID 即可切换。", color = Muted, fontSize = 12.sp)
    } else {
        FlowRow(
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            cached.forEach { item ->
                val selected = item == currentModel
                Text(
                    item,
                    color = if (selected) Accent else TextMain,
                    fontSize = 12.sp,
                    fontFamily = FontFamily.Monospace,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier
                        .clip(RoundedCornerShape(14.dp))
                        .background(if (selected) AccentSoft else Hover)
                        .border(1.dp, if (selected) Accent else Border, RoundedCornerShape(14.dp))
                        .clickable(enabled = !vm.quickSwitchBusy) {
                            vm.quickSwitch(QuickSwitchRequest(model = item))
                        }
                        .padding(horizontal = 10.dp, vertical = 6.dp),
                )
            }
        }
    }
    Spacer(Modifier.height(8.dp))
    Row(verticalAlignment = Alignment.CenterVertically) {
        BasicTextField(
            value = customModel,
            onValueChange = {
                onCustomModelChange(it)
                onCustomError(null)
            },
            singleLine = true,
            textStyle = TextStyle(color = TextMain, fontSize = 13.sp, fontFamily = FontFamily.Monospace),
            cursorBrush = SolidColor(Accent),
            decorationBox = { inner ->
                if (customModel.isEmpty()) Text("输入自定义模型 ID", color = Muted, fontSize = 13.sp)
                inner()
            },
            modifier = Modifier
                .weight(1f)
                .clip(RoundedCornerShape(10.dp))
                .background(Bg)
                .border(1.dp, Border, RoundedCornerShape(10.dp))
                .padding(horizontal = 10.dp, vertical = 8.dp),
        )
        Spacer(Modifier.width(8.dp))
        Button(
            onClick = {
                val trimmed = customModel.trim()
                if (trimmed.isEmpty()) {
                    onCustomError("请输入模型 ID")
                } else {
                    vm.quickSwitch(QuickSwitchRequest(model = trimmed))
                    onCustomModelChange("")
                }
            },
            enabled = !vm.quickSwitchBusy,
            colors = ButtonDefaults.buttonColors(containerColor = Accent, contentColor = Bg),
        ) { Text("应用", fontSize = 13.sp) }
    }
    customError?.let { Text(it, color = ErrorRed, fontSize = 12.sp, modifier = Modifier.padding(top = 4.dp)) }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun QuickSwitchPresetSection(vm: ChatViewModel, currentPreset: String?) {
    SectionTitle("对话预设")
    val options = buildList {
        currentPreset?.takeIf { it.isNotBlank() && it !in vm.presets }?.let { add(it) }
        addAll(vm.presets)
    }
    if (options.isEmpty()) {
        Text("暂无预设，使用默认预设。", color = Muted, fontSize = 12.sp)
        return
    }
    FlowRow(
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        options.forEach { name ->
            val selected = name == currentPreset
            Text(
                name,
                color = if (selected) Accent else TextMain,
                fontSize = 12.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier
                    .clip(RoundedCornerShape(14.dp))
                    .background(if (selected) AccentSoft else Hover)
                    .border(1.dp, if (selected) Accent else Border, RoundedCornerShape(14.dp))
                    .clickable(enabled = !vm.quickSwitchBusy) {
                        vm.quickSwitch(QuickSwitchRequest(preset = name))
                    }
                    .padding(horizontal = 10.dp, vertical = 6.dp),
            )
        }
    }
}

@Composable
private fun QuickSwitchEffortSection(vm: ChatViewModel, rawEffort: String?) {
    SectionTitle("思考强度")
    val current = parseReasoningEffort(rawEffort)
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        REASONING_EFFORTS.forEach { effort ->
            val selected = effort == current
            Box(
                Modifier
                    .weight(1f)
                    .clip(RoundedCornerShape(10.dp))
                    .background(if (selected) AccentSoft else Hover)
                    .border(1.dp, if (selected) Accent else Border, RoundedCornerShape(10.dp))
                    .clickable(enabled = !vm.quickSwitchBusy) {
                        vm.quickSwitch(QuickSwitchRequest(reasoningEffort = effort))
                    }
                    .padding(vertical = 8.dp),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    REASONING_LABELS[effort] ?: effort,
                    color = if (selected) Accent else TextMain,
                    fontSize = 12.sp,
                )
            }
        }
    }
}

@Composable
private fun SectionTitle(text: String) {
    Text(
        text,
        color = Muted,
        fontWeight = FontWeight.SemiBold,
        fontSize = 12.sp,
        modifier = Modifier.padding(bottom = 6.dp),
    )
}
