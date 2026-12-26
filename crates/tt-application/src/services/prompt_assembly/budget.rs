//! The token budget and the tree of messages it is spent on.
//!
//! The legacy `ChatCompletion`: a slot per prompt of the order, each holding a
//! `MessageCollection`; the budget is `max context - max reply`, spent as
//! messages are added. Mandatory parts are refused when they do not fit
//! ([`BudgetExceeded`]); the chat history is simply cut where it stops fitting.

use std::collections::BTreeMap;

use async_trait::async_trait;
use serde::Serialize;
use ts_rs::TS;

use super::attachment::ChatAttachment;

/// What a message's tokens are booked as.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CountKind {
    StartChat,
    Prompt,
    Bias,
    Nudge,
    Jailbreak,
    Impersonate,
    Examples,
    Conversation,
}

impl CountKind {
    /// The booking by the prompt's identifier, as the legacy handler did.
    pub fn of(identifier: &str) -> Self {
        match identifier {
            "newMainChat" => Self::StartChat,
            "bias" => Self::Bias,
            "groupNudge" | "continueNudge" => Self::Nudge,
            "jailbreak" => Self::Jailbreak,
            "impersonate" => Self::Impersonate,
            "newChat" | "dialogueExamples" => Self::Examples,
            _ if identifier.starts_with("chatHistory") => Self::Conversation,
            _ => Self::Prompt,
        }
    }
}

/// Tokens by part of the prompt.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, TS)]
pub struct TokenCounts {
    pub start_chat: usize,
    pub prompt: usize,
    pub bias: usize,
    pub nudge: usize,
    pub jailbreak: usize,
    pub impersonate: usize,
    pub examples: usize,
    pub conversation: usize,
}

impl TokenCounts {
    fn add(&mut self, kind: CountKind, tokens: usize) {
        let slot = match kind {
            CountKind::StartChat => &mut self.start_chat,
            CountKind::Prompt => &mut self.prompt,
            CountKind::Bias => &mut self.bias,
            CountKind::Nudge => &mut self.nudge,
            CountKind::Jailbreak => &mut self.jailbreak,
            CountKind::Impersonate => &mut self.impersonate,
            CountKind::Examples => &mut self.examples,
            CountKind::Conversation => &mut self.conversation,
        };
        *slot += tokens;
    }

    fn remove(&mut self, kind: CountKind, tokens: usize) {
        let slot = match kind {
            CountKind::StartChat => &mut self.start_chat,
            CountKind::Prompt => &mut self.prompt,
            CountKind::Bias => &mut self.bias,
            CountKind::Nudge => &mut self.nudge,
            CountKind::Jailbreak => &mut self.jailbreak,
            CountKind::Impersonate => &mut self.impersonate,
            CountKind::Examples => &mut self.examples,
            CountKind::Conversation => &mut self.conversation,
        };
        *slot = slot.saturating_sub(tokens);
    }

    pub fn total(&self) -> usize {
        self.start_chat + self.prompt + self.bias + self.nudge + self.jailbreak + self.impersonate + self.examples + self.conversation
    }
}

/// Counts tokens the way the model will see them.
#[async_trait]
pub trait TokenCounter: Send + Sync {
    /// One message, with the wrapper the API puts around it.
    async fn count(&self, message: &OutgoingMessage) -> usize;

    /// Several messages in one count (the legacy `full` count).
    async fn count_all(&self, messages: &[OutgoingMessage]) -> usize {
        let mut total = 0;
        for message in messages {
            total += self.count(message).await;
        }
        total
    }
}

/// A message as it leaves for the API.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct OutgoingMessage {
    pub role: String,
    pub content: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub name: Option<String>,
    /// Image attachments carried with this message to multimodal providers.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(optional = nullable)]
    pub attachments: Vec<ChatAttachment>,
    /// Which prompt it came from; for the UI and the report, not the API.
    #[serde(skip)]
    pub source: String,
}

/// One message inside the tree.
#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    pub role: String,
    pub content: String,
    pub name: Option<String>,
    pub attachments: Vec<ChatAttachment>,
    pub tokens: usize,
    pub identifier: String,
    pub kind: CountKind,
}

impl Message {
    pub fn new(role: &str, content: impl Into<String>, identifier: impl Into<String>) -> Self {
        let identifier = identifier.into();
        Self {
            role: if role.is_empty() { "system".to_string() } else { role.to_string() },
            content: content.into(),
            name: None,
            attachments: Vec::new(),
            tokens: 0,
            kind: CountKind::of(&identifier),
            identifier,
        }
    }

    /// Nothing to send: the legacy `getChat` skipped these.
    pub fn is_empty(&self) -> bool {
        self.content.is_empty() && self.attachments.is_empty()
    }

    pub fn to_outgoing(&self) -> OutgoingMessage {
        OutgoingMessage {
            role: self.role.clone(),
            content: self.content.clone(),
            name: self.name.clone(),
            attachments: self.attachments.clone(),
            source: self.identifier.clone(),
        }
    }
}

/// The messages one prompt of the order holds.
#[derive(Debug, Clone, PartialEq)]
pub struct MessageCollection {
    pub identifier: String,
    pub messages: Vec<Message>,
}

impl MessageCollection {
    pub fn new(identifier: impl Into<String>) -> Self {
        Self {
            identifier: identifier.into(),
            messages: Vec::new(),
        }
    }

    pub fn with(identifier: impl Into<String>, message: Message) -> Self {
        let mut collection = Self::new(identifier);
        collection.messages.push(message);
        collection
    }

    pub fn tokens(&self) -> usize {
        self.messages.iter().map(|message| message.tokens).sum()
    }

    pub fn push(&mut self, message: Message) {
        self.messages.push(message);
    }
}

/// Where in its collection a message goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Insert {
    Start,
    End,
}

/// A mandatory part did not fit in the context.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("mandatory prompt `{0}` exceeds the context size")]
pub struct BudgetExceeded(pub String);

/// The budgeted tree.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ChatCompletion {
    /// Collections by their index in the order.
    slots: BTreeMap<usize, MessageCollection>,
    /// What was added without a slot, in the order it came.
    tail: Vec<MessageCollection>,
    /// Tokens still free; may go below zero only through [`ChatCompletion::reserve`].
    pub budget: i64,
    pub counts: TokenCounts,
}

impl ChatCompletion {
    pub fn new(max_context: usize, max_reply: usize) -> Self {
        Self {
            budget: max_context as i64 - max_reply as i64,
            ..Default::default()
        }
    }

    fn find(&self, identifier: &str) -> Option<&MessageCollection> {
        self.slots.values().chain(self.tail.iter()).find(|collection| collection.identifier == identifier)
    }

    fn find_mut(&mut self, identifier: &str) -> Option<&mut MessageCollection> {
        self.slots
            .values_mut()
            .chain(self.tail.iter_mut())
            .find(|collection| collection.identifier == identifier)
    }

    /// Every collection, in the order the API will see them.
    pub fn collections(&self) -> impl Iterator<Item = &MessageCollection> {
        self.slots.values().chain(self.tail.iter())
    }

    pub fn into_collections(self) -> Vec<MessageCollection> {
        self.slots.into_values().chain(self.tail).collect()
    }

    pub fn has(&self, identifier: &str) -> bool {
        self.find(identifier).is_some()
    }

    pub fn can_afford(&self, tokens: usize) -> bool {
        self.budget - tokens as i64 >= 0
    }

    pub fn can_afford_all(&self, tokens: impl IntoIterator<Item = usize>) -> bool {
        self.can_afford(tokens.into_iter().sum())
    }

    /// Takes tokens off the budget before anything is added for them.
    pub fn reserve(&mut self, tokens: usize) {
        self.budget -= tokens as i64;
    }

    /// Gives reserved tokens back.
    pub fn free(&mut self, tokens: usize) {
        self.budget += tokens as i64;
    }

    /// Adds a collection at its index in the order (or at the end when
    /// `None`), if it fits.
    pub fn add(&mut self, collection: MessageCollection, position: Option<usize>) -> Result<(), BudgetExceeded> {
        let tokens = collection.tokens();
        if !self.can_afford(tokens) {
            return Err(BudgetExceeded(collection.identifier));
        }
        for message in &collection.messages {
            self.counts.add(message.kind, message.tokens);
        }
        self.budget -= tokens as i64;
        match position {
            Some(index) => {
                self.slots.insert(index, collection);
            }
            None => self.tail.push(collection),
        }
        Ok(())
    }

    /// Adds a message into the collection `identifier` holds; nothing happens
    /// when the message is empty or the collection does not exist.
    pub fn insert(&mut self, message: Message, identifier: &str, position: Insert) -> Result<(), BudgetExceeded> {
        if message.is_empty() {
            return Ok(());
        }
        if !self.can_afford(message.tokens) {
            return Err(BudgetExceeded(message.identifier.clone()));
        }
        let Some(collection) = self.find_mut(identifier) else {
            return Ok(());
        };
        let tokens = message.tokens;
        let kind = message.kind;
        match position {
            Insert::Start => collection.messages.insert(0, message),
            Insert::End => collection.messages.push(message),
        }
        self.book(tokens, kind);
        Ok(())
    }

    pub fn insert_at_start(&mut self, message: Message, identifier: &str) -> Result<(), BudgetExceeded> {
        self.insert(message, identifier, Insert::Start)
    }

    pub fn insert_at_end(&mut self, message: Message, identifier: &str) -> Result<(), BudgetExceeded> {
        self.insert(message, identifier, Insert::End)
    }

    /// Drops the last message of a collection and frees its tokens.
    pub fn remove_last_from(&mut self, identifier: &str) {
        if let Some(collection) = self.find_mut(identifier)
            && let Some(message) = collection.messages.pop()
        {
            self.unbook(message.tokens, message.kind);
        }
    }

    fn book(&mut self, tokens: usize, kind: CountKind) {
        self.budget -= tokens as i64;
        self.counts.add(kind, tokens);
    }

    fn unbook(&mut self, tokens: usize, kind: CountKind) {
        self.budget += tokens as i64;
        self.counts.remove(kind, tokens);
    }

    pub fn total_tokens(&self) -> usize {
        self.collections().map(|collection| collection.tokens()).sum()
    }

    /// The flat list for the API: non-empty messages in order.
    pub fn chat(&self) -> Vec<OutgoingMessage> {
        self.collections()
            .flat_map(|collection| collection.messages.iter())
            .filter(|message| !message.is_empty())
            .map(Message::to_outgoing)
            .collect()
    }

    /// Merges neighbouring system messages that carry no name, as the legacy
    /// `squashSystemMessages` did, except the ones marked to stand alone.
    /// The merged message is counted again as a whole.
    pub async fn squash_system_messages(&mut self, counter: &dyn TokenCounter) {
        const EXCLUDED: [&str; 3] = ["newMainChat", "newChat", "groupNudge"];
        let squashable = |message: &Message| {
            !EXCLUDED.contains(&message.identifier.as_str()) && message.role == "system" && message.name.is_none()
        };
        let mut flat: Vec<Message> = self
            .collections()
            .flat_map(|collection| collection.messages.iter().cloned())
            .filter(|message| !(message.role == "system" && message.is_empty()))
            .collect();
        let before: usize = flat.iter().map(|message| message.tokens).sum();
        let mut squashed: Vec<Message> = Vec::with_capacity(flat.len());
        for message in flat.drain(..) {
            if squashable(&message) && squashed.last().is_some_and(squashable) {
                let last = squashed.last_mut().expect("is_some_and above");
                last.content = format!("{}\n{}", last.content, message.content);
                last.attachments.extend(message.attachments);
                last.tokens = counter.count(&last.to_outgoing()).await;
            } else {
                squashed.push(message);
            }
        }
        let after: usize = squashed.iter().map(|message| message.tokens).sum();
        self.budget += before as i64 - after as i64;
        self.counts = TokenCounts::default();
        for message in &squashed {
            self.counts.add(message.kind, message.tokens);
        }
        self.slots.clear();
        self.tail.clear();
        let mut root = MessageCollection::new("root");
        root.messages = squashed;
        self.tail.push(root);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(role: &str, content: &str, identifier: &str, tokens: usize) -> Message {
        let mut message = Message::new(role, content, identifier);
        message.tokens = tokens;
        message
    }

    #[test]
    fn the_budget_is_spent_and_refused_like_the_legacy_one() {
        let mut completion = ChatCompletion::new(100, 20);
        assert_eq!(completion.budget, 80);
        completion.reserve(3);
        assert_eq!(completion.budget, 77);
        completion
            .add(MessageCollection::with("main", message("system", "Hi", "main", 10)), Some(1))
            .unwrap();
        assert_eq!(completion.budget, 67);
        assert_eq!(completion.counts.prompt, 10);
        assert!(completion.has("main"));

        completion.insert_at_end(message("system", "", "x", 0), "main").unwrap();
        assert_eq!(completion.find("main").unwrap().messages.len(), 1, "empty messages are not inserted");

        let too_big = message("system", "long", "jailbreak", 70);
        assert_eq!(completion.insert_at_end(too_big, "main"), Err(BudgetExceeded("jailbreak".to_string())));
        assert!(completion.can_afford_all([30, 30]));
        assert!(!completion.can_afford_all([30, 40]));

        completion.remove_last_from("main");
        assert_eq!(completion.budget, 77);
        completion.remove_last_from("nothing");
    }

    #[test]
    fn slots_come_in_order_and_the_tail_after_them() {
        let mut completion = ChatCompletion::new(100, 0);
        completion
            .add(MessageCollection::with("chatHistory", message("user", "a", "chatHistory-1", 1)), Some(3))
            .unwrap();
        completion
            .add(MessageCollection::with("main", message("system", "m", "main", 1)), Some(0))
            .unwrap();
        completion
            .add(MessageCollection::with("control", message("user", "c", "impersonate", 1)), None)
            .unwrap();
        let chat = completion.chat();
        let sources: Vec<&str> = chat.iter().map(|message| message.source.as_str()).collect();
        assert_eq!(sources, ["main", "chatHistory-1", "impersonate"]);
        assert_eq!(completion.total_tokens(), 3);
        assert_eq!(completion.counts.impersonate, 1);
        assert_eq!(completion.counts.conversation, 1);
    }

    #[tokio::test]
    async fn squashing_merges_neighbouring_system_messages_and_recounts() {
        let mut completion = ChatCompletion::new(100, 0);
        let mut history = MessageCollection::new("chatHistory");
        history.push(message("system", "a", "newMainChat", 1));
        history.push(message("user", "u", "chatHistory-1", 1));
        completion.add(history, Some(0)).unwrap();
        let mut main = MessageCollection::new("main");
        main.push(message("system", "one", "main", 2));
        main.push(message("system", "two", "worldInfoBefore", 2));
        main.push(message("system", "named", "x", 1));
        main.messages.last_mut().unwrap().name = Some("Bob".to_string());
        completion.add(main, Some(1)).unwrap();
        struct Chars;
        #[async_trait]
        impl TokenCounter for Chars {
            async fn count(&self, message: &OutgoingMessage) -> usize {
                message.content.chars().count()
            }
        }
        completion.squash_system_messages(&Chars).await;
        let chat = completion.chat();
        let contents: Vec<&str> = chat.iter().map(|message| message.content.as_str()).collect();
        assert_eq!(contents, ["a", "u", "one\ntwo", "named"], "the named one and the excluded one stand alone");
        assert_eq!(completion.counts.total(), 1 + 1 + 7 + 1);
        assert_eq!(completion.collections().count(), 1);
    }

    #[test]
    fn kinds_follow_identifiers() {
        assert_eq!(CountKind::of("newMainChat"), CountKind::StartChat);
        assert_eq!(CountKind::of("chatHistory-3"), CountKind::Conversation);
        assert_eq!(CountKind::of("dialogueExamples 0-1"), CountKind::Prompt);
        assert_eq!(CountKind::of("newChat"), CountKind::Examples);
        let message = Message::new("", "x", "main");
        assert_eq!(message.role, "system", "a missing role is system");
    }
}
