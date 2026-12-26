//! The first batch of slash commands: what each one is called, what it
//! takes, and how it is treated.
//!
//! Names, aliases, arguments and help follow the legacy registrations in
//! `slash-commands.js` and `variables.js`. `/del`, `/pin`, `/unpin` and `/add`
//! have no legacy counterpart: their definitions are RustTavern's own (the
//! plan's first batch lists them) and are marked below.

use serde::Serialize;
use ts_rs::TS;

use super::parser::CommandShape;

/// Why a command exists; the `GET /slash/commands` grouping.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum Purpose {
    /// Showing, hiding and pinning messages.
    Visibility,
    /// Changing the chat's messages or prompt.
    Editing,
    /// Adding messages and running the model.
    Sending,
    /// Running the script itself.
    Flow,
    /// Local and global variables.
    Variables,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ArgType {
    String,
    Number,
    Boolean,
    /// `3` or `1-5`.
    Range,
    VariableName,
    /// `{: … :}`.
    Closure,
    /// A command as text, or a closure.
    Subcommand,
}

impl ArgType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::String => "string",
            Self::Number => "number",
            Self::Boolean => "boolean",
            Self::Range => "range",
            Self::VariableName => "variable_name",
            Self::Closure => "closure",
            Self::Subcommand => "subcommand",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
pub struct NamedSpec {
    pub name: &'static str,
    pub help: &'static str,
    #[serde(rename = "type")]
    pub kind: ArgType,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    #[ts(optional = nullable)]
    pub required: bool,
    /// Other names the command reads the same argument under.
    #[serde(skip_serializing_if = "<[&str]>::is_empty")]
    #[ts(optional = nullable)]
    pub aliases: &'static [&'static str],
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub default: Option<&'static str>,
    #[serde(skip_serializing_if = "<[&str]>::is_empty")]
    #[ts(optional = nullable)]
    pub enum_values: &'static [&'static str],
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
pub struct UnnamedSpec {
    pub name: &'static str,
    pub help: &'static str,
    #[serde(rename = "type")]
    pub kind: ArgType,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    #[ts(optional = nullable)]
    pub required: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
pub struct CommandSpec {
    pub name: &'static str,
    #[serde(skip_serializing_if = "<[&str]>::is_empty")]
    #[ts(optional = nullable)]
    pub aliases: &'static [&'static str],
    pub purpose: Purpose,
    pub help: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub returns: Option<&'static str>,
    pub named: &'static [NamedSpec],
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub unnamed: Option<UnnamedSpec>,
    /// Runs when found in a message's text as the message lands.
    pub embedded: bool,
    /// RustTavern's own command, not a legacy one.
    pub own: bool,
    #[serde(skip)]
    pub shape: CommandShape,
}

const fn text(name: &'static str, help: &'static str) -> NamedSpec {
    NamedSpec { name, help, kind: ArgType::String, required: false, aliases: &[], default: None, enum_values: &[] }
}

const fn number(name: &'static str, help: &'static str, default: Option<&'static str>) -> NamedSpec {
    NamedSpec { name, help, kind: ArgType::Number, required: false, aliases: &[], default, enum_values: &[] }
}

const fn boolean(name: &'static str, help: &'static str, default: &'static str) -> NamedSpec {
    NamedSpec { name, help, kind: ArgType::Boolean, required: false, aliases: &[], default: Some(default), enum_values: &[] }
}

const fn choice(name: &'static str, help: &'static str, kind: ArgType, default: Option<&'static str>, values: &'static [&'static str]) -> NamedSpec {
    NamedSpec { name, help, kind, required: false, aliases: &[], default, enum_values: values }
}

const fn at() -> NamedSpec {
    number("at", "position to insert the message at (0-based). Negative values count from the end: -1 is right before the last message. Default: the end.", None)
}

const fn compact() -> NamedSpec {
    boolean("compact", "use the compact layout", "false")
}

const fn name_filter(help: &'static str) -> NamedSpec {
    text("name", help)
}

const fn index_or_range() -> Option<UnnamedSpec> {
    Some(UnnamedSpec { name: "id", help: "message index (starts with 0) or range; the last message when not given", kind: ArgType::Range, required: false })
}

const AWAIT: NamedSpec = boolean("await", "whether to wait for the triggered generation before continuing", "false");
const RETURN: NamedSpec = choice(
    "return",
    "how the result is provided: none (default) or text",
    ArgType::String,
    Some("none"),
    &["none", "text"],
);

/// The commands, in the order the reference lists them.
pub const COMMANDS: &[CommandSpec] = &[
    // Visibility.
    CommandSpec {
        name: "hide",
        aliases: &[],
        purpose: Purpose::Visibility,
        help: "Hides a chat message from the prompt.",
        returns: None,
        named: &[name_filter("only hide messages from a certain character or persona"), text("id", "the same as the unnamed argument")],
        unnamed: index_or_range(),
        embedded: true,
        own: false,
        shape: CommandShape::empty(),
    },
    CommandSpec {
        name: "unhide",
        aliases: &[],
        purpose: Purpose::Visibility,
        help: "Unhides a message from the prompt.",
        returns: None,
        named: &[name_filter("only unhide messages from a certain character or persona"), text("id", "the same as the unnamed argument")],
        unnamed: index_or_range(),
        embedded: true,
        own: false,
        shape: CommandShape::empty(),
    },
    CommandSpec {
        name: "pin",
        aliases: &[],
        purpose: Purpose::Visibility,
        help: "Pins messages (extra.isPinned = true). The prompt side of pinning is not implemented yet.",
        returns: None,
        named: &[name_filter("only pin messages from a certain character or persona"), text("id", "the same as the unnamed argument")],
        unnamed: index_or_range(),
        embedded: true,
        own: true,
        shape: CommandShape::empty(),
    },
    CommandSpec {
        name: "unpin",
        aliases: &[],
        purpose: Purpose::Visibility,
        help: "Unpins messages (extra.isPinned = false).",
        returns: None,
        named: &[name_filter("only unpin messages from a certain character or persona"), text("id", "the same as the unnamed argument")],
        unnamed: index_or_range(),
        embedded: true,
        own: true,
        shape: CommandShape::empty(),
    },
    // Editing.
    CommandSpec {
        name: "del",
        aliases: &[],
        purpose: Purpose::Editing,
        help: "Deletes messages by index or range; the last message when not given.",
        returns: None,
        named: &[name_filter("only delete messages from a certain character or persona"), text("id", "the same as the unnamed argument")],
        unnamed: index_or_range(),
        embedded: false,
        own: true,
        shape: CommandShape::empty(),
    },
    CommandSpec {
        name: "add",
        aliases: &[],
        purpose: Purpose::Editing,
        help: "Adds a message with an explicit role (user, character or narrator) without generating.",
        returns: Some("the text of the added message when return=text"),
        named: &[
            choice("role", "who the message is from", ArgType::String, Some("character"), &["user", "character", "narrator"]),
            text("name", "display name; the user's or the character's name when not given"),
            at(),
            compact(),
            RETURN,
        ],
        unnamed: Some(UnnamedSpec { name: "text", help: "the message", kind: ArgType::String, required: true }),
        embedded: false,
        own: true,
        shape: CommandShape { raw_quotes: true, ..CommandShape::empty() },
    },
    CommandSpec {
        name: "inject",
        aliases: &[],
        purpose: Purpose::Editing,
        help: "Injects a text into the prompt for the current chat (chat_metadata.script_injects). An empty text removes the injection. Returns the injection ID.",
        returns: Some("injection ID"),
        named: &[
            text("id", "injection ID; generated when not given"),
            choice("position", "injection position", ArgType::String, Some("after"), &["before", "after", "chat", "none"]),
            number("depth", "injection depth for in-chat injections", Some("4")),
            boolean("scan", "include the injection in World Info scans", "false"),
            choice("role", "role for in-chat injections", ArgType::String, Some("system"), &["system", "user", "assistant"]),
            boolean("ephemeral", "remove the injection after the next generation", "false"),
            NamedSpec { name: "filter", help: "a closure; the injection only applies when it returns true", kind: ArgType::Closure, required: false, aliases: &[], default: None, enum_values: &[] },
        ],
        unnamed: Some(UnnamedSpec { name: "text", help: "the text to inject", kind: ArgType::String, required: false }),
        embedded: true,
        own: false,
        shape: CommandShape::empty(),
    },
    // Sending.
    CommandSpec {
        name: "send",
        aliases: &[],
        purpose: Purpose::Sending,
        help: "Adds a user message to the chat log without triggering a generation.",
        returns: Some("the text of the sent message when return=text"),
        named: &[compact(), at(), text("name", "display name (default: the user)"), RETURN],
        unnamed: Some(UnnamedSpec { name: "text", help: "the message", kind: ArgType::String, required: true }),
        embedded: false,
        own: false,
        shape: CommandShape { raw_quotes: true, ..CommandShape::empty() },
    },
    CommandSpec {
        name: "sendas",
        aliases: &[],
        purpose: Purpose::Sending,
        help: "Sends a message as a specific character (name=). Uses the character avatar if the character exists.",
        returns: Some("the text of the sent message when return=text"),
        named: &[
            NamedSpec { name: "name", help: "character name", kind: ArgType::String, required: true, aliases: &[], default: None, enum_values: &[] },
            text("avatar", "character whose avatar to use"),
            compact(),
            at(),
            RETURN,
        ],
        unnamed: Some(UnnamedSpec { name: "text", help: "the message", kind: ArgType::String, required: true }),
        embedded: false,
        own: false,
        shape: CommandShape { raw_quotes: true, ..CommandShape::empty() },
    },
    CommandSpec {
        name: "sys",
        aliases: &["nar"],
        purpose: Purpose::Sending,
        help: "Sends a system/narrator message; name= overrides the narrator's name.",
        returns: Some("the text of the sent message when return=text"),
        named: &[compact(), at(), text("name", "custom display name for this narrator message"), RETURN],
        unnamed: Some(UnnamedSpec { name: "text", help: "the message", kind: ArgType::String, required: true }),
        embedded: false,
        own: false,
        shape: CommandShape { raw_quotes: true, ..CommandShape::empty() },
    },
    CommandSpec {
        name: "impersonate",
        aliases: &["imp"],
        purpose: Purpose::Sending,
        help: "Generates a message as the user. The optional prompt tells the model what to write.",
        returns: None,
        named: &[AWAIT],
        unnamed: Some(UnnamedSpec { name: "prompt", help: "the instruction for the impersonated user message", kind: ArgType::String, required: false }),
        embedded: false,
        own: false,
        shape: CommandShape::empty(),
    },
    CommandSpec {
        name: "trigger",
        aliases: &[],
        purpose: Purpose::Sending,
        help: "Triggers a message generation.",
        returns: None,
        named: &[AWAIT],
        unnamed: Some(UnnamedSpec { name: "member", help: "group member index or name (group chats only)", kind: ArgType::String, required: false }),
        embedded: false,
        own: false,
        shape: CommandShape::empty(),
    },
    CommandSpec {
        name: "stop",
        aliases: &["generate-stop", "cancel"],
        purpose: Purpose::Sending,
        help: "Stops the generation and any streaming if it is currently running.",
        returns: Some("true/false, whether the generation was running and got stopped"),
        named: &[],
        unnamed: None,
        embedded: false,
        own: false,
        shape: CommandShape::empty(),
    },
    // Flow.
    CommandSpec {
        name: "abort",
        aliases: &[],
        purpose: Purpose::Flow,
        help: "Aborts the slash command batch execution.",
        returns: None,
        named: &[boolean("quiet", "suppress the toast about the /abort call", "true")],
        unnamed: Some(UnnamedSpec { name: "reason", help: "the reason for aborting", kind: ArgType::String, required: false }),
        embedded: false,
        own: false,
        shape: CommandShape::empty(),
    },
    CommandSpec {
        name: "if",
        aliases: &[],
        purpose: Purpose::Flow,
        help: "Compares left with right; runs the closure or command when true, else= when not.",
        returns: Some("result of the executed command (\"then\" or \"else\")"),
        named: &[
            NamedSpec { name: "left", help: "left operand", kind: ArgType::String, required: true, aliases: &["a", "first", "x"], default: None, enum_values: &[] },
            NamedSpec { name: "right", help: "right operand", kind: ArgType::String, required: false, aliases: &["b", "second", "y"], default: None, enum_values: &[] },
            choice(
                "rule",
                "comparison rule",
                ArgType::String,
                Some("eq"),
                &["eq", "neq", "in", "nin", "gt", "gte", "lt", "lte", "not"],
            ),
            NamedSpec { name: "else", help: "command to execute if not true", kind: ArgType::Subcommand, required: false, aliases: &[], default: None, enum_values: &[] },
        ],
        unnamed: Some(UnnamedSpec { name: "command", help: "command to execute if true: a closure {: … :} or a quoted command", kind: ArgType::Subcommand, required: true }),
        embedded: true,
        own: false,
        shape: CommandShape { split_unnamed: true, ..CommandShape::empty() },
    },
    CommandSpec {
        name: "echo",
        aliases: &[],
        purpose: Purpose::Flow,
        help: "Shows a toast message and passes the text down the pipe.",
        returns: Some("the text"),
        named: &[
            text("title", "title of the toast message"),
            choice("severity", "severity level of the toast message", ArgType::String, Some("info"), &["info", "warning", "error", "success"]),
            number("timeout", "time in milliseconds to display the toast", None),
            number("extendedTimeout", "time in milliseconds to keep it after a hover", None),
            boolean("preventDuplicates", "do not show the same toast twice", "false"),
            text("cssClass", "CSS class of the toast"),
            boolean("escapeHtml", "escape HTML in the text (default true)", "true"),
            boolean("awaitDismissal", "wait until the toast is dismissed before continuing", "false"),
            NamedSpec { name: "onClick", help: "a closure to run when the toast is clicked", kind: ArgType::Closure, required: false, aliases: &[], default: None, enum_values: &[] },
            text("color", "background color of the toast"),
        ],
        unnamed: Some(UnnamedSpec { name: "text", help: "the text", kind: ArgType::String, required: true }),
        embedded: true,
        own: false,
        shape: CommandShape { raw_quotes: true, ..CommandShape::empty() },
    },
    // Variables.
    CommandSpec {
        name: "setvar",
        aliases: &["setchatvar"],
        purpose: Purpose::Variables,
        help: "Sets a local (chat) variable and passes the value down the pipe.",
        returns: Some("the set variable value"),
        named: &[
            NamedSpec { name: "key", help: "variable name", kind: ArgType::VariableName, required: true, aliases: &["name"], default: None, enum_values: &[] },
            choice("index", "list index (a number) or object key", ArgType::String, None, &[]),
            choice("as", "type of the value when index is used", ArgType::String, Some("string"), &["string", "number", "int", "float", "bool", "null"]),
        ],
        unnamed: Some(UnnamedSpec { name: "value", help: "the value", kind: ArgType::String, required: true }),
        embedded: true,
        own: false,
        shape: CommandShape::empty(),
    },
    CommandSpec {
        name: "getvar",
        aliases: &["getchatvar"],
        purpose: Purpose::Variables,
        help: "Gets a local (chat) variable and passes it down the pipe.",
        returns: Some("the variable value"),
        named: &[
            NamedSpec { name: "key", help: "variable name", kind: ArgType::VariableName, required: false, aliases: &[], default: None, enum_values: &[] },
            choice("index", "list index (a number) or object key", ArgType::String, None, &[]),
        ],
        unnamed: Some(UnnamedSpec { name: "key", help: "variable name", kind: ArgType::VariableName, required: false }),
        embedded: true,
        own: false,
        shape: CommandShape::empty(),
    },
    CommandSpec {
        name: "setglobalvar",
        aliases: &[],
        purpose: Purpose::Variables,
        help: "Sets a global variable and passes the value down the pipe.",
        returns: Some("the set global variable value"),
        named: &[
            NamedSpec { name: "key", help: "variable name", kind: ArgType::VariableName, required: true, aliases: &["name"], default: None, enum_values: &[] },
            choice("index", "list index (a number) or object key", ArgType::String, None, &[]),
            choice("as", "type of the value when index is used", ArgType::String, Some("string"), &["string", "number", "int", "float", "bool", "null"]),
        ],
        unnamed: Some(UnnamedSpec { name: "value", help: "the value", kind: ArgType::String, required: true }),
        embedded: true,
        own: false,
        shape: CommandShape::empty(),
    },
    CommandSpec {
        name: "getglobalvar",
        aliases: &[],
        purpose: Purpose::Variables,
        help: "Gets a global variable and passes it down the pipe.",
        returns: Some("global variable value"),
        named: &[
            NamedSpec { name: "key", help: "variable name", kind: ArgType::VariableName, required: false, aliases: &[], default: None, enum_values: &[] },
            choice("index", "list index (a number) or object key", ArgType::String, None, &[]),
        ],
        unnamed: Some(UnnamedSpec { name: "key", help: "variable name", kind: ArgType::VariableName, required: false }),
        embedded: true,
        own: false,
        shape: CommandShape::empty(),
    },
];

/// Finds a command by name or alias.
pub fn lookup(name: &str) -> Option<&'static CommandSpec> {
    COMMANDS.iter().find(|command| command.name == name || command.aliases.contains(&name))
}

/// The parser's view: how `name`'s arguments are split; `None` for an unknown command.
pub fn shape_of(name: &str) -> Option<CommandShape> {
    lookup(name).map(|command| command.shape)
}

/// Whether `name` may run from a message's text as the message lands.
pub fn embedded_allowed(name: &str) -> bool {
    lookup(name).is_some_and(|command| command.embedded)
}
