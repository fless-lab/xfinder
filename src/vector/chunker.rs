// src/vector/chunker.rs
// Semantic sentence-based chunking for RAG
// Based on best practices: https://zilliz.com/learn/guide-to-chunking-strategies-for-rag

use anyhow::Result;

/// Configuration for text chunking
#[derive(Debug, Clone)]
pub struct ChunkConfig {
    /// Target chunk size in words (default: 200, ~250-300 tokens)
    pub chunk_size: usize,

    /// Number of sentences to overlap (default: 1)
    pub overlap_sentences: usize,

    /// Minimum chunk size in words (default: 30)
    pub min_chunk_size: usize,
}

impl Default for ChunkConfig {
    fn default() -> Self {
        Self {
            // 128 words ≈ 160-200 tokens for more granular semantic search
            // Smaller chunks = more precise retrieval + more candidates
            chunk_size: 128,
            overlap_sentences: 1,  // 1 sentence overlap for context continuity
            min_chunk_size: 25,    // Réduit aussi le minimum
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

/// Sentence-based semantic chunker for RAG
/// Splits at natural sentence boundaries for better semantic coherence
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

    /// Split text into sentences
    fn split_sentences(text: &str) -> Vec<&str> {
        // Split on sentence endings: . ! ? followed by space or end
        // Also handle newlines as potential sentence boundaries
        let mut sentences = Vec::new();
        let mut start = 0;
        let chars: Vec<char> = text.chars().collect();

        for (i, &c) in chars.iter().enumerate() {
            let is_sentence_end = (c == '.' || c == '!' || c == '?')
                && (i + 1 >= chars.len() || chars[i + 1].is_whitespace());

            // Also split on double newlines (paragraph breaks)
            let is_paragraph_break = c == '\n'
                && i + 1 < chars.len()
                && chars[i + 1] == '\n';

            if is_sentence_end || is_paragraph_break {
                let end = i + 1;
                let sentence = text.get(start..end).unwrap_or("").trim();
                if !sentence.is_empty() {
                    sentences.push(sentence);
                }
                start = end;
            }
        }

        // Add remaining text as last sentence
        if start < text.len() {
            let remaining = text.get(start..).unwrap_or("").trim();
            if !remaining.is_empty() {
                sentences.push(remaining);
            }
        }

        // If no sentences found (no punctuation), fall back to splitting by newlines
        if sentences.is_empty() && !text.trim().is_empty() {
            sentences = text.lines()
                .map(|l| l.trim())
                .filter(|l| !l.is_empty())
                .collect();
        }

        // If still empty, treat whole text as one sentence
        if sentences.is_empty() && !text.trim().is_empty() {
            sentences.push(text.trim());
        }

        sentences
    }

    /// Count words in text
    fn word_count(text: &str) -> usize {
        text.split_whitespace().count()
    }

    /// Split text into semantic chunks based on sentence boundaries
    ///
    /// # Arguments
    /// * `text` - Input text to chunk
    ///
    /// # Returns
    /// Vec of text chunks with metadata
    pub fn chunk(&self, text: &str) -> Result<Vec<TextChunk>> {
        let mut chunks = Vec::new();
        let sentences = Self::split_sentences(text);

        if sentences.is_empty() {
            return Ok(chunks);
        }

        let mut chunk_index = 0;
        let mut current_sentences: Vec<&str> = Vec::new();
        let mut current_word_count = 0;
        let mut chunk_start_char = 0;

        for sentence in &sentences {
            let sentence_words = Self::word_count(sentence);

            // If adding this sentence would exceed chunk_size, finalize current chunk
            if current_word_count + sentence_words > self.config.chunk_size
                && !current_sentences.is_empty()
            {
                // Create chunk from accumulated sentences
                let chunk_text = current_sentences.join(" ");
                let chunk_end_char = text.find(&chunk_text)
                    .map(|pos| pos + chunk_text.len())
                    .unwrap_or(text.len());

                chunks.push(TextChunk {
                    text: chunk_text,
                    start: chunk_start_char,
                    end: chunk_end_char,
                    index: chunk_index,
                });
                chunk_index += 1;

                // Keep last N sentences for overlap
                let overlap_start = current_sentences.len()
                    .saturating_sub(self.config.overlap_sentences);
                current_sentences = current_sentences[overlap_start..].to_vec();
                current_word_count = current_sentences.iter()
                    .map(|s| Self::word_count(s))
                    .sum();

                // Update start position
                if let Some(first) = current_sentences.first() {
                    chunk_start_char = text.find(*first).unwrap_or(0);
                }
            }

            // Add sentence to current chunk
            current_sentences.push(sentence);
            current_word_count += sentence_words;
        }

        // Don't forget the last chunk
        if !current_sentences.is_empty()
            && current_word_count >= self.config.min_chunk_size
        {
            let chunk_text = current_sentences.join(" ");
            chunks.push(TextChunk {
                text: chunk_text,
                start: chunk_start_char,
                end: text.len(),
                index: chunk_index,
            });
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
