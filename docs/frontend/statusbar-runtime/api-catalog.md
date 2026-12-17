# Status-bar runtime: API catalog

Names and signatures of the API that Tavern-Helper (酒馆助手) 4.9.3 exposes to scripts,
extracted from the type declarations it ships (`@types/**/*.d.ts`). It is the compatibility
target of the native runtime: a status bar written for Tavern-Helper should run unchanged.

- Source of truth for semantics: the declarations themselves, in the live install at
  `~/tauritavern-termux-arm64/data/default-user/extensions/JS-Slash-Runner/@types/`
  (read only; the extension is distributed under the Aladdin Free Public License 9 —
  read it as a specification, never copy its code).
- This file lists names and signatures only; JSDoc, examples and overloads are dropped.
  Regenerate with `node scripts/statusbar-api-catalog.mjs`.
- `@types/function/*` are host functions; `@types/iframe/*` is what a rendered iframe
  additionally sees (events, exported namespaces, script folders).

## `@types/function/audio.d.ts`
### Functions

- `playAudio(type: 'bgm' | 'ambient', audio: AudioWithOptionalTitle): void`
- `pauseAudio(type: 'bgm' | 'ambient'): void`
- `getAudioList(type: 'bgm' | 'ambient'): Audio[]`
- `replaceAudioList(type: 'bgm' | 'ambient', audio_list: AudioWithOptionalTitle[]): void`
- `appendAudioList(type: 'bgm' | 'ambient', audio_list: AudioWithOptionalTitle[]): void`
- `getAudioSettings(type: 'bgm' | 'ambient'): AudioSettings`
- `setAudioSettings(type: 'bgm' | 'ambient', settings: Partial<AudioSettings>): void`
- `getCurrentAudio(type: 'bgm' | 'ambient'): CurrentAudio`

### Types

- `Audio` = { `title`, `url` }
- `AudioWithOptionalTitle` = { `title`, `url` }
- `AudioSettings` = { `enabled`, `mode`, `muted`, `volume` }
- `CurrentAudio` = { `src`, `title`, `playing`, `progress` }


## `@types/function/builtin.d.ts`
### Constants

- `builtin: { addOneMessage: ( mes: Record<string, any>, options?: { type?: string; insertAfter?: number; scroll?: boolean; insertBefore?: number; forceId?: number; showSwipes?: boolean; }, ) => void`


## `@types/function/character.d.ts`
### Functions

- `getCharacterNames(): string[]`
- `getCharacterIds(): string[]`
- `getCurrentCharacterName(): string | null`
- `getCurrentCharacterId(): string | null`
- `createCharacter(character_name: Exclude<string, 'current'>, character?: TypeFest.PartialDeep<Character>,): Promise<boolean>`
- `createOrReplaceCharacter(character_name: Exclude<string, 'current'>, character?: TypeFest.PartialDeep<Character>, options?: ReplaceCharacterOptions,): Promise<boolean>`
- `deleteCharacter(character_name: TypeFest.LiteralUnion<'current', string>, options?: { delete_chats?: boolean },): Promise<boolean>`
- `getCharacter(character_name: TypeFest.LiteralUnion<'current', string>): Promise<Character>`
- `replaceCharacter(character_name: Exclude<string, 'current'>, character: TypeFest.PartialDeep<Character>, options?: ReplaceCharacterOptions,): Promise<void>`
- `updateCharacterWith(character_name: TypeFest.LiteralUnion<'current', string>, updater: CharacterUpdater,): Promise<Character>`

### Types

- `Character` = { `avatar`, `version`, `creator`, `creator_notes`, `worldbook`, `description`, `first_messages`, `extensions` }
- `ReplaceCharacterOptions` = { `render` }
- `CharacterUpdater` = ((character: Character) => Character) | ((character: Character) => Promise<Character>)


## `@types/function/chat_message.d.ts`
### Functions

- `getChatMessages(range: string | number, { role, hide_state, include_swipes }?: Omit<GetChatMessagesOption, 'include_swipes'> & { include_swipes?: false },): ChatMessage[]`
- `getChatMessages(range: string | number, { role, hide_state, include_swipes }?: Omit<GetChatMessagesOption, 'include_swipes'> & { include_swipes?: true },): ChatMessageSwiped[]`
- `getChatMessages(range: string | number, { role, hide_state, include_swipes }?: GetChatMessagesOption,): (ChatMessage | ChatMessageSwiped)[]`
- `setChatMessages(chat_messages: Array<{ message_id: number } & (Partial<ChatMessage> | Partial<ChatMessageSwiped>)>, { refresh }?: SetChatMessagesOption,): Promise<void>`
- `createChatMessages(chat_messages: ChatMessageCreating[], { insert_before, refresh }?: CreateChatMessagesOption,): Promise<void>`
- `deleteChatMessages(message_ids: number[], { refresh }?: SetChatMessagesOption): Promise<void>`
- `rotateChatMessages(begin: number, middle: number, end: number, { refresh }?: SetChatMessagesOption,): Promise<void>`

### Types

- `ChatMessage` = { `message_id`, `name`, `role`, `is_hidden`, `message`, `data`, `extra` }
- `ChatMessageSwiped` = { `message_id`, `name`, `role`, `is_hidden`, `swipe_id`, `swipes`, `swipes_data`, `swipes_info` }
- `GetChatMessagesOption` = { `role`, `hide_state`, `include_swipes` }
- `SetChatMessagesOption` = { `refresh` }
- `ChatMessageCreating` = { `name`, `role`, `is_hidden`, `message`, `data`, `extra` }
- `CreateChatMessagesOption` = SetChatMessagesOption & { insert_at?: number | 'end'; insert_before?: number | 'end'; }


## `@types/function/displayed_message.d.ts`
### Functions

- `retrieveDisplayedMessage(message_id: number): JQuery<HTMLDivElement>`
- `formatAsDisplayedMessage(text: string, { message_id }?: FormatAsDisplayedMessageOption): string`
- `refreshOneMessage(message_id: number, $mes?: JQuery): Promise<void>`

### Types

- `FormatAsDisplayedMessageOption` = { `message_id` }


## `@types/function/extension.d.ts`
### Functions

- `isAdmin(): boolean`
- `getTavernHelperExtensionId(): string`
- `getExtensionType(extension_id: string): 'local' | 'global' | 'system' | null`
- `getExtensionInstallationInfo(extension_id: string): Promise<ExtensionInstallationInfo | null>`
- `isInstalledExtension(extension_id: string): boolean`
- `installExtension(url: string, type: 'local' | 'global'): Promise<Response>`
- `uninstallExtension(extension_id: string): Promise<Response>`
- `reinstallExtension(extension_id: string): Promise<Response>`
- `updateExtension(extension_id: string): Promise<Response>`

### Types

- `ExtensionInstallationInfo` = { `current_branch_name`, `current_commit_hash`, `is_up_to_date`, `remote_url` }


## `@types/function/generate.d.ts`
### Functions

- `getProxyPresetNames(): string[]`
- `generate(config: GenerateConfig): Promise<string | GenerateToolCallResult>`
- `generateRaw(config: GenerateRawConfig): Promise<string | GenerateToolCallResult>`
- `getModelList(custom_api: { apiurl: string; key?: string }): Promise<string[]>`
- `stopGenerationById(generation_id: string): boolean`
- `stopAllGeneration(): boolean`

### Constants

- `placeholder_prompt_default_order: PlaceholderPrompt[]`
- `builtin_prompt_default_order: PlaceholderPrompt[]`

### Types

- `GenerateConfig` = { `preset_name`, `generation_id`, `user_input`, `image`, `should_stream`, `should_silence`, `overrides`, `injects`, `max_chat_history`, `custom_api`, `tools`, `tool_choice`, `json_schema` }
- `GenerateRawConfig` = GenerateConfig & { ordered_prompts?: (PlaceholderPrompt | RolePrompt)[]; }
- `PlaceholderPrompt` = | 'world_info_before' | 'persona_description' | 'char_description' | 'char_personality' | 'scenario' | 'world_info_after' | 'dialogue_examples' | 'chat_history' | 'user_input'
- `RolePrompt` = { `role`, `content`, `image` }
- `Overrides` = { `world_info_before`, `persona_description`, `char_description`, `char_personality`, `scenario`, `world_info_after`, `dialogue_examples`, `chat_history` }
- `CustomApiConfig` = { `proxy_preset`, `apiurl`, `key`, `model`, `source`, `max_tokens`, `temperature`, `frequency_penalty`, `presence_penalty`, `top_p`, `top_k`, `custom_include_body`, `custom_exclude_body`, `custom_include_headers` }
- `JsonSchema` = { `name`, `description`, `value`, `strict` }
- `ToolFunction` = { `name`, `description`, `parameters` }
- `ToolDefinition` = { `type`, `function` }
- `ToolChoice` = 'auto' | 'required' | 'none' | 'any' | { type: 'function'; function: { name: string } }
- `GenerateToolCallResult` = { `content`, `tool_calls`, `reasoning_signature` }
- `BuiltinPrompt` = | 'world_info_before' | 'persona_description' | 'char_description' | 'char_personality' | 'scenario' | 'world_info_after' | 'dialogue_examples' | 'chat_history' | 'user_input'


## `@types/function/global.d.ts`
### Functions

- `initializeGlobal(global: TypeFest.LiteralUnion<'Mvu', string>, value: any): void`
- `waitGlobalInitialized<T>(global: TypeFest.LiteralUnion<'Mvu', string>): Promise<T>`


## `@types/function/import_raw.d.ts`
### Functions

- `importRawCharacter(filename: string, content: Blob): Promise<Response>`
- `importRawChat(filename: string, content: string): Promise<Response>`
- `importRawPreset(filename: string, content: string): Promise<boolean>`
- `importRawWorldbook(filename: string, content: string): Promise<Response>`
- `importRawTavernRegex(filename: string, content: string): boolean`


## `@types/function/index.d.ts`
### Interfaces

- interface `Window`: `TavernHelper`


## `@types/function/inject.d.ts`
### Functions

- `injectPrompts(prompts: InjectionPrompt[], options?: injectPromptsOptions): { uninject: () => void }`
- `uninjectPrompts(ids: string[]): void`

### Types

- `InjectionPrompt` = { id: string; position: 'in_chat' | 'none'; depth: number; role: 'system' | 'assistant' | 'user'; content: string; filter?: (() => boolean) | (() => Promise<boolean>)
- `injectPromptsOptions` = { `once` }


## `@types/function/lorebook.d.ts`
### Functions

- `getLorebookSettings(): LorebookSettings`
- `setLorebookSettings(settings: Partial<LorebookSettings>): void`
- `getLorebooks(): string[]`
- `deleteLorebook(lorebook: string): Promise<boolean>`
- `createLorebook(lorebook: string): Promise<boolean>`
- `getCharLorebooks({ name, type }?: GetCharLorebooksOption): CharLorebooks`
- `getCurrentCharPrimaryLorebook(): string | null`
- `setCurrentCharLorebooks(lorebooks: Partial<CharLorebooks>): Promise<void>`
- `getChatLorebook(): string | null`
- `setChatLorebook(lorebook: string | null): Promise<void>`
- `getOrCreateChatLorebook(lorebook?: string): Promise<string>`

### Types

- `LorebookSettings` = { `selected_global_lorebooks`, `scan_depth`, `context_percentage`, `budget_cap`, `min_activations`, `max_depth`, `max_recursion_steps`, `insertion_strategy`, `include_names`, `recursive`, `case_sensitive`, `match_whole_words`, `use_group_scoring`, `overflow_al
- `CharLorebooks` = { `primary`, `additional` }
- `GetCharLorebooksOption` = { `name`, `type` }


## `@types/function/lorebook_entry.d.ts`
### Functions

- `getLorebookEntries(lorebook: string): Promise<LorebookEntry[]>`
- `replaceLorebookEntries(lorebook: string, entries: Partial<LorebookEntry>[]): Promise<void>`
- `updateLorebookEntriesWith(lorebook: string, updater: LorebookEntriesUpdater): Promise<LorebookEntry[]>`
- `setLorebookEntries(lorebook: string, entries: Array<Pick<LorebookEntry, 'uid'> & Partial<LorebookEntry>>,): Promise<LorebookEntry[]>`
- `createLorebookEntries(lorebook: string, entries: Partial<LorebookEntry>[],): Promise<{ entries: LorebookEntry[]`
- `deleteLorebookEntries(lorebook: string, uids: number[],): Promise<{ entries: LorebookEntry[]`

### Types

- `LorebookEntry` = { `uid`, `display_index`, `comment`, `enabled`, `type`, `position`, `depth`, `order`, `probability`, `keys`, `logic`, `filters`, `scan_depth`, `case_sensitive`, `match_whole_words`, `use_group_scoring`, `automation_id`, `exclude_recursion`, `prevent_recursion`
- `GetLorebookEntriesOption` = { `filter` }
- `LorebookEntriesUpdater` = | ((entries: LorebookEntry[]) => Partial<LorebookEntry>[]) | ((entries: LorebookEntry[]) => Promise<Partial<LorebookEntry>[]>)


## `@types/function/macro_like.d.ts`
### Functions

- `registerMacroLike(regex: RegExp, replace: (context: MacroLikeContext, substring: string, ...args: any[]) => string,): RegisterMacroLikeReturn`
- `unregisterMacroLike(regex: RegExp): void`

### Types

- `MacroLikeContext` = { `message_id`, `role` }
- `RegisterMacroLikeReturn` = { unregister: () => void


## `@types/function/persona.d.ts`
### Functions

- `getPersonaNames(): string[]`
- `getPersonaIds(): string[]`
- `getCurrentPersonaName(): string | null`
- `getCurrentPersonaId(): string | null`
- `getPersonaAvatarPath(persona_id?: TypeFest.LiteralUnion<'current', string>): string | null`
- `getPersona(persona_id: TypeFest.LiteralUnion<'current', string>): Persona`
- `createPersona(persona_name: Exclude<string, 'current'>, persona?: TypeFest.PartialDeep<Persona>, options?: ReplacePersonaOptions,): Promise<boolean>`
- `createOrReplacePersona(persona_name: Exclude<string, 'current'>, persona?: TypeFest.PartialDeep<Persona>, options?: ReplacePersonaOptions,): Promise<boolean>`
- `deletePersona(persona_id: TypeFest.LiteralUnion<'current', string>): Promise<boolean>`
- `replacePersona(persona_id: TypeFest.LiteralUnion<'current', string>, persona: TypeFest.PartialDeep<Persona>, options?: ReplacePersonaOptions,): Promise<void>`
- `updatePersonaWith(persona_id: TypeFest.LiteralUnion<'current', string>, updater: PersonaUpdater, options?: ReplacePersonaOptions,): Promise<Persona>`

### Types

- `PersonaConnection` = { `type`, `id` }
- `Persona` = { `avatar_id`, `avatar`, `name`, `title`, `description`, `position`, `depth`, `role`, `lorebook`, `connections`, `is_default` }
- `ReplacePersonaOptions` = { `render` }
- `PersonaUpdater` = ((persona: Persona) => Persona) | ((persona: Persona) => Promise<Persona>)


## `@types/function/preset.d.ts`
### Functions

- `isPresetNormalPrompt(prompt: PresetPrompt): prompt is PresetNormalPrompt`
- `isPresetSystemPrompt(prompt: PresetPrompt): prompt is PresetSystemPrompt`
- `isPresetPlaceholderPrompt(prompt: PresetPrompt): prompt is PresetPlaceholderPrompt`
- `getPresetNames(): string[]`
- `getLoadedPresetName(): string`
- `loadPreset(preset_name: Exclude<string, 'in_use'>): boolean`
- `getPreset(preset_name: TypeFest.LiteralUnion<'in_use', string>): Preset`
- `createPreset(preset_name: Exclude<string, 'in_use'>, preset?: Preset): Promise<boolean>`
- `createOrReplacePreset(preset_name: TypeFest.LiteralUnion<'in_use', string>, preset?: Preset, { render }?: ReplacePresetOptions,): Promise<boolean>`
- `deletePreset(preset_name: Exclude<string, 'in_use'>): Promise<boolean>`
- `renamePreset(preset_name: Exclude<string, 'in_use'>, new_name: string): Promise<boolean>`
- `replacePreset(preset_name: TypeFest.LiteralUnion<'in_use', string>, preset: Preset, { render }?: ReplacePresetOptions,): Promise<void>`
- `updatePresetWith(preset_name: TypeFest.LiteralUnion<'in_use', string>, updater: PresetUpdater, { render }?: ReplacePresetOptions,): Promise<Preset>`
- `setPreset(preset_name: TypeFest.LiteralUnion<'in_use', string>, preset: TypeFest.PartialDeep<Preset>, { render }?: ReplacePresetOptions,): Promise<Preset>`

### Constants

- `default_preset: Preset`

### Types

- `Preset` = { `settings`, `prompts`, `prompts_unused`, `extensions` }
- `PresetPrompt` = { `id`, `name`, `enabled`, `position`, `role`, `content`, `extra` }
- `PresetNormalPrompt` = TypeFest.SetRequired<{ id: string } & Omit<PresetPrompt, 'id'>, 'position' | 'content'>
- `PresetSystemPrompt` = TypeFest.SetRequired< { id: 'main' | 'nsfw' | 'jailbreak' | 'enhanceDefinitions' } & Omit<PresetPrompt, 'id' | 'position'>, 'content' >
- `PresetPlaceholderPrompt` = TypeFest.SetRequired< { id: | 'worldInfoBefore' | 'personaDescription' | 'charDescription' | 'charPersonality' | 'scenario' | 'worldInfoAfter' | 'dialogueExamples' | 'chatHistory'; } & Omit<PresetPrompt, 'id' | 'content'>, 'position' >
- `ReplacePresetOptions` = { `render` }
- `PresetUpdater` = ((preset: Preset) => Preset) | ((preset: Preset) => Promise<Preset>)


## `@types/function/raw_character.d.ts`
### Functions

- `getCharData(name: TypeFest.LiteralUnion<'current', string>): SillyTavern.v1CharData | null`
- `getCharAvatarPath(name: TypeFest.LiteralUnion<'current', string>): string | null`
- `getChatHistoryBrief(name: TypeFest.LiteralUnion<'current', string>, allowAvatar?: boolean,): Promise<any[] | null>`
- `getChatHistoryDetail(data: any[], isGroupChat?: boolean): Promise<Record<string, any> | null>`

### Classes

- class `RawCharacter`: `constructor`, `getCardData`, `getAvatarId`, `getRegexScripts`, `getCharacterBook`, `getWorldName`


## `@types/function/script.d.ts`
### Functions

- `getAllEnabledScriptButtons(): { [script_id: string]: { button_id: string`
- `getScriptTrees(option: ScriptTreesOptions): ScriptTree[]`
- `replaceScriptTrees(script_trees: TypeFest.PartialDeep<ScriptTree>[], option: ScriptTreesOptions): void`
- `updateScriptTreesWith(updater: (script_trees: ScriptTree[]) => TypeFest.PartialDeep<ScriptTree>[], option: ScriptTreesOptions,): ScriptTree[]`
- `updateScriptTreesWith(updater: (script_trees: ScriptTree[]) => Promise<TypeFest.PartialDeep<ScriptTree>[]>, option: ScriptTreesOptions,): Promise<ScriptTree[]>`

### Types

- `ScriptButton` = { `name`, `visible` }
- `Script` = { `type`, `enabled`, `name`, `id`, `content`, `info`, `button`, `data`, `export_with` }
- `ScriptFolder` = { `type`, `enabled`, `name`, `id`, `icon`, `color`, `scripts` }
- `ScriptTree` = Script | ScriptFolder
- `ScriptTreesOptions` = { `type` }


## `@types/function/slash.d.ts`
### Functions

- `triggerSlash(command: string): Promise<string>`


## `@types/function/tavern_regex.d.ts`
### Functions

- `formatAsTavernRegexedString(text: string, source: 'user_input' | 'ai_output' | 'slash_command' | 'world_info' | 'reasoning', destination: 'display' | 'prompt', { depth, character_name }?: FormatAsTavernRegexedStringOption,): string`
- `isCharacterTavernRegexesEnabled(): boolean`
- `getTavernRegexes(option: TavernRegexOption): TavernRegex[]`
- `replaceTavernRegexes(regexes: TavernRegex[], option: TavernRegexOption): Promise<void>`
- `updateTavernRegexesWith(updater: TavernRegexUpdater, option: TavernRegexOption,): Promise<TavernRegex[]>`

### Types

- `FormatAsTavernRegexedStringOption` = { `depth`, `character_name` }
- `TavernRegex` = { `id`, `script_name`, `enabled`, `scope`, `find_regex`, `replace_string`, `trim_strings`, `source`, `destination`, `run_on_edit`, `min_depth`, `max_depth` }
- `TavernRegexOptionGlobal` = { `type` }
- `TavernRegexOptionCharacter` = { `type`, `name` }
- `TavernRegexOptionPreset` = { `type`, `name` }
- `TavernRegexOption` = TavernRegexOptionGlobal | TavernRegexOptionCharacter | TavernRegexOptionPreset
- `ReplaceTavernRegexesOption` = { `scope` }
- `TavernRegexUpdater` = | ((regexes: TavernRegex[]) => TavernRegex[]) | ((regexes: TavernRegex[]) => Promise<TavernRegex[]>)


## `@types/function/util.d.ts`
### Functions

- `substitudeMacros(text: string): string`
- `getLastMessageId(): number`
- `errorCatched<T extends any[], U>(fn: (...args: T) => U): (...args: T) => U`
- `getMessageId(iframe_name: string): number`


## `@types/function/variables.d.ts`
### Functions

- `getVariables(option: VariableOption): Record<string, any>`
- `replaceVariables(variables: Record<string, any>, option: VariableOption): void`
- `updateVariablesWith(updater: (variables: Record<string, any>) => Record<string, any>, option: VariableOption,): Record<string, any>`
- `updateVariablesWith(updater: (variables: Record<string, any>) => Promise<Record<string, any>>, option: VariableOption,): Promise<Record<string, any>>`
- `insertOrAssignVariables(variables: Record<string, any>, option: VariableOption): Record<string, any>`
- `insertVariables(variables: Record<string, any>, option: VariableOption): Record<string, any>`
- `deleteVariable(variable_path: string, option: VariableOption,): { variables: Record<string, any>`
- `registerVariableSchema(schema: z.ZodType<any>, option: { type: 'global' | 'preset' | 'character' | 'chat' | 'message' },): void`

### Types

- `VariableOptionNormal` = { `type` }
- `VariableOptionCharacter` = { `type` }
- `VariableOptionMessage` = { `type`, `message_id` }
- `VariableOptionScript` = { `type`, `script_id` }
- `VariableOptionExtension` = { `type`, `extension_id` }
- `VariableOption` = VariableOptionNormal | VariableOptionCharacter | VariableOptionMessage | VariableOptionScript | VariableOptionExtension


## `@types/function/version.d.ts`
### Functions

- `getTavernHelperVersion(): string`
- `getTavernVersion(): string`


## `@types/function/worldbook.d.ts`
### Functions

- `getWorldbookNames(): string[]`
- `getGlobalWorldbookNames(): string[]`
- `rebindGlobalWorldbooks(worldbook_names: string[]): Promise<void>`
- `getCharWorldbookNames(character_name: TypeFest.LiteralUnion<'current' | string>): CharWorldbooks`
- `rebindCharWorldbooks(character_name: 'current', char_worldbooks: CharWorldbooks): Promise<void>`
- `getChatWorldbookName(chat_name: 'current'): string | null`
- `rebindChatWorldbook(chat_name: 'current', worldbook_name: string): Promise<void>`
- `getOrCreateChatWorldbook(chat_name: 'current', worldbook_name?: string): Promise<string>`
- `getWorldbook(worldbook_name: string): Promise<WorldbookEntry[]>`
- `createWorldbook(worldbook_name: string, worldbook?: WorldbookEntry[]): Promise<boolean>`
- `createOrReplaceWorldbook(worldbook_name: string, worldbook?: TypeFest.PartialDeep<WorldbookEntry>[], { render }?: ReplaceWorldbookOptions,): Promise<boolean>`
- `deleteWorldbook(worldbook_name: string): Promise<boolean>`
- `replaceWorldbook(worldbook_name: string, worldbook: TypeFest.PartialDeep<WorldbookEntry>[], { render }?: ReplaceWorldbookOptions,): Promise<void>`
- `updateWorldbookWith(worldbook_name: string, updater: WorldbookUpdater, { render }?: ReplaceWorldbookOptions,): Promise<WorldbookEntry[]>`
- `createWorldbookEntries(worldbook_name: string, new_entries: TypeFest.PartialDeep<WorldbookEntry>[], { render }?: ReplaceWorldbookOptions,): Promise<{ worldbook: WorldbookEntry[]`
- `deleteWorldbookEntries(worldbook_name: string, predicate: (entry: WorldbookEntry) => boolean, { render }?: ReplaceWorldbookOptions,): Promise<{ worldbook: WorldbookEntry[]`

### Interfaces

- interface `ReplaceWorldbookOptions`: `render`

### Types

- `CharWorldbooks` = { `primary`, `additional` }
- `WorldbookEntry` = { `uid`, `name`, `enabled`, `strategy`, `position`, `content`, `probability`, `recursion`, `effect`, `extra` }
- `WorldbookUpdater` = | ((worldbook: WorldbookEntry[]) => TypeFest.PartialDeep<WorldbookEntry>[]) | ((worldbook: WorldbookEntry[]) => Promise<TypeFest.PartialDeep<WorldbookEntry>[]>)


## `@types/iframe/event.d.ts`
### Functions

- `eventOn<T extends EventType>(event_type: T, listener: ListenerType[T]): EventOnReturn`
- `eventOnButton<T extends EventType>(event_type: T, listener: ListenerType[T]): void`
- `eventMakeLast<T extends EventType>(event_type: T, listener: ListenerType[T]): EventOnReturn`
- `eventMakeFirst<T extends EventType>(event_type: T, listener: ListenerType[T]): EventOnReturn`
- `eventOnce<T extends EventType>(event_type: T, listener: ListenerType[T]): EventOnReturn`
- `eventEmit<T extends EventType>(event_type: T, ...data: Parameters<ListenerType[T]>): Promise<void>`
- `eventEmitAndWait<T extends EventType>(event_type: T, ...data: Parameters<ListenerType[T]>): void`
- `eventRemoveListener<T extends EventType>(event_type: T, listener: ListenerType[T]): void`
- `eventClearEvent(event_type: EventType): void`
- `eventClearListener(listener: Function): void`
- `eventClearAll(): void`

### Constants

- `iframe_events: { `MESSAGE_IFRAME_RENDER_STARTED`, `MESSAGE_IFRAME_RENDER_ENDED`, `GENERATION_STARTED`, `STREAM_TOKEN_RECEIVED_FULLY`, `STREAM_TOKEN_RECEIVED_INCREMENTALLY`, `GENERATION_ENDED` }`
- `tavern_events: { `APP_READY`, `EXTRAS_CONNECTED`, `MESSAGE_SWIPED`, `MESSAGE_SENT`, `MESSAGE_RECEIVED`, `MESSAGE_EDITED`, `MESSAGE_DELETED`, `MESSAGE_UPDATED`, `MESSAGE_FILE_EMBEDDED`, `MESSAGE_REASONING_EDITED`, `MESSAGE_REASONING_DELETED`, `MESSAGE_SWIPE_DELETED`, `MORE_ME`

### Interfaces

- interface `ListenerType`: 

### Types

- `EventType` = IframeEventType | TavernEventType | string
- `EventOnReturn` = { stop: () => void
- `IframeEventType` = (typeof iframe_events)[keyof typeof iframe_events]
- `TavernEventType` = (typeof tavern_events)[keyof typeof tavern_events]


## `@types/iframe/exported.ejstemplate.d.ts`
### Constants

- `EjsTemplate: { evaltemplate: (code: string, context?: Record<string, any>, options?: Record<string, any>) => Promise<string>`

### Types

- `EjsTemplate.Features` = { `enabled`, `generate_enabled`, `generate_loader_enabled`, `inject_loader_enabled`, `render_enabled`, `render_loader_enabled`, `code_blocks_enabled`, `raw_message_evaluation_enabled`, `filter_message_enabled`, `depth_limit`, `autosave_enabled`, `preload_world

### Namespaces

- `EjsTemplate`


## `@types/iframe/exported.mvu.d.ts`
### Constants

- `Mvu: { events: { VARIABLE_INITIALIZED: 'mag_variable_initiailized'; VARIABLE_UPDATE_STARTED: 'mag_variable_update_started'; COMMAND_PARSED: 'mag_command_parsed'; VARIABLE_UPDATE_ENDED: 'mag_variable_update_ended'; BEFORE_MESSAGE_UPDATE: 'mag_before_message_update';`

### Interfaces

- interface `ListenerType`: 

### Types

- `Mvu.MvuData` = { `initialized_lorebooks`, `stat_data` }
- `Mvu.CommandInfo` = SetCommandInfo | InsertCommandInfo | DeleteCommandInfo | AddCommandInfo | MoveCommandInfo
- `Mvu.SetCommandInfo` = { `type`, `full_match`, `args`, `reason` }
- `Mvu.InsertCommandInfo` = { `type`, `full_match`, `args`, `reason` }
- `Mvu.DeleteCommandInfo` = { `type`, `full_match`, `args`, `reason` }
- `Mvu.AddCommandInfo` = { `type`, `full_match`, `args`, `reason` }
- `Mvu.MoveCommandInfo` = { `type`, `full_match`, `args`, `reason` }

### Namespaces

- `Mvu`


## `@types/iframe/exported.sillytavern.d.ts`
### Constants

- `SillyTavern: { readonly accountStorage: any; readonly chat: Array<SillyTavern.ChatMessage>; readonly characters: SillyTavern.v1CharData[]; readonly groups: any; readonly name1: string; readonly name2: string; readonly characterId: string; readonly groupId: string; readonly`

### Types

- `SillyTavern.ChatMessage` = { `name`, `is_user`, `is_system`, `mes`, `swipe_id`, `swipes`, `swipe_info`, `extra`, `variables` }
- `SillyTavern.SendingMessage` = { `role`, `content`, `tool_call_id`, `tool_calls` }
- `SillyTavern.FlattenedWorldInfoEntry` = { `uid`, `displayIndex`, `comment`, `disable`, `constant`, `selective`, `key`, `selectiveLogic`, `keysecondary`, `scanDepth`, `vectorized`, `position`, `role`, `depth`, `order`, `content`, `useProbability`, `probability`, `excludeRecursion`, `preventRecursion`
- `SillyTavern.v1CharData` = { `name`, `description`, `personality`, `scenario`, `first_mes`, `mes_example`, `creatorcomment`, `tags`, `talkativeness`, `fav`, `create_date`, `data`, `chat`, `avatar`, `json_data`, `shallow` }
- `SillyTavern.v2CharData` = { `name`, `description`, `character_version`, `personality`, `scenario`, `first_mes`, `mes_example`, `creator_notes`, `tags`, `system_prompt`, `post_history_instructions`, `creator`, `alternate_greetings`, `character_book`, `extensions` }
- `SillyTavern.v2WorldInfoBook` = { `name`, `entries` }
- `SillyTavern.v2DataWorldInfoEntry` = { `keys`, `secondary_keys`, `comment`, `content`, `constant`, `selective`, `insertion_order`, `enabled`, `position`, `extensions`, `id` }
- `SillyTavern.v2DataWorldInfoEntryExtensionInfos` = { `position`, `exclude_recursion`, `probability`, `useProbability`, `depth`, `selectiveLogic`, `group`, `group_override`, `group_weight`, `prevent_recursion`, `delay_until_recursion`, `scan_depth`, `match_whole_words`, `use_group_scoring`, `case_sensitive`, `a
- `SillyTavern.v2CharDataExtensionInfos` = { `talkativeness`, `fav`, `world`, `depth_prompt`, `regex_scripts`, `pygmalion_id`, `github_repo`, `source_url`, `chub`, `risuai`, `sd_character_prompt` }
- `SillyTavern.RegexScriptData` = { `id`, `scriptName`, `findRegex`, `replaceString`, `trimStrings`, `placement`, `disabled`, `markdownOnly`, `promptOnly`, `runOnEdit`, `substituteRegex`, `minDepth`, `maxDepth` }
- `SillyTavern.PopupOptions` = { okButton?: string | boolean; cancelButton?: string | boolean; rows?: number; wide?: boolean; wider?: boolean; large?: boolean; transparent?: boolean; allowHorizontalScrolling?: boolean; allowVerticalScrolling?: boolean; leftAlign?: boolean; animation?: 'slow
- `SillyTavern.CustomPopupButton` = { text: string; result?: number; classes?: string[] | string; action?: () => void
- `SillyTavern.CustomPopupInput` = { `id`, `label`, `tooltip`, `defaultState`, `type` }

### Namespaces

- `SillyTavern`


## `@types/iframe/exported.tavernhelper.d.ts`
### Constants

- `TavernHelper: typeof window.TavernHelper`


## `@types/iframe/script.d.ts`
### Functions

- `getButtonEvent(button_name: string): string`
- `getScriptButtons(): ScriptButton[]`
- `replaceScriptButtons(buttons: ScriptButton[]): void`
- `updateScriptButtonsWith(updater: (buttons: ScriptButton[]) => ScriptButton[]): ScriptButton[]`
- `updateScriptButtonsWith(updater: (buttons: ScriptButton[]) => Promise<ScriptButton[]>,): Promise<ScriptButton[]>`
- `appendInexistentScriptButtons(buttons: ScriptButton[]): void`
- `getScriptName(): string`
- `getScriptInfo(): string`
- `replaceScriptInfo(info: string): void`


## `@types/iframe/util.d.ts`
### Functions

- `reloadIframe(): void`
- `getIframeName(): string`
- `getCurrentMessageId(): number`
- `getScriptId(): string`


## `@types/iframe/variables.d.ts`
### Functions

- `getAllVariables(): Record<string, any>`

