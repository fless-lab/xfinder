// src/llm/groq.rs
// Client pour l'API Groq (LLM ultra-rapide) avec streaming

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader};
use std::path::Path;

const GROQ_API_URL: &str = "https://api.groq.com/openai/v1/chat/completions";

/// Configuration Groq (chargée depuis config/groq.toml)
#[derive(Debug, Clone, Deserialize)]
pub struct GroqConfig {
    pub api_key: String,
    pub model: String,
    pub max_tokens: Option<u32>,
    pub temperature: Option<f32>,
}

#[derive(Debug, Deserialize)]
struct GroqConfigFile {
    groq: GroqConfig,
}

impl GroqConfig {
    /// Charge la config depuis config/groq.toml
    pub fn load() -> Result<Self> {
        let config_path = Path::new("config/groq.toml");

        if !config_path.exists() {
            anyhow::bail!("Fichier config/groq.toml non trouvé. Créez-le avec votre clé API Groq.");
        }

        let content = std::fs::read_to_string(config_path)
            .context("Erreur lecture config/groq.toml")?;

        let config_file: GroqConfigFile = toml::from_str(&content)
            .context("Erreur parsing config/groq.toml")?;

        Ok(config_file.groq)
    }
}

#[derive(Clone)]
pub struct GroqClient {
    api_key: String,
    model: String,
    max_tokens: u32,
    temperature: f32,
    client: reqwest::blocking::Client,
}

#[derive(Serialize)]
struct ChatRequest {
    model: String,
    messages: Vec<Message>,
    max_tokens: u32,
    temperature: f32,
    stream: bool,
}

#[derive(Serialize, Deserialize, Clone)]
struct Message {
    role: String,
    content: String,
}

#[derive(Deserialize)]
struct ChatResponse {
    choices: Vec<Choice>,
}

#[derive(Deserialize)]
struct Choice {
    message: Option<Message>,
    delta: Option<Delta>,
}

#[derive(Deserialize)]
struct Delta {
    content: Option<String>,
}

#[derive(Deserialize)]
struct StreamChunk {
    choices: Vec<Choice>,
}

impl GroqClient {
    /// Crée un nouveau client depuis la config
    pub fn from_config(config: &GroqConfig) -> Self {
        Self {
            api_key: config.api_key.clone(),
            model: config.model.clone(),
            max_tokens: config.max_tokens.unwrap_or(1024),
            temperature: config.temperature.unwrap_or(0.3),
            client: reqwest::blocking::Client::new(),
        }
    }

    /// Crée un client avec API key directement
    pub fn new(api_key: &str) -> Self {
        Self {
            api_key: api_key.to_string(),
            model: "llama-3.1-8b-instant".to_string(),
            max_tokens: 1024,
            temperature: 0.3,
            client: reqwest::blocking::Client::new(),
        }
    }

    /// Génère une réponse RAG avec streaming
    /// Le callback est appelé pour chaque chunk de texte reçu
    pub fn generate_rag_response_stream<F>(
        &self,
        question: &str,
        context_chunks: &[(String, String, f32)],
        mut on_chunk: F,
    ) -> Result<String>
    where
        F: FnMut(&str),
    {
        // Construire le contexte
        let mut context = String::new();
        for (idx, (filename, text, score)) in context_chunks.iter().enumerate() {
            context.push_str(&format!(
                "\n---\n[Source {}: {} (pertinence: {:.0}%)]\n{}\n",
                idx + 1,
                filename,
                score * 100.0,
                text
            ));
        }

        let system_prompt = r#"Tu es un assistant intelligent qui répond aux questions en te basant UNIQUEMENT sur les documents fournis dans le contexte.

RÈGLES IMPORTANTES:
1. Réponds UNIQUEMENT avec les informations présentes dans le contexte fourni
2. Si l'information n'est pas dans le contexte, dis-le clairement
3. Cite tes sources avec [Source X] quand tu utilises une information
4. Réponds en français de manière concise et claire
5. Ne fais PAS de suppositions au-delà du contexte fourni"#;

        let user_prompt = format!(
            "CONTEXTE (extraits de documents):\n{}\n\n---\n\nQUESTION: {}\n\nRéponds en te basant sur le contexte ci-dessus:",
            context,
            question
        );

        let request = ChatRequest {
            model: self.model.clone(),
            messages: vec![
                Message {
                    role: "system".to_string(),
                    content: system_prompt.to_string(),
                },
                Message {
                    role: "user".to_string(),
                    content: user_prompt,
                },
            ],
            max_tokens: self.max_tokens,
            temperature: self.temperature,
            stream: true,
        };

        let response = self
            .client
            .post(GROQ_API_URL)
            .header("Authorization", format!("Bearer {}", self.api_key))
            .header("Content-Type", "application/json")
            .json(&request)
            .send()
            .context("Erreur connexion Groq API")?;

        if !response.status().is_success() {
            let status = response.status();
            let error_text = response.text().unwrap_or_default();
            anyhow::bail!("Groq API error {}: {}", status, error_text);
        }

        // Lire le stream SSE
        let mut full_response = String::new();
        let reader = BufReader::new(response);

        for line in reader.lines() {
            let line = line.context("Erreur lecture stream")?;

            if line.starts_with("data: ") {
                let data = &line[6..];

                if data == "[DONE]" {
                    break;
                }

                if let Ok(chunk) = serde_json::from_str::<StreamChunk>(data) {
                    if let Some(choice) = chunk.choices.first() {
                        if let Some(delta) = &choice.delta {
                            if let Some(content) = &delta.content {
                                full_response.push_str(content);
                                on_chunk(content);
                            }
                        }
                    }
                }
            }
        }

        Ok(full_response)
    }

    /// Génère une réponse RAG (sans streaming)
    pub fn generate_rag_response(
        &self,
        question: &str,
        context_chunks: &[(String, String, f32)],
    ) -> Result<String> {
        self.generate_rag_response_stream(question, context_chunks, |_| {})
    }
}
