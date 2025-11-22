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
        let mut tokenizer = Tokenizer::from_file(tokenizer_path.as_ref())
            .map_err(|e| anyhow::anyhow!("Failed to load tokenizer: {}", e))?;

        // Enable truncation to 512 tokens (BERT model limit)
        tokenizer.with_truncation(Some(tokenizers::TruncationParams {
            max_length: 512,
            ..Default::default()
        }))
        .map_err(|e| anyhow::anyhow!("Failed to set truncation: {}", e))?;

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
            .map_err(|e| {
                eprintln!("❌ Tokenization error: {}", e);
                eprintln!("   Number of texts: {}", texts.len());
                for (i, text) in texts.iter().enumerate() {
                    eprintln!("   Text {}: {} chars", i, text.len());
                    if text.len() > 200 {
                        eprintln!("      Preview: {}...", &text[..200]);
                    }
                }
                anyhow::anyhow!("Tokenization failed: {}", e)
            })?;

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

        // Log token statistics (only if max_len is large or there are many texts)
        if max_len > 400 || batch_size > 10 {
            eprintln!("📊 Tokenization stats: batch_size={}, max_len={}", batch_size, max_len);
            if max_len > 512 {
                eprintln!("⚠️  WARNING: max_len > 512, this should not happen with truncation enabled!");
            }
        }

        // Prepare input tensors
        let mut input_ids = Vec::with_capacity(batch_size * max_len);
        let mut attention_mask = Vec::with_capacity(batch_size * max_len);
        let mut attention_mask_for_pooling = Vec::with_capacity(batch_size * max_len);
        let mut token_type_ids = Vec::with_capacity(batch_size * max_len);

        for encoding in &encodings {
            let ids = encoding.get_ids();
            let mask = encoding.get_attention_mask();

            // Pad sequences to max_len
            for i in 0..max_len {
                if i < ids.len() {
                    input_ids.push(ids[i] as i64);
                    attention_mask.push(mask[i] as i64);
                    attention_mask_for_pooling.push(mask[i] as f32);
                    token_type_ids.push(0_i64);
                } else {
                    input_ids.push(0_i64); // PAD token
                    attention_mask.push(0_i64);
                    attention_mask_for_pooling.push(0.0f32);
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

        eprintln!("🔍 Creating tensors with shape: [{}, {}]", batch_size, max_len);
        eprintln!("   input_ids vec length: {}", input_ids_vec.len());
        eprintln!("   Expected length: {}", batch_size * max_len);

        let input_ids_value = Value::from_array(([batch_size, max_len], input_ids_vec))
            .map_err(|e| anyhow::anyhow!("Failed to create input_ids tensor: {}", e))?;
        let attention_mask_value = Value::from_array(([batch_size, max_len], attention_mask_vec))
            .map_err(|e| anyhow::anyhow!("Failed to create attention_mask tensor: {}", e))?;
        let token_type_ids_value = Value::from_array(([batch_size, max_len], token_type_ids_vec))
            .map_err(|e| anyhow::anyhow!("Failed to create token_type_ids tensor: {}", e))?;

        eprintln!("✅ Tensors created, running ONNX inference...");

        let outputs = match self
            .session
            .run(ort::inputs![
                "input_ids" => input_ids_value,
                "attention_mask" => attention_mask_value,
                "token_type_ids" => token_type_ids_value,
            ]) {
            Ok(outputs) => {
                eprintln!("✅ ONNX inference succeeded!");
                outputs
            }
            Err(e) => {
                eprintln!("❌ ONNX inference failed!");
                eprintln!("   Error: {}", e);
                eprintln!("   Batch size: {}, Max length: {}", batch_size, max_len);
                return Err(anyhow::anyhow!("ONNX inference failed (batch={}, len={}): {}", batch_size, max_len, e));
            }
        };

        // Extract embeddings (last_hidden_state or pooler_output)
        eprintln!("📤 Extracting output tensor...");
        let embeddings_tensor = outputs
            .get("last_hidden_state")
            .or_else(|| outputs.get("pooler_output"))
            .context("No embedding output found in model")?;

        eprintln!("✅ Found output tensor");

        // Convert to Vec<Vec<f32>>
        eprintln!("🔄 Extracting tensor data...");
        let (shape, data) = embeddings_tensor
            .try_extract_tensor::<f32>()
            .map_err(|e| {
                eprintln!("❌ Failed to extract tensor: {}", e);
                anyhow::anyhow!("Failed to extract tensor: {}", e)
            })?;

        eprintln!("✅ Tensor extracted, shape: {:?}", shape.as_ref());

        // The model returns [batch_size, sequence_length, hidden_dim]
        // We need to do mean pooling over sequence_length to get [batch_size, hidden_dim]
        let dims = shape.as_ref();

        if dims.len() != 3 {
            return Err(anyhow::anyhow!("Expected 3D tensor, got shape: {:?}", dims));
        }

        let batch = dims[0] as usize;
        let seq_len = dims[1] as usize;
        let hidden_dim = dims[2] as usize;

        eprintln!("🔄 Creating Array3 with shape: [{}, {}, {}]", batch, seq_len, hidden_dim);

        use ndarray::Array3;
        let embeddings_array = Array3::from_shape_vec(
            (batch, seq_len, hidden_dim),
            data.to_vec()
        ).map_err(|e| {
            eprintln!("❌ Failed to create Array3: {}", e);
            anyhow::anyhow!("Failed to create Array3: {}", e)
        })?;

        eprintln!("✅ Array3 created, doing mean pooling with attention mask...");

        // Verify that model output seq_len matches input max_len
        if seq_len != max_len {
            eprintln!("⚠️  WARNING: seq_len ({}) != max_len ({})!", seq_len, max_len);
        }

        // Mean pooling over sequence dimension (axis 1), weighted by attention mask
        // This is the correct sentence-transformers approach: only average over real tokens
        let mut result = Vec::new();
        for i in 0..batch_size {
            let sequence = embeddings_array.slice(ndarray::s![i, .., ..]);

            // Get attention mask for this sequence (use max_len since that's how we built the mask)
            let mask_start = i * max_len;
            let mask_end = mask_start + max_len.min(seq_len); // Use min in case seq_len < max_len
            let mask_slice = &attention_mask_for_pooling[mask_start..mask_end];

            // Mean pooling: weighted sum by attention mask
            let mut pooled = vec![0.0f32; hidden_dim];
            let mut mask_sum: f32 = 0.0;

            for token_idx in 0..seq_len {
                let mask_val = mask_slice[token_idx];
                if mask_val > 0.0 {
                    for dim_idx in 0..hidden_dim {
                        pooled[dim_idx] += sequence[[token_idx, dim_idx]] * mask_val;
                    }
                    mask_sum += mask_val;
                }
            }

            // Divide by sum of mask (number of real tokens)
            if mask_sum > 0.0 {
                for val in pooled.iter_mut() {
                    *val /= mask_sum;
                }
            }

            // L2 normalization (required for cosine similarity)
            let norm: f32 = pooled.iter().map(|x| x * x).sum::<f32>().sqrt();
            let normalized: Vec<f32> = if norm > 1e-9 {
                pooled.iter().map(|x| x / norm).collect()
            } else {
                pooled
            };

            result.push(normalized);
        }

        // Debug: Verify embeddings are properly normalized
        if !result.is_empty() {
            let first_emb = &result[0];
            let l2_norm: f32 = first_emb.iter().map(|x| x * x).sum::<f32>().sqrt();
            eprintln!("   📊 First embedding L2 norm: {:.6} (should be ~1.0)", l2_norm);
            eprintln!("   📊 First 5 values: {:?}", &first_emb[..5.min(first_emb.len())]);
        }
        eprintln!("✅ Mean pooling complete, {} embeddings of dim {}", result.len(), result[0].len());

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
