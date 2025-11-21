// src/extractors.rs
// Document content extractors (PDF, DOCX, plain text)

use anyhow::Result;
use std::path::Path;

/// Extract text content from a file based on its extension
pub fn extract_text_from_file<P: AsRef<Path>>(path: P) -> Result<String> {
    let path_ref = path.as_ref();
    let extension = path_ref
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();

    match extension.as_str() {
        "pdf" => extract_from_pdf(path_ref),
        "docx" => extract_from_docx(path_ref),
        // Plain text files
        "txt" | "md" | "rs" | "toml" | "json" | "xml" | "html" | "css" | "js" | "ts" |
        "py" | "java" | "cpp" | "c" | "h" | "hpp" | "go" | "rb" | "php" | "sh" |
        "bat" | "ps1" | "yaml" | "yml" | "ini" | "conf" | "log" => {
            std::fs::read_to_string(path_ref)
                .map_err(|e| anyhow::anyhow!("Failed to read text file: {}", e))
        }
        _ => {
            // Try as text, fallback to error
            std::fs::read_to_string(path_ref)
                .map_err(|e| anyhow::anyhow!("Unsupported or binary file: {}", e))
        }
    }
}

/// Extract text from PDF file
fn extract_from_pdf<P: AsRef<Path>>(path: P) -> Result<String> {
    let bytes = std::fs::read(path.as_ref())?;

    match pdf_extract::extract_text_from_mem(&bytes) {
        Ok(text) => {
            if text.trim().is_empty() {
                anyhow::bail!("PDF contains no extractable text (might be image-based)");
            }
            Ok(text)
        }
        Err(e) => {
            anyhow::bail!("Failed to extract PDF text: {}", e)
        }
    }
}

/// Extract text from DOCX file
fn extract_from_docx<P: AsRef<Path>>(path: P) -> Result<String> {
    use docx_rs::*;

    let bytes = std::fs::read(path.as_ref())?;

    match read_docx(&bytes) {
        Ok(docx) => {
            // Extract text from all paragraphs
            let mut text = String::new();

            // Traverse document structure to extract text
            for child in docx.document.children {
                match child {
                    DocumentChild::Paragraph(para) => {
                        for run_child in para.children {
                            if let ParagraphChild::Run(run) = run_child {
                                for run_child in run.children {
                                    if let RunChild::Text(text_node) = run_child {
                                        text.push_str(&text_node.text);
                                    }
                                }
                            }
                        }
                        text.push('\n');
                    }
                    DocumentChild::Table(_table) => {
                        // TODO: Extract text from table cells (API structure needs investigation)
                        text.push_str("[Table content]\n");
                    }
                    _ => {} // Ignore other document elements
                }
            }

            if text.trim().is_empty() {
                anyhow::bail!("DOCX contains no extractable text");
            }

            Ok(text)
        }
        Err(e) => {
            anyhow::bail!("Failed to read DOCX file: {:?}", e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::NamedTempFile;

    #[test]
    fn test_extract_plain_text() {
        let mut file = NamedTempFile::new().unwrap();
        writeln!(file, "Hello, world!").unwrap();

        let content = extract_text_from_file(file.path()).unwrap();
        assert!(content.contains("Hello, world!"));
    }

    #[test]
    fn test_unsupported_extension() {
        let mut file = NamedTempFile::with_suffix(".bin").unwrap();
        file.write_all(&[0xFF, 0xFE, 0xFD]).unwrap();

        let result = extract_text_from_file(file.path());
        assert!(result.is_err());
    }
}
