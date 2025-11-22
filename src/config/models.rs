use serde::Deserialize;
use std::collections::HashMap;
use std::path::Path;
use anyhow::{Result, Context};

#[derive(Debug, Deserialize, Clone)]
pub struct ModelsConfig {
    pub active: ActiveModel,
    pub models: HashMap<String, ModelDefinition>,
}

#[derive(Debug, Deserialize, Clone)]
pub struct ActiveModel {
    pub model: String,
}

#[derive(Debug, Deserialize, Clone)]
pub struct ModelDefinition {
    pub name: String,
    pub display_name: Option<String>,
    pub path: String,
    pub model_file: String,
    pub tokenizer_file: String,
    pub dimension: usize,
    pub languages: Option<Vec<String>>,
    pub description: Option<String>,

    // Search parameters
    #[serde(default = "default_min_score")]
    pub min_score: f32,

    #[serde(default = "default_top_k")]
    pub top_k: usize,

    #[serde(default = "default_ef_search")]
    pub ef_search: usize,
}

fn default_min_score() -> f32 {
    0.3
}

fn default_top_k() -> usize {
    10
}

fn default_ef_search() -> usize {
    200
}

impl ModelsConfig {
    pub fn load<P: AsRef<Path>>(path: P) -> Result<Self> {
        let content = std::fs::read_to_string(path.as_ref())
            .with_context(|| format!("Failed to read models config file: {}", path.as_ref().display()))?;
        
        let config: ModelsConfig = toml::from_str(&content)
            .context("Failed to parse models config TOML")?;
            
        Ok(config)
    }

    pub fn get_active_model(&self) -> Option<&ModelDefinition> {
        self.models.get(&self.active.model)
    }
}
