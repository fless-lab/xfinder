// src/llm/mod.rs
// Module pour l'intégration des LLMs (Groq, etc.)

pub mod groq;

pub use groq::{GroqClient, GroqConfig};
