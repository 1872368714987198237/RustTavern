//! Chat, message, prompt, backup, and conflict operations of [`App`].

use serde_json::Value;

use crate::api::{ApiError, Message, SavedChat};

use super::types::{ChatConflictState, Effect, JobKind};
use super::worker::branch_file_name;
use super::App;

impl App {
    /// `POST /api/v1/prompt/assemble` for the open chat.
    pub fn refresh_prompt(&mut self) {
        let Some((character, chat)) = self.scope() else {
            self.notify("先打开一个聊天再查看提示词", true);
            return;
        };
        self.post(JobKind::PromptAssemble {
            character,
            chat,
            preset: self.preset().map(str::to_string),
            generation_type: "normal".to_string(),
        });
    }

    /// Fetches cold backups for the open chat (or all when none is open).
    pub fn refresh_backups(&mut self) {
        let (character, chat) = self.scope().unzip();
        self.post(JobKind::Backups { character, chat });
    }

    /// Creates an explicit cold backup of the open chat.
    pub fn create_backup(&mut self) {
        let Some((character, chat)) = self.scope() else {
            self.notify("先打开一个聊天再创建冷备份", true);
            return;
        };
        self.post(JobKind::CreateBackup { character, chat });
    }

    /// Restores one cold backup into the open chat; the server first saves a
    /// safety backup of the live chat.
    pub fn restore_backup(&mut self, file_name: &str) {
        let Some((character, chat)) = self.scope() else {
            self.notify("先打开一个聊天再回滚冷备份", true);
            return;
        };
        self.post(JobKind::RestoreBackup {
            file_name: file_name.to_string(),
            character,
            chat,
        });
    }

    /// Sends a Cherry Studio JSON document for a dry-run preview or a real
    /// import (`POST /api/v1/import/cherry-studio`).
    pub fn import_cherry(&mut self, data: Value, dry_run: bool) {
        self.post(JobKind::ImportCherry { data, dry_run });
    }

    pub fn select_character(&mut self, index: usize) {
        if self.selected == Some(index) || index >= self.characters.len() {
            return;
        }
        self.selected = Some(index);
        self.chat = None;
        self.interactive = None;
        self.cards = None;
        self.prompt = None;
        self.conflict = None;
        self.chat_file = None;
        self.live = None;
        self.optimistic = None;
        let name = self.characters[index].name.clone();
        self.post(JobKind::Chats(name));
    }

    pub fn open_chat(&mut self, file: &str) {
        let Some(character) = self.character().map(|character| character.name.clone()) else {
            return;
        };
        self.chat_file = Some(file.to_string());
        self.chat = None;
        self.interactive = None;
        self.cards = None;
        self.prompt = None;
        self.conflict = None;
        self.live = None;
        self.optimistic = None;
        self.post(JobKind::OpenChat {
            character,
            file: file.to_string(),
            tail: 80,
        });
    }

    /// Loads the page before the current tail window (`?tail=80&before=`).
    pub fn load_earlier(&mut self) {
        let Some((character, file)) = self.scope() else {
            return;
        };
        let Some(chat) = &self.chat else {
            return;
        };
        if !chat.has_more || chat.offset == 0 {
            return;
        }
        self.post(JobKind::LoadEarlier {
            character,
            file,
            before: chat.offset,
        });
    }

    /// Opens the inline edit dialog for a stored message (absolute index).
    pub fn edit_message(&mut self, index: usize, text: String) {
        let Some((character, file)) = self.scope() else {
            return;
        };
        let Some(chat) = &self.chat else {
            return;
        };
        self.post(JobKind::EditMessage {
            character,
            file,
            index,
            text,
            base_hash: chat.chat_hash.clone(),
        });
    }

    /// Deletes a stored message (absolute index) and saves with `base_hash`.
    pub fn delete_message(&mut self, index: usize) {
        let Some((character, file)) = self.scope() else {
            return;
        };
        let Some(chat) = &self.chat else {
            return;
        };
        self.post(JobKind::DeleteMessage {
            character,
            file,
            index,
            base_hash: chat.chat_hash.clone(),
        });
    }

    /// Swipes an assistant message or regenerates after a user message.
    pub fn reroll_message(&mut self, index: usize, is_user: bool) {
        self.checkpoint_then(index, false, if is_user { "regenerate" } else { "swipe" });
    }

    /// Continues the conversation from a stored message.
    pub fn continue_from(&mut self, index: usize) {
        self.checkpoint_then(index, false, "continue");
    }

    /// 「回档到此并存分支」: truncate through `index` and save a branch file.
    pub fn checkpoint_to(&mut self, index: usize) {
        self.checkpoint_then(index, true, "");
    }

    fn checkpoint_then(&mut self, index: usize, save_branch: bool, follow_up: &str) {
        if self.live.is_some() {
            self.notify("生成进行中，先按停止", true);
            return;
        }
        let Some((character, chat_file)) = self.scope() else {
            return;
        };
        self.post(JobKind::Checkpoint {
            character,
            chat_file,
            keep_until_index: index,
            save_branch,
            branch_label: None,
            follow_up: (!follow_up.is_empty()).then(|| follow_up.to_string()),
        });
    }

    /// Conflict action 「加载最新」: drop the conflict and re-read the chat.
    pub fn resolve_conflict_latest(&mut self) {
        self.conflict = None;
        self.refresh_chat();
    }

    /// Conflict action 「保留本地覆盖」: PUT local messages with `current_hash`.
    pub fn resolve_conflict_overwrite(&mut self) {
        let Some(conflict) = self.conflict.clone() else {
            return;
        };
        let Some((character, file)) = self.scope() else {
            return;
        };
        let (user_name, chat_metadata) = self
            .chat
            .as_ref()
            .map(|chat| (Some(chat.user_name.clone()), Some(chat.chat_metadata.clone())))
            .unwrap_or((None, None));
        self.post(JobKind::SaveChat {
            character,
            file,
            messages: conflict.local_messages,
            base_hash: Some(conflict.current_hash),
            user_name,
            chat_metadata,
        });
    }

    /// Conflict action 「另存分支」: write the local version to a new chat file.
    pub fn resolve_conflict_branch(&mut self) {
        let Some(conflict) = self.conflict.clone() else {
            return;
        };
        let Some((character, file)) = self.scope() else {
            return;
        };
        let branch = branch_file_name(&file);
        let (user_name, chat_metadata) = self
            .chat
            .as_ref()
            .map(|chat| (Some(chat.user_name.clone()), Some(chat.chat_metadata.clone())))
            .unwrap_or((None, None));
        self.post(JobKind::SaveChat {
            character,
            file: branch,
            messages: conflict.local_messages,
            base_hash: None,
            user_name,
            chat_metadata,
        });
    }

    pub fn new_chat(&mut self) {
        let Some(character) = self.character() else {
            return;
        };
        self.post(JobKind::NewChat(character.name.clone()));
    }

    /// The composer's text: a `/command` goes to the slash executor, anything
    /// else starts a generation.
    pub fn submit(&mut self) {
        let text = std::mem::take(&mut self.composer);
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        let Some(character) = self.character() else {
            self.notify("先在左侧选择角色", true);
            return;
        };
        let Some(chat) = self.chat_file.clone() else {
            self.notify("这个角色还没有聊天", true);
            return;
        };
        if text.starts_with('/') && !text.starts_with("//") {
            self.post(JobKind::Slash {
                character: character.name.clone(),
                chat,
                command: text.to_string(),
            });
        } else {
            self.start(Some(text.to_string()));
        }
    }

    /// Starts a generation; `text` is the user message of a `normal` send.
    pub fn start(&mut self, text: Option<String>) {
        self.start_operation(self.operation, text);
    }

    /// Starts a generation with an explicit operation (message actions use
    /// `swipe`, `regenerate` and `continue` directly).
    fn start_operation(&mut self, operation: &str, text: Option<String>) {
        if self.live.is_some() {
            self.notify("生成进行中，先按停止", true);
            return;
        }
        let Some(character) = self.character().map(|character| character.name.clone()) else {
            return;
        };
        let Some(chat) = self.chat_file.clone() else {
            self.notify("这个角色还没有聊天", true);
            return;
        };
        if let (Some(text), Some(history)) = (text.clone(), self.chat.as_mut())
            && operation == "normal"
        {
            history.messages.push(Message {
                name: if history.user_name.is_empty() {
                    "User".to_string()
                } else {
                    history.user_name.clone()
                },
                is_user: true,
                mes: text.clone(),
                ..Default::default()
            });
            self.optimistic = Some(history.messages.len() - 1);
        }
        let text = text.filter(|_| operation == "normal");
        self.post(JobKind::Start {
            character,
            chat,
            operation: operation.to_string(),
            text,
            tools: self.enable_tools,
        });
    }

    /// Applies the answer of a `PUT /api/v1/chats/...`: a save or a 409
    /// conflict that the inline conflict bar resolves.
    fn apply_saved(
        &mut self,
        file: String,
        result: Result<SavedChat, ApiError>,
        local_messages: Vec<Message>,
    ) {
        match result {
            Ok(saved) => {
                let is_branch = saved.file_name != file;
                self.conflict = None;
                if is_branch {
                    self.notify(format!("已另存分支：{}", saved.file_name), false);
                    if let Some(character) = self.character().map(|c| c.name.clone()) {
                        self.post(JobKind::Chats(character));
                    }
                    return;
                }
                if let Some(chat) = &mut self.chat
                    && self.chat_file.as_deref() == Some(file.as_str())
                {
                    chat.chat_hash = saved.chat_hash;
                }
                self.notify("已保存", false);
                self.refresh_chat();
                self.refresh_state();
            }
            Err(error) => {
                if let Some(conflict) = error.conflict()
                    && self.chat_file.as_deref() == Some(file.as_str())
                {
                    self.conflict = Some(ChatConflictState {
                        file,
                        current_hash: conflict.current_hash,
                        latest_metadata: conflict.latest_metadata,
                        latest_messages: conflict.latest_messages,
                        local_messages,
                    });
                    self.notify("检测到冲突：聊天已在其他设备更新", true);
                    return;
                }
                self.notify(error.to_string(), true);
            }
        }
    }

    pub(super) fn withdraw_optimistic(&mut self) {
        if let (Some(index), Some(history)) = (self.optimistic, self.chat.as_mut())
            && index < history.messages.len()
        {
            history.messages.truncate(index);
        }
        self.optimistic = None;
    }

    pub(super) fn refresh_chat(&mut self) {
        if let (Some(character), Some(file)) = (self.character(), self.chat_file.clone()) {
            let tail = self
                .chat
                .as_ref()
                .map_or(80, |chat| (chat.offset + chat.messages.len()).max(80));
            self.post(JobKind::OpenChat {
                character: character.name.clone(),
                file,
                tail,
            });
        }
    }

    pub(super) fn apply_chat(&mut self, effect: Effect) {
        match effect {
            Effect::Characters(Ok(characters)) => {
                self.characters = characters;
                // A just-created assistant topic: select its card, open that chat.
                if let Some((name, file)) = self.assistant_target.take() {
                    if let Some(index) = self.characters.iter().position(|c| c.name == name) {
                        self.select_character(index);
                        if let Some(file) = file {
                            self.open_chat(&file);
                        }
                    }
                    return;
                }
                if self.selected.is_none() && !self.characters.is_empty() {
                    let index = self.characters.len() - 1;
                    self.selected = Some(index);
                    let name = self.characters[index].name.clone();
                    self.post(JobKind::Chats(name));
                }
            }
            Effect::Characters(Err(error)) => self.notify(error.to_string(), true),
            Effect::Chats { character, result } => match result {
                Ok(chats) => {
                    // A list for a character that is no longer selected is stale.
                    if self.character().map(|c| c.name.as_str()) == Some(character.as_str()) {
                        self.chats = chats;
                        let known = self
                            .chat_file
                            .as_deref()
                            .is_some_and(|file| self.chats.iter().any(|chat| chat.file_name == file));
                        // The most recent chat opens first, as in every chat app.
                        if !known
                            && let Some(next) = self.chats.iter().max_by_key(|chat| chat.date)
                        {
                            self.open_chat(&next.file_name.clone());
                        }
                    }
                }
                Err(error) => self.notify(error.to_string(), true),
            },
            Effect::Chat { file, result } => match result {
                Ok(chat) => {
                    if self.chat_file.as_deref() == Some(file.as_str()) {
                        self.chat = Some(chat);
                        self.optimistic = None;
                        // Dice, tools and patches may have changed it since.
                        self.refresh_state();
                    }
                }
                Err(error) => self.notify(error.to_string(), true),
            },
            Effect::Earlier { file, result } => match result {
                Ok(page) => {
                    if self.chat_file.as_deref() == Some(file.as_str())
                        && let Some(chat) = &mut self.chat
                    {
                        let mut messages = page.messages;
                        messages.append(&mut chat.messages);
                        chat.messages = messages;
                        chat.offset = page.offset;
                        chat.has_more = page.has_more;
                        chat.total_messages = page.total_messages;
                        if !page.chat_hash.is_empty() {
                            chat.chat_hash = page.chat_hash;
                        }
                    }
                }
                Err(error) => self.notify(error.to_string(), true),
            },
            Effect::MessageSaved {
                file,
                result,
                local_messages,
            }
            | Effect::Saved {
                file,
                result,
                local_messages,
            } => self.apply_saved(file, result, local_messages),
            Effect::Checkpoint {
                file,
                result,
                follow_up,
            } => match result {
                Ok(response) => {
                    if let Some(branch) = &response.branch_file {
                        self.notify(format!("已回档并存分支：{branch}"), false);
                        if let Some(character) = self.character().map(|c| c.name.clone()) {
                            self.post(JobKind::Chats(character));
                        }
                    } else {
                        self.notify(
                            format!("已回档，保留 {} 条消息", response.remaining_messages),
                            false,
                        );
                    }
                    if self.chat_file.as_deref() == Some(file.as_str())
                        && let Some(chat) = &mut self.chat
                    {
                        chat.chat_hash = response.chat_hash;
                    }
                    self.refresh_chat();
                    self.refresh_state();
                    if let Some(operation) = follow_up {
                        self.start_operation(&operation, None);
                    }
                }
                Err(error) => self.notify(error.to_string(), true),
            },
            Effect::Prompt(result) => match result {
                Ok(prompt) => self.prompt = Some(prompt),
                Err(error) => self.notify(error.to_string(), true),
            },
            Effect::Assistant(Ok(assistant)) => {
                self.assistant_target = Some((assistant.character.name, assistant.chat));
                self.post(JobKind::Characters);
            }
            Effect::Assistant(Err(error)) => self.notify(error.to_string(), true),
            Effect::NewChat(Ok(chat)) => {
                let file = chat.file_name.clone();
                if let Some(character) = self.character() {
                    let name = character.name.clone();
                    self.post(JobKind::Chats(name));
                }
                if !file.is_empty() {
                    self.open_chat(&file);
                }
            }
            Effect::NewChat(Err(error)) => self.notify(error.to_string(), true),
            Effect::Backups(Ok(list)) => {
                self.backups = list.backups;
                self.backups_error = None;
            }
            Effect::Backups(Err(error)) => self.backups_error = Some(error.to_string()),
            Effect::BackupCreated(Ok(created)) => {
                if created.created {
                    self.notify("已创建冷备份", false);
                } else {
                    self.notify(format!("创建冷备份失败：{}", "server reported no backup"), true);
                }
                self.refresh_backups();
            }
            Effect::BackupCreated(Err(error)) => self.notify(error.to_string(), true),
            Effect::BackupRestored(Ok(restored)) => {
                if restored.restored {
                    self.notify(
                        format!(
                            "已回滚 {} / {}（{} 条消息）",
                            restored.character, restored.chat, restored.message_count
                        ),
                        false,
                    );
                } else {
                    self.notify("回滚没有生效", true);
                }
                self.refresh_backups();
                self.refresh_chat();
                self.refresh_state();
            }
            Effect::BackupRestored(Err(error)) => self.notify(error.to_string(), true),
            Effect::CherryImported(Ok(summary)) => {
                if !summary.dry_run {
                    self.notify(
                        format!(
                            "Cherry Studio 导入完成：{} 个助手、{} 个话题、{} 条消息",
                            summary.assistants_imported,
                            summary.topics_imported,
                            summary.messages_imported
                        ),
                        false,
                    );
                    self.post(JobKind::Characters);
                    if let Some(character) = self.character().map(|c| c.name.clone()) {
                        self.post(JobKind::Chats(character));
                    }
                }
                self.cherry_preview = Some(summary);
            }
            Effect::CherryImported(Err(error)) => self.notify(error.to_string(), true),
            _ => {}
        }
    }
}
