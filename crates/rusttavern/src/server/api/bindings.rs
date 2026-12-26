//! TypeScript export of the `/api/v1` request and response types via `ts-rs`.
//!
//! `scripts/export-ts-bindings.mjs` runs [`export_bindings_v1`] with
//! `TS_RS_EXPORT_DIR` pointing at `web/src/generated/`. An ordinary
//! `cargo test` writes to a per-process temporary directory instead, so the
//! worktree stays clean.

use std::path::PathBuf;

use ts_rs::{Config, TS};

fn export<T: TS + 'static>(cfg: &Config) {
    T::export_all(cfg).unwrap_or_else(|error| {
        panic!("failed to export {}: {error}", std::any::type_name::<T>())
    });
}

#[test]
fn export_bindings_v1() {
    let explicit_dir = std::env::var_os("TS_RS_EXPORT_DIR").map(PathBuf::from);
    let dir = explicit_dir.clone().unwrap_or_else(|| {
        std::env::temp_dir().join(format!("rt-ts-bindings-{}", std::process::id()))
    });
    std::fs::create_dir_all(&dir).expect("create the TypeScript export directory");
    let cfg = Config::new().with_out_dir(&dir).with_large_int("number");

    // Errors.
    export::<super::error::ErrorBody<'static>>(&cfg);

    // Quick assistant / topic mode.
    export::<super::assistant::AssistantEnsureRequest>(&cfg);
    export::<super::assistant::AssistantEnsureResponse>(&cfg);
    export::<super::assistant::AssistantTopicPatchRequest>(&cfg);
    export::<super::assistant::AssistantTopicPatchResponse>(&cfg);
    export::<super::assistant::CharacterSummaryDto>(&cfg);

    // Characters, chats, groups, personas and presets.
    export::<super::characters::ListCharactersQuery>(&cfg);
    export::<super::characters::DeleteCharacterQuery>(&cfg);
    export::<super::characters::ImportCharacterRequest>(&cfg);
    export::<super::characters::CharacterCreateRequest>(&cfg);
    export::<super::characters::ExportCharacterQuery>(&cfg);
    export::<super::characters::DeletedCharacterResponse>(&cfg);
    export::<tt_application::dto::character_dto::CharacterDto>(&cfg);
    export::<tt_application::dto::character_dto::UpdateCharacterDto>(&cfg);
    export::<super::chats::ListChatsQuery>(&cfg);
    export::<super::chats::ChatMessageInput>(&cfg);
    export::<super::chats::CreateChatRequest>(&cfg);
    export::<super::chats::SaveChatRequest>(&cfg);
    export::<super::chats::CreateChatResponse>(&cfg);
    export::<super::chats::SavedChatResponse>(&cfg);
    export::<super::chats::DeletedChatResponse>(&cfg);
    export::<super::chats::ChatResponse>(&cfg);
    export::<super::chats::CheckpointRequest>(&cfg);
    export::<super::chats::CheckpointResponse>(&cfg);
    export::<tt_application::dto::chat_dto::ChatDto>(&cfg);
    export::<tt_application::dto::chat_dto::ChatMessageDto>(&cfg);
    export::<tt_application::dto::chat_dto::MessageExtraDto>(&cfg);
    export::<tt_application::dto::chat_dto::ChatSearchResultDto>(&cfg);
    export::<tt_domain::models::group::Group>(&cfg);
    export::<super::groups::GroupCreateRequest>(&cfg);
    export::<super::groups::GroupUpdateRequest>(&cfg);
    export::<super::groups::GroupDeleteResponse>(&cfg);
    export::<super::quick_replies::QuickReplySetDto>(&cfg);
    export::<super::quick_replies::QuickReplyItemDto>(&cfg);
    export::<super::quick_replies::QuickRepliesListResponse>(&cfg);
    export::<super::quick_replies::SaveQuickReplySetRequest>(&cfg);
    export::<super::quick_replies::QuickReplyDeleteResponse>(&cfg);
    export::<super::search::ChatSearchRequest>(&cfg);
    export::<super::search::ChatSearchResponse>(&cfg);
    export::<super::search::ChatSearchHit>(&cfg);
    export::<super::personas::PersonaSummary>(&cfg);
    export::<tt_domain::models::preset::Preset>(&cfg);
    export::<super::presets::SavedPresetResponse>(&cfg);
    export::<super::presets::DeletedPresetResponse>(&cfg);

    // World info.
    export::<super::worldinfo::WorldInfoSummary>(&cfg);
    export::<super::worldinfo::SavedWorldInfoResponse>(&cfg);
    export::<super::worldinfo::DeletedWorldInfoResponse>(&cfg);
    export::<super::worldinfo_activation::ActivateRequest>(&cfg);
    export::<super::worldinfo_activation::ActivateResponse>(&cfg);
    export::<tt_application::services::world_info_activation::Activation>(&cfg);
    export::<tt_application::services::world_info_activation::EntryReport>(&cfg);
    export::<tt_domain::models::world_info_entry::WorldInfoSettings>(&cfg);

    // Settings and variables.
    export::<super::settings::SettingsResponse>(&cfg);
    export::<super::settings::PatchSettingsRequest>(&cfg);
    export::<tt_application::dto::settings_dto::RustTavernSettingsDto>(&cfg);
    export::<tt_application::dto::settings_dto::UpdateRustTavernSettingsDto>(&cfg);
    export::<tt_application::dto::settings_dto::UserSettingsPatchOpDto>(&cfg);
    export::<tt_application::dto::settings_dto::UserSettingsRevisionDto>(&cfg);
    export::<super::variables::VariablesResponse>(&cfg);
    export::<super::variables::VariablesQuery>(&cfg);
    export::<super::variables::PutVariablesRequest>(&cfg);

    // Regex, render, macros, prompt assembly.
    export::<super::regex::RegexPlacementName>(&cfg);
    export::<super::regex::RegexTargetName>(&cfg);
    export::<super::regex::ChatScope>(&cfg);
    export::<super::regex::RegexApplyRequest>(&cfg);
    export::<super::regex::RegexSourceCounts>(&cfg);
    export::<super::regex::RegexApplyResponse>(&cfg);
    export::<tt_application::services::regex_service::ScriptRun>(&cfg);
    export::<tt_application::services::regex_service::RunState>(&cfg);
    export::<super::render::RenderRequestDto>(&cfg);
    export::<super::render::RenderResponse>(&cfg);
    export::<super::macros::ExpandRequest>(&cfg);
    export::<super::macros::ExpandResponse>(&cfg);
    export::<super::prompt::AssembleBody>(&cfg);
    export::<super::prompt::BodyMessage>(&cfg);
    export::<super::prompt::AssembleResponse>(&cfg);
    export::<super::prompt::PromptTokenBreakdown>(&cfg);
    export::<super::prompt::PresetEntryInspector>(&cfg);
    export::<super::prompt::WorldInfoEntryInspector>(&cfg);
    export::<super::prompt::MacroEffectInspect>(&cfg);
    export::<super::prompt::RegexEffectInspect>(&cfg);
    export::<super::prompt::PromptOverride>(&cfg);
    export::<tt_application::services::prompt_assembly::AssembledPrompt>(&cfg);
    export::<tt_application::services::prompt_assembly::AttachmentKind>(&cfg);
    export::<tt_application::services::prompt_assembly::ChatAttachment>(&cfg);

    // Generation and SSE frames.
    export::<super::generation::GenerationStartRequest>(&cfg);
    export::<super::generation::GenerationStartResponse>(&cfg);
    export::<super::generation::GenerationAbortRequest>(&cfg);
    export::<super::generation::GenerationAbortResponse>(&cfg);
    export::<super::generation::GenerationBranchRequest>(&cfg);
    export::<super::generation::GenerationBranchResponse>(&cfg);
    export::<super::compare::CompareStartRequest>(&cfg);
    export::<super::compare::CompareStartResponse>(&cfg);
    export::<super::compare::CompareStreamItem>(&cfg);
    export::<super::generation::ToolResultSubmitRequest>(&cfg);
    export::<super::generation::ToolResultSubmitResponse>(&cfg);
    export::<tt_application::services::generation::GenerationStatus>(&cfg);
    export::<tt_application::services::generation::GenerationEvent>(&cfg);
    export::<tt_application::services::generation::AutoRetryConfig>(&cfg);

    // Slash commands.
    export::<super::slash::SlashExecuteRequest>(&cfg);
    export::<tt_application::services::slash_command::ExecuteResponse>(&cfg);
    export::<tt_application::services::slash_command::CommandSpec>(&cfg);

    // Extensions.
    export::<super::extensions::PiExtensionSummary>(&cfg);
    export::<super::extensions::PiExtensionDetail>(&cfg);
    export::<super::extensions::ExtensionsListResponse>(&cfg);
    export::<super::extensions::PiExtensionUpsertRequest>(&cfg);
    export::<super::extensions::PiExtensionToggleRequest>(&cfg);
    export::<super::extensions::PiExtensionDeleteResponse>(&cfg);

    // Interactive state, dice, recall and built-in Pi tools.
    export::<super::interactive::DiceRollRequest>(&cfg);
    export::<super::interactive::DiceRollResponse>(&cfg);
    export::<tt_domain::dice::DiceRollResult>(&cfg);
    export::<super::interactive::ToolsListResponse>(&cfg);
    export::<tt_application::services::pi_tools::PiToolDefinition>(&cfg);
    export::<super::interactive::InteractiveStateQuery>(&cfg);
    export::<super::interactive::WidgetEventsQuery>(&cfg);
    export::<super::interactive::InteractiveStatePatchRequest>(&cfg);
    export::<super::interactive::InteractiveStateRollbackRequest>(&cfg);
    export::<super::interactive::WidgetEventsResponse>(&cfg);
    export::<super::interactive::WidgetEventRecordRequest>(&cfg);
    export::<super::interactive::WidgetEventRecordResponse>(&cfg);
    export::<super::interactive::WidgetEventsConsumeRequest>(&cfg);
    export::<super::interactive::WidgetEventsConsumeResponse>(&cfg);
    export::<super::interactive::ChatRecallRequest>(&cfg);
    export::<super::interactive::ChatRecallResponse>(&cfg);
    export::<super::interactive::WidgetCardsResponse>(&cfg);
    export::<super::interactive::WidgetStateCard>(&cfg);
    export::<super::interactive::WidgetCardBadge>(&cfg);
    export::<super::interactive::WidgetCardRow>(&cfg);
    export::<super::interactive::WidgetCardAction>(&cfg);
    export::<tt_application::services::chat_state_service::ChatInteractiveState>(&cfg);
    export::<tt_application::services::chat_state_service::WidgetEvent>(&cfg);
    export::<tt_application::services::chat_state_service::ReactionMode>(&cfg);
    export::<tt_application::services::chat_state_service::StateSnapshot>(&cfg);
    export::<tt_application::services::chat_recall_service::RecallHit>(&cfg);

    // Connections and secrets.
    export::<super::connections::ConnectionsOverviewResponse>(&cfg);
    export::<super::connections::ActiveConnectionSummary>(&cfg);
    export::<super::connections::ConnectionProfile>(&cfg);
    export::<super::connections::SecretSummary>(&cfg);
    export::<super::connections::ConnectionProfileUpsertRequest>(&cfg);
    export::<super::connections::ConnectionProfileResponse>(&cfg);
    export::<super::connections::QuickSwitchRequest>(&cfg);
    export::<super::connections::ConnectionModelsRequest>(&cfg);
    export::<super::connections::ConnectionModelsResponse>(&cfg);
    export::<super::connections::SecretsListQuery>(&cfg);
    export::<super::connections::SecretsListResponse>(&cfg);
    export::<super::connections::SecretCreateRequest>(&cfg);
    export::<super::connections::SecretCreateResponse>(&cfg);
    export::<super::connections::SecretDeleteResponse>(&cfg);

    // Cold backups and Cherry Studio import.
    export::<super::backups::BackupItem>(&cfg);
    export::<super::backups::BackupsListQuery>(&cfg);
    export::<super::backups::BackupsListResponse>(&cfg);
    export::<super::backups::BackupPreviewQuery>(&cfg);
    export::<super::backups::BackupPreviewMessage>(&cfg);
    export::<super::backups::BackupPreviewResponse>(&cfg);
    export::<super::backups::BackupCreateRequest>(&cfg);
    export::<super::backups::BackupRestoreRequest>(&cfg);
    export::<super::backups::BackupRestoreResponse>(&cfg);
    export::<super::backups::BackupDeleteResponse>(&cfg);
    export::<super::cherry_import::CherryImportRequest>(&cfg);
    export::<super::cherry_import::CherryImportItem>(&cfg);
    export::<super::cherry_import::CherryImportResponse>(&cfg);

    // Multi-client sync frames.
    export::<super::sync_events::ResourceChangeEvent>(&cfg);

    if explicit_dir.is_none() {
        let _ = std::fs::remove_dir_all(&dir);
    }
}
