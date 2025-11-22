// src/llm/groq.rs
// Client pour l'API Groq (LLM ultra-rapide)

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

const GROQ_API_URL: &str = "https://api.groq.com/openai/v1/chat/completions";
const DEFAULT_MODEL: &str = "llama-3.1-8b-instant";

#[derive(Clone)]
pub struct GroqClient {
    api_key: String,
    model: String,
    client: reqwest::blocking::Client,
}

#[derive(Serialize)]
struct ChatRequest {
    model: String,
    messages: Vec<Message>,
    max_tokens: u32,
    temperature: f32,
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
    message: Message,
}

impl GroqClient {
    /// Crée un nouveau client Groq
    pub fn new(api_key: &str) -> Self {
        Self {
            api_key: api_key.to_string(),
            model: DEFAULT_MODEL.to_string(),
            client: reqwest::blocking::Client::new(),
        }
    }

    /// Crée un client avec un modèle spécifique
    pub fn with_model(api_key: &str, model: &str) -> Self {
        Self {
            api_key: api_key.to_string(),
            model: model.to_string(),
            client: reqwest::blocking::Client::new(),
        }
    }

    /// Génère une réponse RAG basée sur la question et les chunks de contexte
    pub fn generate_rag_response(
        &self,
        question: &str,
        context_chunks: &[(String, String, f32)], // (filename, text, score)
    ) -> Result<String> {
        // Construire le contexte à partir des chunks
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

        // Prompt système optimisé pour RAG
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

        // Appel API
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
            max_tokens: 1024,
            temperature: 0.3, // Bas pour des réponses plus factuelles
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

        let chat_response: ChatResponse = response
            .json()
            .context("Erreur parsing réponse Groq")?;

        chat_response
            .choices
            .first()
            .map(|c| c.message.content.clone())
            .ok_or_else(|| anyhow::anyhow!("Pas de réponse du modèle"))
    }

    /// Test simple de connexion
    pub fn test_connection(&self) -> Result<String> {
        let request = ChatRequest {
            model: self.model.clone(),
            messages: vec![Message {
                role: "user".to_string(),
                content: "Réponds juste 'OK' si tu fonctionnes.".to_string(),
            }],
            max_tokens: 10,
            temperature: 0.0,
        };

        let response = self
            .client
            .post(GROQ_API_URL)
            .header("Authorization", format!("Bearer {}", self.api_key))
            .header("Content-Type", "application/json")
            .json(&request)
            .send()
            .context("Erreur connexion Groq")?;

        if response.status().is_success() {
            Ok("Connexion Groq OK".to_string())
        } else {
            Err(anyhow::anyhow!("Groq API error: {}", response.status()))
        }
    }
}
