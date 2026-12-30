use super::*;

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::json;

use super::MiktikTokenizerRepository;
use tt_ports::repositories::tokenizer_repository::{
    TokenizerRepository, openai_text_token_count,
};

static NEXT_TEMP_CACHE_DIR_ID: AtomicU64 = AtomicU64::new(0);

#[test]
fn every_model_name_resolves_to_the_claude_tokenizer() {
    for model in [
        "claude-3-7-sonnet",
        "gpt-4o",
        "gpt-4.1-mini",
        "gpt-3.5-turbo-0301",
        "o4-mini",
        "gemini-2.0-flash",
        "key/bypass-gemini-3.8-flash",
        "deepseek-chat",
        "llama-3-70b",
        "mistral-large",
        "yi-34b",
        "command-r-plus",
        "",
        "   ",
    ] {
        assert_eq!(
            MiktikTokenizerRepository::canonical_model(model),
            "claude",
            "model '{model}' should use the claude tokenizer"
        );
    }
}

#[tokio::test]
async fn every_model_name_produces_identical_counts() {
    let cache_dir = unique_temp_cache_dir();
    let repository = MiktikTokenizerRepository::new(cache_dir.clone());
    let messages = vec![
        json!({"role": "system", "content": "sys"}),
        json!({"role": "user", "content": "hello 世界"}),
    ];

    let mut counts = Vec::new();
    for model in ["claude-3-7-sonnet", "gpt-4o", "gemini-2.0-flash"] {
        TokenizerRepository::ensure_model_ready(&repository, model)
            .await
            .expect("tokenizer should prepare");
        counts.push(
            TokenizerRepository::count_messages(&repository, model, &messages)
                .expect("token count should succeed"),
        );
    }

    let _ = std::fs::remove_dir_all(cache_dir);
    assert!(counts[0] > 0);
    assert_eq!(counts[0], counts[1]);
    assert_eq!(counts[1], counts[2]);
}

#[test]
fn bundled_claude_payload_is_gzip_compressed() {
    let decoded =
        MiktikTokenizerRepository::decode_claude_payload(super::CLAUDE_JSON_GZIP_BYTES)
            .expect("bundled claude payload should decompress");
    assert!(!decoded.is_empty());
    assert!(decoded.len() > super::CLAUDE_JSON_GZIP_BYTES.len());
}

#[test]
fn web_tokenizer_prompt_uses_claude_prefixes() {
    let messages = vec![
        json!({"role": "system", "content": "sys"}),
        json!({"role": "user", "content": "hello"}),
        json!({"role": "assistant", "content": "world"}),
    ];
    let prompt = MiktikTokenizerRepository::to_web_tokenizer_prompt(&messages);
    assert!(prompt.contains("\n\nHuman: sys"));
    assert!(prompt.contains("\n\nFirst message: hello"));
    assert!(prompt.contains("\n\nAssistant: world"));
}

#[tokio::test]
async fn new_does_not_eagerly_register_a_tokenizer() {
    let cache_dir = unique_temp_cache_dir();
    let repository = MiktikTokenizerRepository::new(cache_dir.clone());

    assert!(!repository.is_model_ready("claude").await);
    let _ = std::fs::remove_dir_all(cache_dir);
}

#[tokio::test]
async fn tokenizer_is_usable_without_network() {
    let cache_dir = unique_temp_cache_dir();
    let repository = MiktikTokenizerRepository::new(cache_dir.clone());
    let messages = vec![json!({"role": "user", "content": "hello world"})];

    TokenizerRepository::ensure_model_ready(&repository, "gemini-2.0-flash")
        .await
        .expect("claude tokenizer should prepare for a gemini model name");
    let count =
        TokenizerRepository::count_messages(&repository, "gemini-2.0-flash", &messages)
            .expect("claude tokenizer should count");

    let _ = std::fs::remove_dir_all(cache_dir);
    assert!(count > 0);
}

#[tokio::test]
async fn tokenizer_materializes_the_cache_file_on_first_use() {
    let cache_dir = unique_temp_cache_dir();
    let repository = MiktikTokenizerRepository::new(cache_dir.clone());
    let messages = vec![json!({"role": "user", "content": "hello world"})];

    TokenizerRepository::ensure_model_ready(&repository, "gpt-4o")
        .await
        .expect("tokenizer should prepare");
    TokenizerRepository::count_messages(&repository, "gpt-4o", &messages)
        .expect("tokenizer should count");

    let cache_path = cache_dir.join(super::CLAUDE_CACHE_FILE_NAME);
    assert!(
        cache_path.exists(),
        "claude tokenizer should be materialized to cache"
    );
    let cached = std::fs::read(&cache_path).expect("cache file should be readable");
    assert_eq!(cached, claude_model_bytes());
    assert!(cache_temp_files(&cache_dir).is_empty());

    let _ = std::fs::remove_dir_all(cache_dir);
}

#[tokio::test]
async fn corrupt_bundled_cache_is_rebuilt() {
    let cache_dir = unique_temp_cache_dir();
    std::fs::create_dir_all(&cache_dir).expect("cache dir should be created");
    std::fs::write(cache_dir.join(super::CLAUDE_CACHE_FILE_NAME), b"not a tokenizer")
        .expect("corrupt cache should be written");

    let repository = MiktikTokenizerRepository::new(cache_dir.clone());

    TokenizerRepository::ensure_model_ready(&repository, "claude")
        .await
        .expect("corrupt bundled cache should be rebuilt");

    let cached = std::fs::read(cache_dir.join(super::CLAUDE_CACHE_FILE_NAME))
        .expect("rebuilt cache should be readable");
    assert_eq!(cached, claude_model_bytes());

    let _ = std::fs::remove_dir_all(cache_dir);
}

#[test]
fn cumulative_prefix_counts_return_empty_without_loading_a_model() {
    let repository = MiktikTokenizerRepository::new(unique_temp_cache_dir());

    let counts = TokenizerRepository::count_system_message_prefixes(
        &repository,
        "missing-model",
        "ignored",
        &[],
        Some(1),
    )
    .expect("empty suffixes should not load a tokenizer");

    assert!(counts.is_empty());
}

#[tokio::test]
async fn cumulative_prefix_estimates_track_individual_messages() {
    let cache_dir = unique_temp_cache_dir();
    let repository = MiktikTokenizerRepository::new(cache_dir.clone());
    let base = "世界设定\n";
    let suffixes = vec![
        "First entry with punctuation!\n".to_string(),
        "第二条目，包含中文。\n".to_string(),
        "  whitespace and emoji: \u{1f642}\n".to_string(),
    ];

    for model in ["claude", "gemini-2.0-flash"] {
        TokenizerRepository::ensure_model_ready(&repository, model)
            .await
            .expect("tokenizer should prepare");
        let actual = TokenizerRepository::count_system_message_prefixes(
            &repository,
            model,
            base,
            &suffixes,
            None,
        )
        .expect("optimized prefix counts should succeed");

        let mut content = base.to_string();
        let expected = suffixes
            .iter()
            .map(|suffix| {
                content.push_str(suffix);
                let messages = vec![json!({ "role": "system", "content": content })];
                TokenizerRepository::count_messages(&repository, model, &messages)
                    .expect("individual system message count should succeed")
            })
            .collect::<Vec<_>>();

        for (estimate, exact) in actual.iter().zip(&expected) {
            let tolerance = exact.div_ceil(20).max(1);
            assert!(
                estimate.abs_diff(*exact) <= tolerance,
                "prefix estimate drifted for {model}: estimate={estimate}, exact={exact}"
            );
        }
    }

    let _ = std::fs::remove_dir_all(cache_dir);
}

#[tokio::test]
async fn cumulative_prefix_estimates_track_boundary_corpus() {
    let cache_dir = unique_temp_cache_dir();
    let repository = MiktikTokenizerRepository::new(cache_dir.clone());
    TokenizerRepository::ensure_model_ready(&repository, "claude")
        .await
        .expect("tokenizer should prepare");
    let fragments = [
        "",
        "a",
        "bc",
        "  ",
        "\n",
        " \n ",
        "punctuation!?",
        "世界",
        "设定。",
        "\u{1f642}",
        "e\u{301}",
        "<|not-a-special-token|>",
    ];

    for base_index in 0..fragments.len() {
        let base = fragments[..=base_index].concat();
        let suffixes = (0..32)
            .map(|index| fragments[(base_index + index + 1) % fragments.len()].to_string())
            .collect::<Vec<_>>();
        let actual = TokenizerRepository::count_system_message_prefixes(
            &repository,
            "claude",
            &base,
            &suffixes,
            None,
        )
        .expect("incremental prefix counts should succeed");

        let mut content = base.clone();
        let expected = suffixes
            .iter()
            .map(|suffix| {
                content.push_str(suffix);
                TokenizerRepository::count_messages(
                    &repository,
                    "claude",
                    &[json!({ "role": "system", "content": content })],
                )
                .expect("complete prefix count should succeed")
            })
            .collect::<Vec<_>>();

        for (estimate, exact) in actual.iter().zip(&expected) {
            assert!(
                estimate.abs_diff(*exact) <= 1,
                "prefix estimate drifted at base {base_index}: estimate={estimate}, exact={exact}"
            );
        }
    }

    let _ = std::fs::remove_dir_all(cache_dir);
}

#[tokio::test]
async fn cumulative_prefix_counts_preserve_stop_at_fill() {
    let cache_dir = unique_temp_cache_dir();
    let repository = MiktikTokenizerRepository::new(cache_dir.clone());
    let suffixes = vec![
        "short\n".to_string(),
        "a considerably longer second entry\n".to_string(),
        "this entry must not need to be tokenized\n".to_string(),
    ];

    TokenizerRepository::ensure_model_ready(&repository, "claude")
        .await
        .expect("tokenizer should prepare");
    let full_counts = TokenizerRepository::count_system_message_prefixes(
        &repository,
        "claude",
        "base\n",
        &suffixes,
        None,
    )
    .expect("full prefix counts should succeed");
    let stop_at = openai_text_token_count(full_counts[1]);

    let stopped_counts = TokenizerRepository::count_system_message_prefixes(
        &repository,
        "claude",
        "base\n",
        &suffixes,
        Some(stop_at),
    )
    .expect("stopped prefix counts should succeed");

    let _ = std::fs::remove_dir_all(cache_dir);
    assert_eq!(
        stopped_counts,
        vec![full_counts[0], full_counts[1], full_counts[1]],
        "stop/fill semantics changed"
    );
}

#[tokio::test]
async fn cumulative_prefix_estimates_stay_close_on_large_world_info() {
    let cache_dir = unique_temp_cache_dir();
    let repository = MiktikTokenizerRepository::new(cache_dir.clone());
    let base =
        "Stable world context with ordinary text, punctuation, and spacing.\n".repeat(120);
    let suffixes = (0..32)
        .map(|index| format!("Entry {index}: 世界设定 with details, spaces, and emoji 🙂.\n"))
        .collect::<Vec<_>>();

    TokenizerRepository::ensure_model_ready(&repository, "claude")
        .await
        .expect("tokenizer should prepare");

    let mut content = base.clone();
    let exact_counts = suffixes
        .iter()
        .map(|suffix| {
            content.push_str(suffix);
            TokenizerRepository::count_messages(
                &repository,
                "claude",
                &[json!({ "role": "system", "content": content })],
            )
            .expect("complete prefix count should succeed")
        })
        .collect::<Vec<_>>();
    let estimated_counts = TokenizerRepository::count_system_message_prefixes(
        &repository,
        "claude",
        &base,
        &suffixes,
        None,
    )
    .expect("cumulative prefix estimates should succeed");

    for (estimate, exact) in estimated_counts.iter().zip(&exact_counts) {
        let tolerance = exact.div_ceil(20).max(1);
        assert!(
            estimate.abs_diff(*exact) <= tolerance,
            "large world-info estimate drifted: estimate={estimate}, exact={exact}"
        );
    }

    let stop_at = openai_text_token_count(estimated_counts[20]);
    let stop_index = estimated_counts
        .iter()
        .position(|&count| openai_text_token_count(count) >= stop_at)
        .expect("estimates should reach the selected threshold");

    let stopped_counts = TokenizerRepository::count_system_message_prefixes(
        &repository,
        "claude",
        &base,
        &suffixes,
        Some(stop_at),
    )
    .expect("stopped prefix estimates should succeed");

    let mut expected_stopped_counts = estimated_counts;
    let terminal_count = expected_stopped_counts[stop_index];
    expected_stopped_counts[stop_index..].fill(terminal_count);

    let _ = std::fs::remove_dir_all(cache_dir);
    assert_eq!(stopped_counts, expected_stopped_counts);
}

fn unique_temp_cache_dir() -> PathBuf {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock should be after unix epoch")
        .as_nanos();
    let sequence = NEXT_TEMP_CACHE_DIR_ID.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!(
        "rusttavern-tokenizer-test-{}-{nonce}-{sequence}",
        std::process::id()
    ))
}

fn claude_model_bytes() -> Vec<u8> {
    MiktikTokenizerRepository::decode_claude_payload(super::CLAUDE_JSON_GZIP_BYTES)
        .expect("bundled claude payload should decode")
}

fn cache_temp_files(cache_dir: &std::path::Path) -> Vec<PathBuf> {
    std::fs::read_dir(cache_dir)
        .expect("cache dir should be readable")
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.ends_with(".tmp"))
        })
        .collect()
}
