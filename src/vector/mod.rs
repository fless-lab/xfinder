// src/vector/mod.rs
// Pure Rust vector search avec HNSW

pub mod hnsw_index;
pub mod embeddings;
pub mod chunker;

pub use hnsw_index::VectorIndex;
pub use embeddings::EmbeddingGenerator;
pub use chunker::{Chunker, ChunkConfig, TextChunk};
