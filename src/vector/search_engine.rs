// src/vector/search_engine.rs
// High-level orchestrator for vector search (Assist Me mode)

use anyhow::{Context, Result};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::database::Database;
use crate::vector::{VectorIndex, EmbeddingGenerator, Chunker, ChunkConfig};

/// Vector search engine for semantic "Assist Me" queries
pub struct VectorSearchEngine {
    /// HNSW vector index
    index: VectorIndex,

    /// Embedding generator (wrapped in Mutex for interior mutability)
    embeddings: Arc<Mutex<EmbeddingGenerator>>,
    
    /// Text chunker
    chunker: Chunker,
    
    /// Database for metadata
    database: Arc<Database>,
    
    /// Path to persist index
    index_path: PathBuf,
    
    /// Embedding dimension
    dim: usize,
}

/// Search result with score
#[derive(Debug, Clone)]
pub struct SearchResult {
    /// Chunk ID
    pub chunk_id: i64,
    
    /// File ID
    pub file_id: i64,
    
    /// Chunk text
    pub text: String,
    
    /// File path
    pub file_path: String,
    
    /// Similarity score (0.0-1.0, higher = more similar)
    pub score: f32,
}

impl VectorSearchEngine {
    /// Create new vector search engine
    ///
    /// # Arguments
    /// * `model_path` - Path to ONNX model
    /// * `tokenizer_path` - Path to tokenizer.json
    /// * `index_path` - Path to save/load HNSW index
    /// * `database` - SQLite database
    pub fn new<P: AsRef<Path>>(
        model_path: P,
        tokenizer_path: P,
        model_name: &str,
        dimension: usize,
        index_path: P,
        database: Arc<Database>,
    ) -> Result<Self> {
        // Load embedding model
        let embeddings = Arc::new(Mutex::new(
            EmbeddingGenerator::new(
                model_path,
                tokenizer_path,
                model_name,
            )
            .context("Failed to load embedding model")?
        ));

        // Verify dimension matches model
        let model_dim = embeddings.lock().unwrap().dimension();
        if model_dim != dimension {
            println!("⚠️  Warning: Configured dimension ({}) differs from model dimension ({}). Using model dimension.", dimension, model_dim);
        }
        let dim = model_dim;

        // Create HNSW index (persistence temporarily disabled, always create new)
        // TODO: Fix persistence to reload saved index
        let mut index = if index_path.as_ref().exists() {
            println!("⚠️  HNSW index file exists but loading disabled, creating new index");
            println!("   This means index will be rebuilt from scratch (takes time)");
            VectorIndex::new(dim, 16, 200)
                .context("Failed to create HNSW index")?
        } else {
            println!("🆕 Creating new HNSW index");
            VectorIndex::new(dim, 16, 200)
                .context("Failed to create HNSW index")?
        };

        index.set_database(Arc::clone(&database));

        // Create chunker with default config
        let chunker = Chunker::new();

        Ok(Self {
            index,
            embeddings,
            chunker,
            database,
            index_path: index_path.as_ref().to_path_buf(),
            dim,
        })
    }

    /// Index a file's content
    ///
    /// # Arguments
    /// * `file_id` - Database file ID
    /// * `content` - File text content
    ///
    /// # Returns
    /// Number of chunks indexed
    pub fn index_file(&mut self, file_id: i64, content: &str) -> Result<usize> {
        // Chunk the content
        let chunks = self.chunker.chunk(content)
            .context("Failed to chunk text")?;

        if chunks.is_empty() {
            return Ok(0);
        }

        // Extract chunk texts for batch embedding
        let chunk_texts: Vec<&str> = chunks.iter().map(|c| c.text.as_str()).collect();

        // Generate embeddings in batches (max 32 at a time to avoid OOM)
        const MAX_BATCH_SIZE: usize = 32;
        let mut embeddings = Vec::new();

        for batch_chunk in chunk_texts.chunks(MAX_BATCH_SIZE) {
            let batch_embeddings = self.embeddings.lock().unwrap().encode_batch(batch_chunk)
                .context("Failed to generate embeddings")?;
            embeddings.extend(batch_embeddings);
        }

        // Insert chunks into database and HNSW index
        println!("   Inserting {} chunks into HNSW index and database...", chunks.len());
        for (chunk, embedding) in chunks.iter().zip(embeddings.iter()) {
            // Generate unique chunk_id: file_id * 1_000_000 + chunk_index
            let chunk_id = file_id * 1_000_000 + chunk.index as i64;

            // Save chunk to database
            self.database.save_semantic_chunk(
                chunk_id,
                file_id,
                chunk.index as i32,
                &chunk.text,
                chunk.start as i32,
                chunk.end as i32,
            )?;

            // Add embedding to HNSW index
            self.index.add_embedding(chunk_id, embedding)
                .with_context(|| format!("Failed to add embedding for chunk {}", chunk_id))?;
        }
        println!("   ✅ Successfully inserted {} chunks. Index now has {} vectors total.", chunks.len(), self.index.len());

        Ok(chunks.len())
    }

    /// Search for similar content
    ///
    /// # Arguments
    /// * `query` - Natural language query
    /// * `top_k` - Number of results to return
    ///
    /// # Returns
    /// Vec of search results sorted by relevance
    pub fn search(&self, query: &str, top_k: usize, ef_search: usize, min_score: f32) -> Result<Vec<SearchResult>> {
        println!("🔍 VectorSearchEngine::search() called with query: '{}'", query);
        println!("   Index contains {} vectors", self.index.len());

        // Generate query embedding
        let query_embedding = self.embeddings.lock().unwrap().encode(query)
            .context("Failed to generate query embedding")?;
        println!("   Query embedding generated: {} dims", query_embedding.len());

        // Search HNSW index with model-specific ef_search
        let raw_results = self.index.search(&query_embedding, top_k, ef_search)
            .context("HNSW search failed")?;
        println!("   HNSW returned {} raw results", raw_results.len());

        // Debug: Show raw distances from HNSW
        println!("   📊 Raw HNSW distances (top 5):");
        for (i, (chunk_id, distance)) in raw_results.iter().take(5).enumerate() {
            let score = 1.0 - (distance * distance / 2.0).min(1.0);
            println!("      #{}: chunk_id={}, L2_dist={:.4}, score={:.2}%",
                     i+1, chunk_id, distance, score * 100.0);
        }

        // Fetch metadata from database
        let mut results = Vec::new();
        for (chunk_id, distance) in raw_results {
            // Get chunk from database
            if let Some(chunk) = self.database.get_semantic_chunk(chunk_id)? {
                // Get file path from semantic_file_mappings
                let file_path = self.database.with_conn(|conn| {
                    crate::database::queries::get_path_by_file_id(conn, chunk.file_id)
                })?.unwrap_or_else(|| format!("Unknown file (id: {})", chunk.file_id));

                // Convert L2 distance to cosine similarity (for normalized vectors)
                // For normalized vectors: cosine_sim = 1 - (distance² / 2)
                // This gives much better scores: 0.0 (orthogonal) to 1.0 (identical)
                let distance_squared = distance * distance;
                let score = 1.0 - (distance_squared / 2.0).min(1.0); // Clamp to [0, 1]

                // Filter low-quality matches using model-specific min_score
                if score > min_score {
                    results.push(SearchResult {
                        chunk_id,
                        file_id: chunk.file_id,
                        text: chunk.text,
                        file_path,
                        score,
                    });
                }
            }
        }

        Ok(results)
    }

    /// Save HNSW index to disk
    pub fn save(&self) -> Result<()> {
        println!("💾 Saving HNSW index to: {}", self.index_path.display());
        self.index.save(&self.index_path)
            .context("Failed to save HNSW index")?;
        Ok(())
    }

    /// Get number of indexed chunks
    pub fn num_chunks(&self) -> usize {
        self.index.len()
    }

    /// Check if index is empty
    pub fn is_empty(&self) -> bool {
        self.index.is_empty()
    }

    /// Get embedding dimension
    pub fn dimension(&self) -> usize {
        self.dim
    }

    /// Delete chunks for a specific file
    ///
    /// # Arguments
    /// * `file_id` - File ID to remove
    pub fn remove_file(&mut self, file_id: i64) -> Result<()> {
        // Note: HNSW doesn't support efficient removal
        // For now, we just mark in database and rebuild index periodically
        self.database.delete_semantic_chunks_for_file(file_id)?;
        
        // TODO: Implement index rebuild when too many deletions
        Ok(())
    }

    /// Get statistics
    pub fn stats(&self) -> VectorSearchStats {
        VectorSearchStats {
            num_chunks: self.num_chunks(),
            embedding_dim: self.dim,
            model_name: self.embeddings.lock().unwrap().model_name().to_string(),
        }
    }
}

/// Statistics for vector search
#[derive(Debug, Clone)]
pub struct VectorSearchStats {
    pub num_chunks: usize,
    pub embedding_dim: usize,
    pub model_name: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    #[ignore] // Requires ONNX model and database
    fn test_search_engine_lifecycle() {
        let temp_dir = tempdir().unwrap();
        let index_path = temp_dir.path().join("test_index.bin");
        
        // This would require full setup with database and model
        // Kept as integration test example
    }
}
