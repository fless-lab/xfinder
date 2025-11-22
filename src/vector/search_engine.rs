// src/vector/search_engine.rs
// High-level orchestrator for vector search (Assist Me mode)

use anyhow::{Context, Result};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use strsim::levenshtein;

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

        // Try to load existing HNSW index, or create new one
        let index_path_ref = index_path.as_ref();
        let graph_file = index_path_ref.parent()
            .unwrap_or(std::path::Path::new("."))
            .join(format!("{}.hnsw.graph",
                index_path_ref.file_stem().and_then(|s| s.to_str()).unwrap_or("hnsw_index")));

        let mut index = if graph_file.exists() {
            // Try to load existing index
            match VectorIndex::load(index_path_ref, dim) {
                Ok(loaded_index) => {
                    println!("✅ Loaded existing HNSW index ({} vectors)", loaded_index.len());
                    loaded_index
                }
                Err(e) => {
                    println!("⚠️  Failed to load HNSW index: {}", e);
                    println!("   Creating new index instead...");
                    VectorIndex::new(dim, 16, 200)
                        .context("Failed to create HNSW index")?
                }
            }
        } else {
            println!("🆕 Creating new HNSW index (no existing index found)");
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

    /// Search for similar content using HYBRID SEARCH
    /// Combines: semantic (embeddings) + keyword (BM25) + filename matching
    ///
    /// # Arguments
    /// * `query` - Natural language query
    /// * `top_k` - Number of results to return
    /// * `ef_search` - HNSW ef parameter for search
    /// * `min_score` - Minimum hybrid score threshold
    /// * `fuzzy_enabled` - Enable typo tolerance (Levenshtein distance ≤ 1)
    ///
    /// # Returns
    /// Vec of search results sorted by hybrid relevance
    pub fn search(&self, query: &str, top_k: usize, ef_search: usize, min_score: f32, fuzzy_enabled: bool) -> Result<Vec<SearchResult>> {
        println!("🔍 VectorSearchEngine::search() called with query: '{}' (fuzzy={})", query, fuzzy_enabled);
        println!("   Index contains {} vectors", self.index.len());

        // Generate query embedding
        let query_embedding = self.embeddings.lock().unwrap().encode(query)
            .context("Failed to generate query embedding")?;
        println!("   Query embedding generated: {} dims", query_embedding.len());

        // Search HNSW index - get more candidates for re-ranking
        let candidates_count = (top_k * 3).max(30); // Get 3x candidates for hybrid re-ranking
        let raw_results = self.index.search(&query_embedding, candidates_count, ef_search)
            .context("HNSW search failed")?;
        println!("   HNSW returned {} candidates for hybrid re-ranking", raw_results.len());

        // Prepare query terms for keyword matching (lowercase, split on whitespace AND separators)
        // This handles compound terms like "curriculum-vitae" → ["curriculum", "vitae"]
        let query_terms: Vec<String> = query
            .to_lowercase()
            .split(|c: char| c.is_whitespace() || c == '-' || c == '_')
            .filter(|t| t.len() >= 2) // Skip very short terms
            .map(|s| s.to_string())
            .collect();

        // Hybrid scoring weights
        const WEIGHT_SEMANTIC: f32 = 0.50;  // 50% semantic similarity
        const WEIGHT_KEYWORD: f32 = 0.30;   // 30% keyword in chunk
        const WEIGHT_FILENAME: f32 = 0.20;  // 20% filename match

        // Fetch metadata and calculate hybrid scores
        let mut results = Vec::new();
        for (chunk_id, distance) in raw_results {
            // Get chunk from database
            if let Some(chunk) = self.database.get_semantic_chunk(chunk_id)? {
                // Get file path from semantic_file_mappings
                let file_path = self.database.with_conn(|conn| {
                    crate::database::queries::get_path_by_file_id(conn, chunk.file_id)
                })?.unwrap_or_else(|| format!("Unknown file (id: {})", chunk.file_id));

                // === 1. SEMANTIC SCORE ===
                let distance_squared = distance * distance;
                let semantic_score = 1.0 - (distance_squared / 2.0).min(1.0);

                // === 2. KEYWORD SCORE (BM25-style) ===
                let keyword_score = Self::calculate_keyword_score(&query_terms, &chunk.text, fuzzy_enabled);

                // === 3. FILENAME SCORE ===
                let filename_score = Self::calculate_filename_score(&query_terms, &file_path, fuzzy_enabled);

                // === HYBRID SCORE ===
                let hybrid_score = WEIGHT_SEMANTIC * semantic_score
                    + WEIGHT_KEYWORD * keyword_score
                    + WEIGHT_FILENAME * filename_score;

                // Filter low-quality matches
                if hybrid_score > min_score {
                    results.push(SearchResult {
                        chunk_id,
                        file_id: chunk.file_id,
                        text: chunk.text,
                        file_path,
                        score: hybrid_score,
                    });
                }
            }
        }

        // Sort by hybrid score (descending)
        results.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));

        // Return top_k results
        results.truncate(top_k);

        // Debug: Show hybrid scores
        println!("   📊 Hybrid search results (top 5):");
        for (i, result) in results.iter().take(5).enumerate() {
            let filename = std::path::Path::new(&result.file_path)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("?");
            println!("      #{}: {:.1}% - {}", i+1, result.score * 100.0, filename);
        }

        println!("✅ Found {} results after hybrid re-ranking", results.len());
        Ok(results)
    }

    /// Check if two terms match (exact or fuzzy)
    fn terms_match(query_term: &str, target_word: &str, fuzzy_enabled: bool) -> bool {
        if query_term == target_word {
            return true;
        }

        // Fuzzy matching only for terms >= 4 chars to avoid false positives
        if fuzzy_enabled && query_term.len() >= 4 && target_word.len() >= 3 {
            // Levenshtein distance ≤ 1 for typo tolerance
            levenshtein(query_term, target_word) <= 1
        } else {
            false
        }
    }

    /// Count fuzzy matches of a term in text
    fn count_fuzzy_matches(term: &str, text_words: &[&str], fuzzy_enabled: bool) -> usize {
        text_words.iter()
            .filter(|word| Self::terms_match(term, word, fuzzy_enabled))
            .count()
    }

    /// Calculate keyword score (BM25-style term frequency)
    fn calculate_keyword_score(query_terms: &[String], text: &str, fuzzy_enabled: bool) -> f32 {
        if query_terms.is_empty() {
            return 0.0;
        }

        let text_lower = text.to_lowercase();
        // Split on whitespace AND common separators (hyphens, underscores)
        // This handles compound terms like "curriculum-vitae" → ["curriculum", "vitae"]
        let text_words: Vec<&str> = text_lower
            .split(|c: char| c.is_whitespace() || c == '-' || c == '_')
            .filter(|s| !s.is_empty())
            .collect();
        let doc_len = text_words.len() as f32;

        if doc_len == 0.0 {
            return 0.0;
        }

        let mut total_score = 0.0;
        let avg_doc_len = 200.0; // Approximate average chunk length
        let mut matched_terms = 0;

        for term in query_terms {
            // Count occurrences of term in text (exact or fuzzy)
            let tf = if fuzzy_enabled && term.len() >= 4 {
                // Use fuzzy matching for longer terms
                Self::count_fuzzy_matches(term, &text_words, true) as f32
            } else {
                // Exact matching for short terms or when fuzzy is disabled
                text_lower.matches(term.as_str()).count() as f32
            };

            if tf > 0.0 {
                // BM25-style scoring: tf / (tf + k1 * (1 - b + b * doc_len / avg_doc_len))
                // Using k1=1.2, b=0.75 (standard values)
                let k1 = 1.2;
                let b = 0.75;
                let term_score = tf / (tf + k1 * (1.0 - b + b * doc_len / avg_doc_len));
                total_score += term_score;
                matched_terms += 1;
            }
        }

        // Normalize by number of query terms
        let normalized = total_score / query_terms.len() as f32;

        // Boost if ALL query terms are present (phrase-like matching)
        let all_terms_present = if fuzzy_enabled {
            matched_terms == query_terms.len()
        } else {
            query_terms.iter().all(|t| text_lower.contains(t.as_str()))
        };

        if all_terms_present && query_terms.len() > 1 {
            (normalized * 1.5).min(1.0) // 50% boost for complete phrase
        } else {
            normalized.min(1.0)
        }
    }

    /// Calculate filename match score
    fn calculate_filename_score(query_terms: &[String], file_path: &str, fuzzy_enabled: bool) -> f32 {
        if query_terms.is_empty() {
            return 0.0;
        }

        // Extract filename from path
        let filename = std::path::Path::new(file_path)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_lowercase();

        // Also check filename without extension
        let filename_stem = std::path::Path::new(file_path)
            .file_stem()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_lowercase();

        // Replace common separators with spaces for matching
        let filename_normalized = filename_stem
            .replace('_', " ")
            .replace('-', " ")
            .replace('.', " ");

        // Split filename into words for fuzzy matching
        let filename_words: Vec<&str> = filename_normalized.split_whitespace().collect();

        let mut matches = 0;
        for term in query_terms {
            // Check exact match first
            if filename.contains(term.as_str()) || filename_normalized.contains(term.as_str()) {
                matches += 1;
            } else if fuzzy_enabled && term.len() >= 4 {
                // Try fuzzy matching on filename words
                for word in &filename_words {
                    if Self::terms_match(term, word, true) {
                        matches += 1;
                        break;
                    }
                }
            }
        }

        let match_ratio = matches as f32 / query_terms.len() as f32;

        // Big boost if ALL terms are in filename
        if matches == query_terms.len() && query_terms.len() > 1 {
            1.0 // Perfect filename match
        } else {
            match_ratio * 0.8 // Partial match
        }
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
