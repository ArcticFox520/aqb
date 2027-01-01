//! AI provider and OpenAI-compatible protocol adapters.

mod client;
mod probe;
mod prompt;

pub use client::OpenAiCompatibleClient;
pub use prompt::DefaultPromptBuilder;
