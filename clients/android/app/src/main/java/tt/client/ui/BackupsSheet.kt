package tt.client.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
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
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ModalBottomSheet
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
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import tt.client.model.ColdBackup
import tt.client.model.CreateBackupRequest
import tt.client.model.MANUAL_BACKUP_REASON
import tt.client.model.formatBackupSize
import tt.client.vm.ChatViewModel
import tt.client.vm.createBackup
import tt.client.vm.createBackupForCurrentChat
import tt.client.vm.loadBackups
import tt.client.vm.restoreBackup

/**
 * Cold backups sheet: instant manual snapshot plus one-click rollback with a
 * confirmation step. Restores always keep a safety backup of the live chat.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun BackupsSheet(vm: ChatViewModel, onDismiss: () -> Unit) {
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    var confirmingId by remember { mutableStateOf<String?>(null) }

    LaunchedEffect(Unit) { vm.loadBackups() }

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
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(
                    "冷备份",
                    fontWeight = FontWeight.Bold,
                    color = TextMain,
                    fontSize = 17.sp,
                    modifier = Modifier.weight(1f),
                )
                TextButton(onClick = { vm.loadBackups() }, enabled = !vm.backupsLoading) {
                    Text(if (vm.backupsLoading) "刷新中…" else "刷新", color = Accent, fontSize = 13.sp)
                }
            }
            Text(
                "回滚前会自动把当前聊天存为安全备份；另一台设备的改动会实时同步到这里。",
                color = Muted,
                fontSize = 12.sp,
            )
            Spacer(Modifier.height(10.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Button(
                    onClick = { vm.createBackupForCurrentChat() },
                    enabled = vm.chat != null && !vm.backupsBusy,
                    colors = ButtonDefaults.buttonColors(containerColor = Accent, contentColor = Bg),
                ) { Text(if (vm.backupsBusy) "处理中…" else "备份当前聊天", fontSize = 13.sp) }
                Button(
                    onClick = {
                        vm.createBackup(
                            CreateBackupRequest(scope = "all", reason = MANUAL_BACKUP_REASON),
                        )
                    },
                    enabled = !vm.backupsBusy,
                    colors = ButtonDefaults.buttonColors(containerColor = Hover, contentColor = TextMain),
                ) { Text("备份全部", fontSize = 13.sp) }
            }
            vm.backupsError?.let { message ->
                Spacer(Modifier.height(8.dp))
                Text(message, color = ErrorRed, fontSize = 12.sp)
            }
            Spacer(Modifier.height(12.dp))
            if (vm.backups.isEmpty() && !vm.backupsLoading) {
                Text("还没有冷备份。", color = Muted, fontSize = 13.sp)
            }
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                vm.backups.forEach { backup ->
                    BackupCard(
                        backup = backup,
                        confirming = confirmingId == backup.id,
                        busy = vm.backupsBusy,
                        onAskRestore = { confirmingId = backup.id },
                        onCancel = { confirmingId = null },
                        onConfirm = {
                            confirmingId = null
                            vm.restoreBackup(backup.id)
                        },
                    )
                }
            }
        }
    }
}

@Composable
private fun BackupCard(
    backup: ColdBackup,
    confirming: Boolean,
    busy: Boolean,
    onAskRestore: () -> Unit,
    onCancel: () -> Unit,
    onConfirm: () -> Unit,
) {
    Column(
        Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(12.dp))
            .background(Hover)
            .border(1.dp, Border, RoundedCornerShape(12.dp))
            .padding(horizontal = 12.dp, vertical = 10.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(
                backup.label,
                color = TextMain,
                fontSize = 14.sp,
                fontWeight = FontWeight.Medium,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f),
            )
            Spacer(Modifier.width(8.dp))
            Text(
                backup.scope,
                color = Accent,
                fontSize = 11.sp,
                fontWeight = FontWeight.Bold,
                modifier = Modifier
                    .clip(RoundedCornerShape(8.dp))
                    .background(AccentSoft)
                    .padding(horizontal = 6.dp, vertical = 2.dp),
            )
        }
        Spacer(Modifier.height(4.dp))
        val meta = buildList {
            if (backup.createdAt.isNotBlank()) add(backup.createdAt)
            add(formatBackupSize(backup.sizeBytes))
            backup.reason?.takeIf { it.isNotBlank() }?.let(::add)
        }.joinToString(" · ")
        if (meta.isNotEmpty()) {
            Text(meta, color = Muted, fontSize = 12.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        Spacer(Modifier.height(8.dp))
        if (confirming) {
            Text("确认回滚？当前聊天会先自动保存为安全备份。", color = NatGold, fontSize = 12.sp)
            Spacer(Modifier.height(6.dp))
            Row(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    "确认回滚",
                    color = ErrorRed,
                    fontSize = 12.sp,
                    fontWeight = FontWeight.Bold,
                    modifier = Modifier
                        .clip(RoundedCornerShape(10.dp))
                        .background(ErrorRed.copy(alpha = 0.16f))
                        .clickable(enabled = !busy, onClick = onConfirm)
                        .padding(horizontal = 10.dp, vertical = 6.dp),
                )
                Text(
                    "取消",
                    color = Muted,
                    fontSize = 12.sp,
                    modifier = Modifier
                        .clip(RoundedCornerShape(10.dp))
                        .clickable(enabled = !busy, onClick = onCancel)
                        .padding(horizontal = 10.dp, vertical = 6.dp),
                )
            }
        } else {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Spacer(Modifier.weight(1f))
                Text(
                    "回滚到此版本",
                    color = Accent,
                    fontSize = 12.sp,
                    fontWeight = FontWeight.Bold,
                    modifier = Modifier
                        .clip(RoundedCornerShape(10.dp))
                        .background(AccentSoft)
                        .clickable(enabled = !busy, onClick = onAskRestore)
                        .padding(horizontal = 10.dp, vertical = 6.dp),
                )
            }
        }
    }
}
