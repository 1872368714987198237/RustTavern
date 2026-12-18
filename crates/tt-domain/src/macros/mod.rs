//! The macro engine: `{{…}}` in text, expanded from a snapshot of the facts.
//!
//! What a macro may see lives in [`MacroEnv`]: names, the character card,
//! the chat, the clock and the variables. The caller collects those before
//! expanding and keeps what the variable macros changed afterwards; the
//! engine itself does no I/O. The macros and their behaviour are the legacy
//! frontend's, so presets and cards written for it work here.
//!
//! - [`syntax`] finds calls and reads their parts;
//! - [`eval`] walks the text and keeps the legacy order of evaluation;
//! - [`builtin`] is the list of macros;
//! - [`time_format`] and [`roll`] serve the time and dice macros.

mod builtin;
pub mod env;
mod eval;
mod roll;
mod syntax;
mod time_format;

pub use env::{
    CharacterFacts, ChatFacts, ChatMessageFacts, MacroEnv, MacroNames, PersonaFacts, Scope,
    SystemFacts, VariableValue, Variables, format_js_number, js_number,
};
pub use eval::{expand, expand_with, trim_dedent};

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::*;

    /// A scene with a little of everything.
    fn scene() -> MacroEnv {
        let mut env = MacroEnv {
            names: MacroNames {
                user: "Bob".to_string(),
                character: "Alice".to_string(),
                ..Default::default()
            },
            ..Default::default()
        };
        env.character.description = "a doctor".to_string();
        env.character.mes_examples_raw = "<START>\n{{char}}: Hello.\n<START>\n{{user}}: Hi.".to_string();
        env.now = Some(chrono::Local.with_ymd_and_hms(2025, 9, 4, 15, 5, 9).unwrap());
        env
    }

    #[test]
    fn a_card_greeting_expands_the_way_the_legacy_frontend_did() {
        let mut env = scene();
        let text = "{{char}} greets {{user}}: \"Welcome.\" It is {{time}} on {{weekday}}.\n{{// a note for the author}}\n{{if::{{getvar::missing}}::no{{else}}yes}}";
        let out = expand(text, &mut env);
        assert_eq!(
            out,
            "Alice greets Bob: \"Welcome.\" It is 15:05 on Thursday.\n\nyes",
            "the comment goes; the newlines around it stay"
        );
    }

    #[test]
    fn examples_are_reexpanded_like_the_legacy_engine_does_not() {
        // `{{mesExamples}}` yields the examples as written; macros inside
        // them are expanded only where the result is expanded again.
        let mut env = scene();
        let out = expand("{{mesExamples}}", &mut env);
        assert_eq!(out, "<START>\n{{char}}: Hello.\n<START>\n{{user}}: Hi.\n");
        assert_eq!(expand(&out, &mut env), "<START>\nAlice: Hello.\n<START>\nBob: Hi.\n");
    }

    #[test]
    fn variables_set_in_one_place_are_seen_in_the_next() {
        let mut env = scene();
        let out = expand("{{setvar::count::0}}{{incvar::count}}{{incvar::count}}={{getvar::count}}", &mut env);
        assert_eq!(out, "12=2");
        assert_eq!(env.variables.get(Scope::Local, "count"), VariableValue::Number(2.0));
    }
}
