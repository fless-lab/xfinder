// src/vector/chunker.rs
// Text chunking for semantic search

use anyhow::Result;

/// Configuration for text chunking
#[derive(Debug, Clone)]
pub struct ChunkConfig {
    /// Chunk size in tokens (default: 512)
    pub chunk_size: usize,
    
    /// Overlap between chunks in tokens (default: 128, ~25%)
    pub overlap: usize,
    
    /// Minimum chunk size to keep (default: 50)
    pub min_chunk_size: usize,
}

impl Default for ChunkConfig {
    fn default() -> Self {
        Self {
            // Smaller chunks = better semantic precision
            // 128 words ≈ 1 paragraph, ideal for sentence-transformers
            chunk_size: 128,
            overlap: 32,   // ~25% overlap
            min_chunk_size: 20,
        }
    }
}

/// Text chunk with metadata
#[derive(Debug, Clone)]
pub struct TextChunk {
    /// Chunk text
    pub text: String,
    
    /// Start position in original text (character offset)
    pub start: usize,
    
    /// End position in original text (character offset)
    pub end: usize,
    
    /// Chunk index (0-based)
    pub index: usize,
}

/// Text chunker for semantic search
pub struct Chunker {
    config: ChunkConfig,
}

impl Chunker {
    /// Create new chunker with default config
    pub fn new() -> Self {
        Self {
            config: ChunkConfig::default(),
        }
    }

    /// Create new chunker with custom config
    pub fn with_config(config: ChunkConfig) -> Self {
        Self { config }
    }

    /// Split text into overlapping chunks
    ///
    /// # Arguments
    /// * `text` - Input text to chunk
    ///
    /// # Returns
    /// Vec of text chunks with metadata
    pub fn chunk(&self, text: &str) -> Result<Vec<TextChunk>> {
        let mut chunks = Vec::new();

        // Simple word-based chunking (approximation of tokens)
        let words: Vec<&str> = text.split_whitespace().collect();
        
        if words.is_empty() {
            return Ok(chunks);
        }

        let mut chunk_index = 0;
        let mut start_word_idx = 0;

        while start_word_idx < words.len() {
            // Determine end of chunk
            let end_word_idx = (start_word_idx + self.config.chunk_size).min(words.len());
            
            // Extract chunk words
            let chunk_words = &words[start_word_idx..end_word_idx];
            
            // Skip if too small
            if chunk_words.len() < self.config.min_chunk_size && start_word_idx > 0 {
                break;
            }

            // Join words
            let chunk_text = chunk_words.join(" ");
            
            // Find character positions in original text
            let start_char = if start_word_idx == 0 {
                0
            } else {
                // Find position of first word in chunk
                text.find(chunk_words[0]).unwrap_or(0)
            };

            let end_char = if end_word_idx == words.len() {
                text.len()
            } else {
                // Find position after last word
                let last_word = chunk_words.last().unwrap();
                text.rfind(last_word)
                    .map(|pos| pos + last_word.len())
                    .unwrap_or(text.len())
            };

            chunks.push(TextChunk {
                text: chunk_text,
                start: start_char,
                end: end_char,
                index: chunk_index,
            });

            chunk_index += 1;

            // Move to next chunk with overlap
            let step = if self.config.overlap >= self.config.chunk_size {
                1 // At least move forward by 1 token
            } else {
                self.config.chunk_size - self.config.overlap
            };

            start_word_idx += step;

            // Prevent infinite loop
            if step == 0 {
                break;
            }
        }

        Ok(chunks)
    }

    /// Chunk text and return only the text strings
    pub fn chunk_text(&self, text: &str) -> Result<Vec<String>> {
        Ok(self.chunk(text)?.into_iter().map(|c| c.text).collect())
    }
}

impl Default for Chunker {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_chunking_basic() {
        let chunker = Chunker::new();
        let text = "This is a test. ".repeat(600); // ~600 words
        
        let chunks = chunker.chunk(&text).unwrap();
        
        // Should have multiple chunks with overlap
        assert!(chunks.len() > 1);
        
        // First chunk should start at 0
        assert_eq!(chunks[0].index, 0);
        
        // Chunks should have sequential indices
        for (i, chunk) in chunks.iter().enumerate() {
            assert_eq!(chunk.index, i);
        }
    }

    #[test]
    fn test_chunking_small_text() {
        let chunker = Chunker::new();
        let text = "Short text.";
        
        let chunks = chunker.chunk(text).unwrap();
        
        // Should have exactly 1 chunk
        assert_eq!(chunks.len(), 1);
        assert_eq!(chunks[0].text, text);
    }

    #[test]
    fn test_chunking_empty() {
        let chunker = Chunker::new();
        let text = "";
        
        let chunks = chunker.chunk(text).unwrap();
        
        assert!(chunks.is_empty());
    }

    #[test]
    fn test_custom_config() {
        let config = ChunkConfig {
            chunk_size: 100,
            overlap: 25,
            min_chunk_size: 10,
        };
        let chunker = Chunker::with_config(config);
        let text = "Word ".repeat(200); // 200 words
        
        let chunks = chunker.chunk(&text).unwrap();
        
        // Should have multiple chunks
        assert!(chunks.len() >= 2);
        
        // Chunks should be roughly 100 words
        let first_chunk_words: Vec<&str> = chunks[0].text.split_whitespace().collect();
        assert!(first_chunk_words.len() <= 100);
    }

    #[test]
    fn test_chunk_text_convenience() {
        let chunker = Chunker::new();
        let text = "This is a test. ".repeat(600);
        
        let chunk_texts = chunker.chunk_text(&text).unwrap();
        let chunks = chunker.chunk(&text).unwrap();
        
        assert_eq!(chunk_texts.len(), chunks.len());
        for (text, chunk) in chunk_texts.iter().zip(chunks.iter()) {
            assert_eq!(text, &chunk.text);
        }
    }
}
