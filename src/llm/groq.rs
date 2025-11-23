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
    /// Charge la config depuis models/groq_config.toml (à côté de l'exécutable)
    /// Cela permet à l'utilisateur de configurer sa propre clé API sans modifier le code
    pub fn load() -> Result<Self> {
        // Chercher dans le dossier models/ à côté de l'exécutable
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|p| p.to_path_buf()))
            .unwrap_or_else(|| std::path::PathBuf::from("."));

        let config_path = exe_dir.join("models").join("groq_config.toml");

        // Fallback: chercher dans le répertoire courant (pour le développement)
        let config_path = if config_path.exists() {
            config_path
        } else {
            let fallback = Path::new("models/groq_config.toml");
            if fallback.exists() {
                fallback.to_path_buf()
            } else {
                anyhow::bail!(
                    "Fichier groq_config.toml non trouvé.\n\
                    Créez models/groq_config.toml avec votre clé API Groq.\n\
                    Exemple:\n\
                    [groq]\n\
                    api_key = \"gsk_votre_cle_ici\"\n\
                    model = \"llama-3.1-8b-instant\""
                );
            }
        };

        println!("📄 Loading Groq config from: {}", config_path.display());

        let content = std::fs::read_to_string(&config_path)
            .context(format!("Erreur lecture {}", config_path.display()))?;

        let config_file: GroqConfigFile = toml::from_str(&content)
            .context(format!("Erreur parsing {}", config_path.display()))?;

        // Vérifier que la clé API n'est pas vide ou placeholder
        if config_file.groq.api_key.is_empty()
            || config_file.groq.api_key.starts_with("gsk_VOTRE_CLE")
            || config_file.groq.api_key == "gsk_************"
        {
            anyhow::bail!(
                "Clé API Groq non configurée!\n\
                Éditez {} et ajoutez votre clé API.\n\
                Obtenez une clé gratuite sur: https://console.groq.com/keys",
                config_path.display()
            );
        }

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

        let system_prompt = r#"Tu es un assistant de recherche documentaire. Tu aides l'utilisateur à trouver des informations dans ses documents.

RÈGLES:
1. Réponds en te basant sur les documents fournis
2. Cite tes sources entre crochets: [Source 1], [Source 2], etc.
3. Sois concis mais informatif (2-4 phrases max)
4. Si les documents contiennent des infos partielles, partage-les quand même
5. Réponds toujours en français"#;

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

    /// Extrait des mots-clés de recherche à partir d'une requête utilisateur
    /// Utilisé pour enrichir les recherches quand aucun résultat n'est trouvé
    pub fn extract_search_keywords(&self, query: &str) -> Result<Vec<String>> {
        let system_prompt = r#"Tu es un assistant spécialisé dans l'extraction de mots-clés pour la recherche documentaire.

TÂCHE: Extraire les mots-clés de recherche les plus pertinents de la requête utilisateur.

RÈGLES:
1. Génère 3 à 6 mots-clés maximum
2. Inclus des synonymes et termes connexes si pertinent
3. Inclus des variantes (avec tirets, underscores, collés)
4. Pense aux noms de fichiers possibles
5. Réponds UNIQUEMENT avec les mots-clés séparés par des virgules
6. Pas d'explication, juste les mots-clés

EXEMPLES:
- "Qu'est-ce que le machine learning ?" → machine learning, machine_learning, ML, apprentissage automatique, deep learning
- "Parle moi de l'architecture cloud" → cloud, architecture cloud, cloud_architecture, AWS, Azure, infrastructure
- "Je cherche des infos sur Python" → python, programmation python, python3, script python"#;

        let request = ChatRequest {
            model: self.model.clone(),
            messages: vec![
                Message {
                    role: "system".to_string(),
                    content: system_prompt.to_string(),
                },
                Message {
                    role: "user".to_string(),
                    content: format!("Extrais les mots-clés de: \"{}\"", query),
                },
            ],
            max_tokens: 150, // Court, juste pour les keywords
            temperature: 0.1, // Très déterministe
            stream: false,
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

        let response_text = response.text().context("Erreur lecture réponse")?;
        let parsed: serde_json::Value = serde_json::from_str(&response_text)
            .context("Erreur parsing JSON")?;

        if let Some(content) = parsed["choices"][0]["message"]["content"].as_str() {
            // Parser les mots-clés (séparés par virgules)
            let keywords: Vec<String> = content
                .split(',')
                .map(|s| s.trim().to_lowercase())
                .filter(|s| !s.is_empty() && s.len() >= 2)
                .collect();

            println!("🤖 Groq extracted keywords: {:?}", keywords);
            Ok(keywords)
        } else {
            anyhow::bail!("Format de réponse inattendu")
        }
    }

    /// Génère une réponse RAG avec historique de conversation
    /// Permet les questions de suivi naturelles
    pub fn generate_rag_response_with_history(
        &self,
        question: &str,
        context_chunks: &[(String, String, f32)],
        conversation_history: &[(String, String)], // Vec<(role, content)>
    ) -> Result<String> {
        // Construire le contexte des documents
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

        let system_prompt = format!(
            r#"Tu es un assistant de recherche documentaire STRICT. Tu aides l'utilisateur à trouver des informations dans ses documents.

DOCUMENTS DISPONIBLES:
{}

RÈGLES ABSOLUES (NE JAMAIS DÉROGER):
1. Réponds UNIQUEMENT avec les informations EXACTEMENT présentes dans les documents ci-dessus
2. Cite toujours tes sources: [Source 1], [Source 2]
3. Si l'information N'EST PAS dans les documents:
   - Dis: "Cette information n'apparaît pas dans les documents consultés."
   - NE DONNE PAS de conseils généraux ou de suggestions externes
   - NE SUGGÈRE PAS de livres, sites web, ou ressources non présents dans les documents
4. NE FABRIQUE JAMAIS d'informations, de définitions, ou de listes qui ne sont pas dans les documents
5. Réponds en français
6. Tu peux utiliser le contexte de la conversation pour comprendre les références

INTERDIT:
- Donner des conseils généraux si l'info n'est pas dans les docs
- Suggérer des ressources externes (livres, sites, etc.)
- Inventer ou compléter des informations manquantes
- Dire "je peux vous donner quelques conseils généraux" - NON!"#,
            context
        );

        // Construire les messages avec l'historique
        let mut messages = vec![
            Message {
                role: "system".to_string(),
                content: system_prompt,
            },
        ];

        // Ajouter l'historique de conversation (limité aux derniers échanges)
        // On garde max 4 messages (2 échanges) pour économiser les tokens
        let history_start = conversation_history.len().saturating_sub(4);
        for (role, content) in &conversation_history[history_start..] {
            messages.push(Message {
                role: role.clone(),
                content: content.clone(),
            });
        }

        // Ajouter la nouvelle question
        messages.push(Message {
            role: "user".to_string(),
            content: question.to_string(),
        });

        let request = ChatRequest {
            model: self.model.clone(),
            messages,
            max_tokens: self.max_tokens,
            temperature: self.temperature,
            stream: false, // Pas de streaming pour simplifier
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

        // Parser la réponse JSON
        let response_text = response.text().context("Erreur lecture réponse")?;
        let parsed: serde_json::Value = serde_json::from_str(&response_text)
            .context("Erreur parsing JSON")?;

        // Extraire le contenu de la réponse
        if let Some(content) = parsed["choices"][0]["message"]["content"].as_str() {
            Ok(content.to_string())
        } else {
            anyhow::bail!("Format de réponse inattendu: {}", response_text)
        }
    }
}
