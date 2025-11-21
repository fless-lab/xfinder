// src/vector/embeddings.rs
// ONNX-based embedding generator (Pure Rust)

use anyhow::{Context, Result};
use ndarray::Array2;
use ort::session::Session;
use std::path::Path;
use tokenizers::Tokenizer;

/// Embedding generator using ONNX Runtime
pub struct EmbeddingGenerator {
    /// ONNX session
    session: Session,
    
    /// Tokenizer (HuggingFace)
    tokenizer: Tokenizer,
    
    /// Embedding dimension
    dim: usize,
    
    /// Model name
    model_name: String,
}

impl EmbeddingGenerator {
    /// Create new embedding generator
    ///
    /// # Arguments
    /// * `model_path` - Path to ONNX model file
    /// * `tokenizer_path` - Path to tokenizer.json
    /// * `model_name` - Model name (for logging)
    pub fn new<P: AsRef<Path>>(
        model_path: P,
        tokenizer_path: P,
        model_name: &str,
    ) -> Result<Self> {
        // Load ONNX model (ort 2.0 API)
        use std::fs;
        let model_bytes = fs::read(model_path.as_ref())
            .with_context(|| format!("Failed to read model file: {}", model_path.as_ref().display()))?;

        let session = Session::builder()
            .map_err(|e| anyhow::anyhow!("Failed to create session builder: {}", e))?
            .commit_from_memory(&model_bytes)
            .map_err(|e| anyhow::anyhow!("Failed to load ONNX model: {}", e))?;

        // Load tokenizer
        let tokenizer = Tokenizer::from_file(tokenizer_path.as_ref())
            .map_err(|e| anyhow::anyhow!("Failed to load tokenizer: {}", e))?;

        // Determine dimension based on model
        let dim = match model_name {
            "all-MiniLM-L6-v2" => 384,
            "all-mpnet-base-v2" => 768,
            _ => 384, // Default
        };

        Ok(Self {
            session,
            tokenizer,
            dim,
            model_name: model_name.to_string(),
        })
    }

    /// Generate embedding for a single text
    ///
    /// # Arguments
    /// * `text` - Input text
    ///
    /// # Returns
    /// Embedding vector (dimension = self.dim)
    pub fn encode(&mut self, text: &str) -> Result<Vec<f32>> {
        let results = self.encode_batch(&[text])?;
        results
            .into_iter()
            .next()
            .context("No embedding returned")
    }

    /// Generate embeddings for multiple texts (batch)
    ///
    /// # Arguments
    /// * `texts` - Slice of input texts
    ///
    /// # Returns
    /// Vec of embedding vectors
    pub fn encode_batch(&mut self, texts: &[&str]) -> Result<Vec<Vec<f32>>> {
        if texts.is_empty() {
            return Ok(Vec::new());
        }

        // Tokenize all texts
        let encodings = self
            .tokenizer
            .encode_batch(texts.to_vec(), true)
            .map_err(|e| anyhow::anyhow!("Tokenization failed: {}", e))?;

        let batch_size = encodings.len();
        if batch_size == 0 {
            return Ok(Vec::new());
        }

        // Get max sequence length
        let max_len = encodings
            .iter()
            .map(|e| e.get_ids().len())
            .max()
            .unwrap_or(0);

        // Prepare input tensors
        let mut input_ids = Vec::with_capacity(batch_size * max_len);
        let mut attention_mask = Vec::with_capacity(batch_size * max_len);
        let mut token_type_ids = Vec::with_capacity(batch_size * max_len);

        for encoding in &encodings {
            let ids = encoding.get_ids();
            let mask = encoding.get_attention_mask();

            // Pad sequences to max_len
            for i in 0..max_len {
                if i < ids.len() {
                    input_ids.push(ids[i] as i64);
                    attention_mask.push(mask[i] as i64);
                    token_type_ids.push(0_i64);
                } else {
                    input_ids.push(0_i64); // PAD token
                    attention_mask.push(0_i64);
                    token_type_ids.push(0_i64);
                }
            }
        }

        // Create input tensors
        let input_ids_array = Array2::from_shape_vec(
            (batch_size, max_len),
            input_ids,
        )?;
        let attention_mask_array = Array2::from_shape_vec(
            (batch_size, max_len),
            attention_mask,
        )?;
        let token_type_ids_array = Array2::from_shape_vec(
            (batch_size, max_len),
            token_type_ids,
        )?;

        // Run inference (ort 2.0 API)
        use ort::value::Value;

        // Convert Array2 to (shape, Vec<T>) format for ORT
        let input_ids_vec = input_ids_array.into_raw_vec();
        let attention_mask_vec = attention_mask_array.into_raw_vec();
        let token_type_ids_vec = token_type_ids_array.into_raw_vec();

        let input_ids_value = Value::from_array(([batch_size, max_len], input_ids_vec))
            .map_err(|e| anyhow::anyhow!("Failed to create input_ids tensor: {}", e))?;
        let attention_mask_value = Value::from_array(([batch_size, max_len], attention_mask_vec))
            .map_err(|e| anyhow::anyhow!("Failed to create attention_mask tensor: {}", e))?;
        let token_type_ids_value = Value::from_array(([batch_size, max_len], token_type_ids_vec))
            .map_err(|e| anyhow::anyhow!("Failed to create token_type_ids tensor: {}", e))?;

        let outputs = self
            .session
            .run(ort::inputs![
                "input_ids" => input_ids_value,
                "attention_mask" => attention_mask_value,
                "token_type_ids" => token_type_ids_value,
            ])
            .map_err(|e| anyhow::anyhow!("ONNX inference failed: {}", e))?;

        // Extract embeddings (last_hidden_state or pooler_output)
        let embeddings_tensor = outputs
            .get("last_hidden_state")
            .or_else(|| outputs.get("pooler_output"))
            .context("No embedding output found in model")?;

        // Convert to Vec<Vec<f32>>
        let (shape, data) = embeddings_tensor
            .try_extract_tensor()
            .map_err(|e| anyhow::anyhow!("Failed to extract tensor: {}", e))?;

        // Convert to Array2
        let dims = shape.as_ref();
        let embeddings_array = Array2::from_shape_vec(
            (dims[0] as usize, dims[1] as usize),
            data.to_vec()
        )?;

        // Mean pooling (if last_hidden_state)
        let mut result = Vec::new();
        for i in 0..batch_size {
            let row = embeddings_array.row(i);
            let embedding: Vec<f32> = row.to_vec();
            
            // Normalize (L2 normalization)
            let norm: f32 = embedding.iter().map(|x| x * x).sum::<f32>().sqrt();
            let normalized: Vec<f32> = embedding.iter().map(|x| x / norm).collect();
            
            result.push(normalized);
        }

        Ok(result)
    }

    /// Get embedding dimension
    pub fn dimension(&self) -> usize {
        self.dim
    }

    /// Get model name
    pub fn model_name(&self) -> &str {
        &self.model_name
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore] // Requires ONNX model file
    fn test_embedding_generation() {
        let generator = EmbeddingGenerator::new(
            "models/all-MiniLM-L6-v2.onnx",
            "models/tokenizer.json",
            "all-MiniLM-L6-v2",
        )
        .unwrap();

        let text = "This is a test sentence.";
        let embedding = generator.encode(text).unwrap();

        assert_eq!(embedding.len(), 384);
        assert!(embedding.iter().any(|&x| x != 0.0));
    }

    #[test]
    #[ignore]
    fn test_batch_encoding() {
        let generator = EmbeddingGenerator::new(
            "models/all-MiniLM-L6-v2.onnx",
            "models/tokenizer.json",
            "all-MiniLM-L6-v2",
        )
        .unwrap();

        let texts = vec!["First sentence.", "Second sentence.", "Third sentence."];
        let embeddings = generator.encode_batch(&texts).unwrap();

        assert_eq!(embeddings.len(), 3);
        assert_eq!(embeddings[0].len(), 384);
        
        // Embeddings should be different
        assert_ne!(embeddings[0], embeddings[1]);
    }
}
