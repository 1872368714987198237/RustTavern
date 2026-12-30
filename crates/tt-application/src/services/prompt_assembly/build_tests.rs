    use async_trait::async_trait;
    use serde_json::json;

    use super::*;

    /// Four tokens for the wrapper, one per character: predictable budgets.
    struct Chars;

    #[async_trait]
    impl TokenCounter for Chars {
        async fn count(&self, message: &OutgoingMessage) -> usize {
            if message.content.is_empty() {
                0
            } else {
                message.content.chars().count() + 4
            }
        }
    }

    fn assembler() -> PromptAssembler {
        PromptAssembler::new(Arc::new(crate::services::regex_service::BasicMacroExpander), Arc::new(Chars))
    }

    /// SillyTavern's default order, with the user's prompts left out.
    fn settings(extra: serde_json::Value) -> ChatCompletionSettings {
        let base = json!({
            "prompts": [
                { "identifier": "main", "content": "MAIN" },
                { "identifier": "worldInfoBefore", "marker": true },
                { "identifier": "personaDescription", "marker": true },
                { "identifier": "charDescription", "marker": true },
                { "identifier": "charPersonality", "marker": true },
                { "identifier": "scenario", "marker": true },
                { "identifier": "enhanceDefinitions", "content": "ENHANCE" },
                { "identifier": "nsfw", "content": "" },
                { "identifier": "worldInfoAfter", "marker": true },
                { "identifier": "dialogueExamples", "marker": true },
                { "identifier": "chatHistory", "marker": true },
                { "identifier": "jailbreak", "content": "JAIL" },
            ],
            "prompt_order": [{ "character_id": 100001, "order": [
                { "identifier": "main" },
                { "identifier": "worldInfoBefore" },
                { "identifier": "personaDescription" },
                { "identifier": "charDescription" },
                { "identifier": "charPersonality" },
                { "identifier": "scenario" },
                { "identifier": "enhanceDefinitions", "enabled": false },
                { "identifier": "nsfw" },
                { "identifier": "worldInfoAfter" },
                { "identifier": "dialogueExamples" },
                { "identifier": "chatHistory" },
                { "identifier": "jailbreak" },
            ] }],
        });
        let merged = match &extra {
            serde_json::Value::Object(map) => {
                let mut base = base;
                for (key, value) in map {
                    base[key] = value.clone();
                }
                base
            }
            _ => base,
        };
        ChatCompletionSettings::from_documents(Some(&merged), &merged)
    }

    fn history(count: usize) -> Vec<SourceMessage> {
        (0..count)
            .map(|index| SourceMessage {
                role: if index % 2 == 0 { SourceRole::Assistant } else { SourceRole::User },
                content: format!("m{index}"),
                name: Some(if index % 2 == 0 { "Alice".to_string() } else { "Bob".to_string() }),
                ..Default::default()
            })
            .collect()
    }

    fn request(settings: ChatCompletionSettings, messages: Vec<SourceMessage>) -> AssembleRequest {
        AssembleRequest {
            settings,
            generation_type: GenerationType::Normal,
            inputs: PromptInputs {
                char_description: "A doctor".to_string(),
                world_info_before: "sword".to_string(),
                world_info_after: "shield".to_string(),
                persona_description: Some("Bob the user".to_string()),
                persona_in_prompt: true,
                ..Default::default()
            },
            messages,
            examples: Vec::new(),
            extension_prompts: Vec::new(),
            max_context: Some(10_000),
            max_reply: Some(100),
        }
    }

    #[tokio::test]
    async fn the_parts_stand_in_the_orders_slots_with_the_card_filled_in() {
        let prompt = assembler().assemble(&request(settings(json!({})), history(3))).await.unwrap();
        let sources: Vec<&str> = prompt.messages.iter().map(|message| message.source.as_str()).collect();
        assert_eq!(sources, ["main", "worldInfoBefore", "personaDescription", "charDescription", "worldInfoAfter", "newMainChat", "chatHistory-1", "chatHistory-2", "chatHistory-3", "jailbreak"], "the newest message carries the highest number");
        let contents: Vec<&str> = prompt.messages.iter().map(|message| message.content.as_str()).collect();
        assert_eq!(contents, ["MAIN", "sword", "Bob the user", "A doctor", "shield", "[Start a new Chat]", "m0", "m1", "m2", "JAIL"], "the default wi_format is {{0}} itself; empty parts vanish");
        assert_eq!(prompt.parts, ["main", "worldInfoBefore", "personaDescription", "charDescription", "worldInfoAfter", "chatHistory", "jailbreak"]);
        assert_eq!(prompt.history_sent, 3);
        assert_eq!(prompt.token_counts.conversation, 3 * 6);
        assert_eq!(prompt.budget_left, 10_000 - 100 - 3 - prompt.total_tokens as i64);
    }

    #[tokio::test]
    async fn history_is_cut_at_the_budget_from_the_oldest_end() {
        // Mandatory parts: 8 + 9 + 16 + 12 + 10 + 8 + 22 = 85, and 3 for priming. A message is 6.
        // With 106 the three newest fit exactly and the next one does not.
        let mut request = request(settings(json!({})), history(8));
        request.max_context = Some(106);
        request.max_reply = Some(0);
        let prompt = assembler().assemble(&request).await.unwrap();
        assert_eq!(prompt.history_sent, 3, "{:?}", prompt.messages.iter().map(|m| &m.content).collect::<Vec<_>>());
        assert_eq!(prompt.history_dropped, 5);
        assert_eq!(prompt.budget_left, 0);
        let contents: Vec<&str> = prompt.messages.iter().map(|message| message.content.as_str()).collect();
        assert!(contents.ends_with(&["[Start a new Chat]", "m5", "m6", "m7", "JAIL"]), "the new-chat marker leads what fits: {contents:?}");
    }

    #[tokio::test]
    async fn mandatory_parts_that_do_not_fit_are_an_error() {
        let mut request = request(settings(json!({})), history(2));
        request.max_reply = Some(0);
        // The world info before the main prompt is placed first, so it is what fails first.
        request.max_context = Some(11);
        let error = assembler().assemble(&request).await.unwrap_err();
        assert!(matches!(&error, AssemblyError::Budget(BudgetExceeded(id)) if id == "worldInfoBefore"), "{error:?}");
        request.max_context = Some(19);
        let error = assembler().assemble(&request).await.unwrap_err();
        assert!(matches!(&error, AssemblyError::Budget(BudgetExceeded(id)) if id == "main"), "{error:?}");
    }

    #[tokio::test]
    async fn depth_injections_merge_prompts_and_extensions_by_role() {
        let mut base = settings(json!({
            "prompts": [
                { "identifier": "main", "content": "MAIN" },
                { "identifier": "chatHistory", "marker": true },
                { "identifier": "deep", "content": "DEEP", "injection_position": 1, "injection_depth": 1, "injection_order": 50 },
                { "identifier": "deep2", "content": "DEEP2", "injection_position": 1, "injection_depth": 1, "role": "user" },
                { "identifier": "jailbreak", "content": "JAIL" },
            ],
            "prompt_order": [{ "character_id": 100001, "order": [
                { "identifier": "main" }, { "identifier": "chatHistory" }, { "identifier": "deep" }, { "identifier": "deep2" }, { "identifier": "jailbreak" },
            ] }],
        }));
        let mut request = request(base.clone(), history(4));
        request.inputs = PromptInputs::default();
        request.extension_prompts = vec![
            ExtensionPrompt { identifier: "customDepthWI_1_system".to_string(), value: "WI".to_string(), position: 1, depth: Some(1), role: Some(0) },
            ExtensionPrompt { identifier: "customDepthWI_0_user".to_string(), value: "AT END".to_string(), position: 1, depth: Some(0), role: Some(1) },
        ];
        base.prompt_order[0].order.retain(|entry| entry.identifier != "worldInfoBefore" && entry.identifier != "personaDescription" && entry.identifier != "charDescription");
        let prompt = assembler().assemble(&request).await.unwrap();
        let contents: Vec<&str> = prompt.messages.iter().map(|message| message.content.as_str()).collect();
        let roles: Vec<&str> = prompt.messages.iter().map(|message| message.role.as_str()).collect();
        // Depth 0 goes after the newest message; depth 1 before it. The higher order goes first,
        // and each (order, role) pair is its own message; the extension prompt joins order 100.
        assert_eq!(contents, ["MAIN", "[Start a new Chat]", "m0", "m1", "m2", "DEEP", "DEEP2", "WI", "m3", "AT END", "JAIL"], "{contents:?}");
        assert_eq!(roles, ["system", "system", "assistant", "user", "assistant", "system", "user", "system", "user", "user", "system"]);
        assert_eq!(prompt.history_sent, 4, "injections do not count as history");
        assert_eq!(prompt.history_dropped, 0);
    }

    #[tokio::test]
    async fn extension_prompts_go_into_main_and_the_author_note_into_the_chat() {
        let mut request = request(settings(json!({})), history(2));
        request.extension_prompts = vec![
            ExtensionPrompt { identifier: "1_memory".to_string(), value: "SUMMARY".to_string(), position: 2, depth: None, role: Some(0) },
            ExtensionPrompt { identifier: "custom_extra".to_string(), value: "EXTRA".to_string(), position: 0, depth: None, role: Some(0) },
            ExtensionPrompt { identifier: "2_floating_prompt".to_string(), value: "NOTE".to_string(), position: 1, depth: Some(0), role: Some(0) },
        ];
        let prompt = assembler().assemble(&request).await.unwrap();
        let contents: Vec<&str> = prompt.messages.iter().map(|message| message.content.as_str()).collect();
        assert_eq!(contents, ["SUMMARY", "MAIN", "EXTRA", "sword", "Bob the user", "A doctor", "shield", "[Start a new Chat]", "m0", "m1", "NOTE", "JAIL"], "extension prompts sit inside main's slot as messages of their own unless squashed");
    }

    #[tokio::test]
    async fn examples_are_whole_dialogues_or_none_and_names_follow_the_setting() {
        let mut request = request(settings(json!({ "names_behavior": 2 })), vec![history(2)[1].clone()]);
        request.examples = parse_examples("<START>\n{{char}}: Hi.\n{{user}}: Hello.\n<START>\nAlice: Bye.");
        request.extension_prompts = Vec::new();
        let prompt = assembler().assemble(&request).await.unwrap();
        let contents: Vec<&str> = prompt.messages.iter().map(|message| message.content.as_str()).collect();
        assert_eq!(&contents[5..9], ["[Example Chat]", "Hi.", "Hello.", "[Example Chat]"], "{contents:?}");
        assert_eq!(contents[11], "Bob: m1", "names_behavior 2 puts the name in front");
        assert_eq!(prompt.examples_sent, 2);

        // The second dialogue costs 18 + 8 = 26. With 25 tokens left when its turn comes it is left out whole.
        let mut tight = request.clone();
        tight.max_context = Some(prompt.total_tokens + 102);
        let tight = assembler().assemble(&tight).await.unwrap();
        assert_eq!(tight.examples_sent, 1, "{:?}", tight.messages.iter().map(|m| &m.content).collect::<Vec<_>>());
    }

    #[tokio::test]
    async fn impersonate_quiet_and_continue_place_their_control_prompts_last() {
        let mut request = request(settings(json!({})), history(2));
        request.generation_type = GenerationType::Impersonate;
        let prompt = assembler().assemble(&request).await.unwrap();
        let last = prompt.messages.last().unwrap();
        assert_eq!(last.source, "impersonate");
        assert!(last.content.starts_with("[Write your next reply from the point of view of"));

        let mut quiet = request.clone();
        quiet.generation_type = GenerationType::Quiet;
        quiet.inputs.quiet_prompt = Some("Summarize.".to_string());
        let prompt = assembler().assemble(&quiet).await.unwrap();
        assert_eq!(prompt.messages.last().unwrap().content, "Summarize.");

        let mut prefill = request.clone();
        prefill.generation_type = GenerationType::Continue;
        prefill.settings.continue_prefill = true;
        let prompt = assembler().assemble(&prefill).await.unwrap();
        let contents: Vec<&str> = prompt.messages.iter().map(|message| message.content.as_str()).collect();
        assert_eq!(&contents[contents.len() - 3..], ["m0", "JAIL", "m1"], "the newest message becomes the prefill, after the jailbreak");
        assert_eq!(prompt.history_sent, 1);

        let mut nudge = request.clone();
        nudge.generation_type = GenerationType::Continue;
        nudge.inputs.cycle_prompt = Some("m0".to_string());
        let prompt = assembler().assemble(&nudge).await.unwrap();
        let contents: Vec<&str> = prompt.messages.iter().map(|message| message.content.as_str()).collect();
        assert_eq!(&contents[contents.len() - 3..], ["JAIL", "m1", "[Continue your last message without repeating its original content.]"]);
    }

    #[tokio::test]
    async fn overrides_replace_main_and_jailbreak_and_squash_merges_system_runs() {
        let mut request = request(settings(json!({ "squash_system_messages": true })), history(2));
        request.inputs.system_prompt_override = Some("CUSTOM".to_string());
        request.inputs.jailbreak_prompt_override = Some("POST".to_string());
        let prompt = assembler().assemble(&request).await.unwrap();
        let contents: Vec<&str> = prompt.messages.iter().map(|message| message.content.as_str()).collect();
        assert_eq!(contents, ["CUSTOM\nsword\nBob the user\nA doctor\nshield", "[Start a new Chat]", "m0", "m1", "POST"], "{contents:?}");
        assert_eq!(prompt.messages[0].source, "main", "the merged message keeps the first one's identifier");
    }

    #[tokio::test]
    async fn image_attachments_survive_assembly_and_book_their_budget_estimate() {
        let mut messages = history(1);
        messages[0].role = SourceRole::User;
        messages[0].content.clear();
        messages[0].attachments = vec![ChatAttachment {
            id: "img-1".to_string(),
            kind: crate::services::prompt_assembly::AttachmentKind::Image,
            name: "screen.png".to_string(),
            mime_type: "image/png".to_string(),
            data_url: Some("data:image/png;base64,AAAA".to_string()),
            text_content: None,
        }];
        let prompt = assembler().assemble(&request(settings(json!({})), messages)).await.unwrap();
        let sent = prompt.messages.iter().find(|message| message.source.starts_with("chatHistory-")).expect("history message");
        assert!(sent.content.is_empty());
        assert_eq!(sent.attachments.len(), 1);
        assert_eq!(prompt.token_counts.conversation, 512, "the empty text costs nothing; the image books 512");
        assert_eq!(prompt.history_sent, 1);
    }

    #[tokio::test]
    async fn examples_parse_like_the_legacy_parser() {
        let dialogues = parse_examples("<START>\n{{char}}: Hi.\n{{user}}: Hello.\n\n<START>\nAlice: Bye\nno name line");
        assert_eq!(dialogues.len(), 2);
        assert_eq!(dialogues[0].len(), 2);
        assert_eq!(dialogues[0][0].name.as_deref(), Some("{{char}}"));
        assert_eq!(dialogues[1][1].name, None);
        assert!(parse_examples("").is_empty());
    }
