// src/vector/hnsw_index.rs
// HNSW vector index wrapper (Pure Rust)

use anyhow::Result;
use hnsw_rs::hnsw::*;
use hnsw_rs::prelude::*;
use hnsw_rs::hnswio::HnswIo;
use std::path::Path;
use std::sync::Arc;

use crate::database::Database;

/// HNSW Vector Index for semantic search
pub struct VectorIndex {
    /// HNSW index (in-memory)
    hnsw: Hnsw<'static, f32, DistL2>,
    
    /// Database for chunk metadata
    database: Option<Arc<Database>>,
    
    /// Embedding dimension (384 for all-MiniLM-L6-v2)
    dim: usize,
}

impl VectorIndex {
    /// Create new HNSW index
    ///
    /// # Arguments
    /// * `dim` - Embedding dimension (384 for all-MiniLM-L6-v2)
    /// * `max_nb_connection` - M parameter (16 recommended)
    /// * `ef_construction` - ef_construction parameter (200 recommended)
    pub fn new(dim: usize, max_nb_connection: usize, ef_construction: usize) -> Result<Self> {
        let hnsw = Hnsw::<'static, f32, DistL2>::new(
            max_nb_connection,
            dim,
            ef_construction,
            200, // max_nb_elements (initial capacity)
            DistL2{},
        );

        Ok(Self {
            hnsw,
            database: None,
            dim,
        })
    }

    /// Attach database for metadata storage
    pub fn set_database(&mut self, database: Arc<Database>) {
        self.database = Some(database);
    }

    /// Add embedding to index
    ///
    /// # Arguments
    /// * `chunk_id` - Unique chunk identifier (file_id * 1M + chunk_index)
    /// * `embedding` - Embedding vector (dimension must match)
    pub fn add_embedding(&mut self, chunk_id: i64, embedding: &[f32]) -> Result<()> {
        if embedding.len() != self.dim {
            anyhow::bail!(
                "Embedding dimension mismatch: expected {}, got {}",
                self.dim,
                embedding.len()
            );
        }

        // Convert to Vec for hnsw_rs
        let data_vec = embedding.to_vec();
        
        // Insert into HNSW (use chunk_id as DataId)
        self.hnsw.insert((&data_vec, chunk_id as usize));

        Ok(())
    }

    /// Search for k nearest neighbors
    ///
    /// # Arguments
    /// * `query_embedding` - Query embedding vector
    /// * `k` - Number of results to return
    /// * `ef_search` - Search parameter (200-400 recommended)
    ///
    /// # Returns
    /// Vec of (chunk_id, distance) sorted by distance
    pub fn search(
        &self,
        query_embedding: &[f32],
        k: usize,
        ef_search: usize,
    ) -> Result<Vec<(i64, f32)>> {
        if query_embedding.len() != self.dim {
            anyhow::bail!(
                "Query embedding dimension mismatch: expected {}, got {}",
                self.dim,
                query_embedding.len()
            );
        }

        // Convert to Vec
        let query_vec = query_embedding.to_vec();

        // Search HNSW
        let results = self.hnsw.search(&query_vec, k, ef_search);

        // Convert results
        let output: Vec<(i64, f32)> = results
            .iter()
            .map(|neighbor| (neighbor.d_id as i64, neighbor.distance))
            .collect();

        Ok(output)
    }

    /// Get number of vectors in index
    pub fn len(&self) -> usize {
        self.hnsw.get_nb_point()
    }

    /// Check if index is empty
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Save index to disk
    ///
    /// # Arguments
    /// * `path` - Path to save index (e.g., "index.bin")
    pub fn save<P: AsRef<Path>>(&self, path: P) -> Result<()> {
        let path_ref = path.as_ref();
        let dir = path_ref.parent().unwrap_or(Path::new("."));
        let filename = path_ref.file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("hnsw_index");

        // Use hnswio API to dump the index
        self.hnsw.file_dump(dir, filename)
            .map_err(|e| anyhow::anyhow!("Failed to save HNSW index: {:?}", e))?;

        Ok(())
    }

    /// Load index from disk
    ///
    /// # Arguments
    /// * `path` - Path to load index from (e.g., "index.bin")
    /// * `dim` - Expected embedding dimension
    pub fn load<P: AsRef<Path>>(path: P, dim: usize) -> Result<Self> {
        let path_ref = path.as_ref();
        let dir = path_ref.parent().unwrap_or(Path::new("."));
        let filename = path_ref.file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("hnsw_index");

        // Check if files exist
        let graph_file = dir.join(format!("{}.hnsw.graph", filename));
        let data_file = dir.join(format!("{}.hnsw.data", filename));

        if !graph_file.exists() || !data_file.exists() {
            anyhow::bail!("HNSW index files not found: {:?} or {:?}", graph_file, data_file);
        }

        println!("📂 Loading HNSW index from {:?}", dir);

        // Load the HNSW index using HnswIo
        // Note: We leak HnswIo because the loaded Hnsw holds references to it
        // This is acceptable since the index lives for the lifetime of the app
        let hnsw_io = Box::leak(Box::new(HnswIo::new(dir, filename)));

        match hnsw_io.load_hnsw::<f32, DistL2>() {
            Ok(hnsw) => {
                let loaded_nb = hnsw.get_nb_point();
                println!("✅ Loaded HNSW index with {} vectors", loaded_nb);

                Ok(Self {
                    hnsw,
                    database: None,
                    dim,
                })
            }
            Err(e) => {
                anyhow::bail!("Failed to load HNSW index: {:?}", e)
            }
        }
    }

    /// Get embedding dimension
    pub fn dimension(&self) -> usize {
        self.dim
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_vector_index_creation() {
        let index = VectorIndex::new(384, 16, 200).unwrap();
        assert_eq!(index.dimension(), 384);
        assert!(index.is_empty());
    }

    #[test]
    fn test_add_and_search() {
        let mut index = VectorIndex::new(384, 16, 200).unwrap();

        // Add some test vectors
        let vec1 = vec![0.5; 384];
        let vec2 = vec![0.8; 384];
        let vec3 = vec![0.2; 384];

        index.add_embedding(1, &vec1).unwrap();
        index.add_embedding(2, &vec2).unwrap();
        index.add_embedding(3, &vec3).unwrap();

        assert_eq!(index.len(), 3);

        // Search for nearest to vec1
        let query = vec![0.55; 384]; // Close to vec1
        let results = index.search(&query, 2, 50).unwrap();

        assert_eq!(results.len(), 2);
        // First result should be closest (chunk_id 1 most likely)
    }

    #[test]
    fn test_dimension_mismatch() {
        let mut index = VectorIndex::new(384, 16, 200).unwrap();
        let wrong_vec = vec![0.5; 128]; // Wrong dimension

        assert!(index.add_embedding(1, &wrong_vec).is_err());
    }
}
