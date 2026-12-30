use super::*;

pub(crate) fn format_response_readable(
    response: &Value,
) -> String {
    if response.get("choices").is_some() {
        return format_openai_response(response);
    }
    if response.get("output").is_some() {
        return format_responses_output(response);
    }
    if response.get("content").is_some() {
        return format_claude_response(response);
    }
    if response.get("candidates").is_some() {
        return format_gemini_response(response);
    }
    "<response unavailable>".to_string()
}

fn format_openai_response(response: &Value) -> String {
    let Some(choices) = response.get("choices") else {
        return "<choices unavailable>".to_string();
    };
    let Some(choices) = choices.as_array() else {
        return "<choices invalid: expected array>".to_string();
    };

    let mut out = String::new();
    for (index, choice) in choices.iter().enumerate() {
        let Some(message) = choice.get("message").and_then(Value::as_object) else {
            out.push_str("[invalid_choice index=");
            out.push_str(&index.to_string());
            out.push_str(": missing message]\n\n");
            continue;
        };
        append_message(&mut out, message);
        out.push_str("\n\n");
    }
    trim_readable(out)
}

fn format_responses_output(response: &Value) -> String {
    let Some(output) = response.get("output") else {
        return "<output unavailable>".to_string();
    };
    let Some(items) = output.as_array() else {
        return "<output invalid: expected array>".to_string();
    };

    let mut out = String::new();
    for item in items {
        let Some(object) = item.as_object() else {
            out.push_str("[invalid_output_item: expected object]\n\n");
            continue;
        };
        match object.get("type").and_then(Value::as_str) {
            Some("message") => {
                out.push_str("[message");
                append_header_attr(&mut out, "id", object.get("id"));
                append_header_attr(&mut out, "status", object.get("status"));
                out.push_str("]\n");
                let has_reasoning = append_reasoning_value(
                    &mut out,
                    "reasoning",
                    object.get("reasoning_content"),
                    false,
                );
                if has_reasoning && content_has_displayable_value(object.get("content")) {
                    begin_block(&mut out);
                    out.push_str("[content]\n");
                }
                append_message_content(&mut out, object.get("content"));
            }
            Some("function_call") => append_function_call_item(&mut out, object),
            Some("function_call_output") | Some("function_result") => {
                append_function_result_item(&mut out, object)
            }
            Some(kind @ ("reasoning" | "thinking")) => {
                append_reasoning_part(&mut out, kind, object)
            }
            Some(kind) => {
                out.push('[');
                out.push_str(kind);
                out.push_str("]\n");
                append_block_json(&mut out, item);
            }
            None => {
                out.push_str("[invalid_output_item: missing type]\n");
                append_block_json(&mut out, item);
            }
        }
        out.push_str("\n\n");
    }
    trim_readable(out)
}

fn format_claude_response(response: &Value) -> String {
    let mut out = String::new();
    out.push_str("[assistant]\n");
    append_message_content(&mut out, response.get("content"));
    trim_readable(out)
}

fn format_gemini_response(response: &Value) -> String {
    let Some(candidates) = response.get("candidates") else {
        return "<candidates unavailable>".to_string();
    };
    let Some(candidates) = candidates.as_array() else {
        return "<candidates invalid: expected array>".to_string();
    };

    let mut out = String::new();
    for (index, candidate) in candidates.iter().enumerate() {
        out.push_str("[candidate ");
        out.push_str(&index.to_string());
        out.push_str("]\n");
        if let Some(parts) = candidate
            .get("content")
            .and_then(|content| content.get("parts"))
            .and_then(Value::as_array)
        {
            for part in parts {
                append_gemini_part(&mut out, part);
            }
        } else {
            out.push_str("[invalid_candidate: missing content.parts]");
        }
        out.push_str("\n\n");
    }
    trim_readable(out)
}
