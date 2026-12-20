use crate::chunk::content_hash;
use thiserror::Error;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DocumentMediaType {
    PlainText,
    Markdown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ChunkingConfig {
    max_chunk_chars: usize,
}

impl ChunkingConfig {
    pub fn new(max_chunk_chars: usize) -> Result<Self, RagError> {
        if max_chunk_chars == 0 {
            return Err(RagError::InvalidChunkingConfiguration(
                "max_chunk_chars must be greater than zero".to_owned(),
            ));
        }
        Ok(Self { max_chunk_chars })
    }
}

impl Default for ChunkingConfig {
    fn default() -> Self {
        Self {
            max_chunk_chars: 800,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SemanticChunk {
    pub chunk_index: usize,
    pub page_number: usize,
    pub section: Option<String>,
    pub content: String,
    pub content_sha256: String,
}

#[derive(Debug, Error)]
pub enum RagError {
    #[error("invalid chunking configuration: {0}")]
    InvalidChunkingConfiguration(String),
    #[error("invalid source: {0}")]
    InvalidSource(String),
}

pub fn chunk_source(
    source: &str,
    media_type: DocumentMediaType,
    config: ChunkingConfig,
) -> Result<Vec<SemanticChunk>, RagError> {
    if source.trim().is_empty() {
        return Err(RagError::InvalidSource(
            "source must contain non-whitespace text".to_owned(),
        ));
    }
    let mut chunks = Vec::new();
    match media_type {
        DocumentMediaType::PlainText => {
            for paragraph in paragraphs(source) {
                for content in split_long_text(&paragraph, config.max_chunk_chars) {
                    push_chunk(&mut chunks, 1, None, content);
                }
            }
        }
        DocumentMediaType::Markdown => {
            let mut heading_path = Vec::new();
            for (page_index, page) in source.split('\u{000c}').enumerate() {
                let page_number = page_index + 1;
                for paragraph in markdown_paragraphs(page, &mut heading_path) {
                    let section = if heading_path.is_empty() {
                        None
                    } else {
                        Some(heading_path.join(" > "))
                    };
                    push_chunk(&mut chunks, page_number, section, paragraph);
                }
            }
        }
    }
    if chunks.is_empty() {
        return Err(RagError::InvalidSource(
            "source contains no chunkable text".to_owned(),
        ));
    }
    Ok(chunks)
}

fn paragraphs(source: &str) -> Vec<String> {
    source
        .split("\n\n")
        .map(str::trim)
        .filter(|paragraph| !paragraph.is_empty())
        .map(str::to_owned)
        .collect()
}

fn markdown_paragraphs(source: &str, heading_path: &mut Vec<String>) -> Vec<String> {
    let mut paragraphs = Vec::new();
    let mut current = String::new();
    let mut has_content = false;
    for line in source.lines() {
        let trimmed = line.trim_end();
        if trimmed.is_empty() {
            if has_content {
                paragraphs.push(current.trim().to_owned());
                current.clear();
                has_content = false;
            } else if !current.is_empty() {
                current.push('\n');
            }
            continue;
        }
        if let Some(level) = heading_level(trimmed) {
            if has_content {
                paragraphs.push(current.trim().to_owned());
                current.clear();
                has_content = false;
            } else {
                current.clear();
            }
            let title = trimmed[level..].trim();
            heading_path.truncate(level.saturating_sub(1));
            heading_path.push(title.to_owned());
        }
        if !current.is_empty() {
            current.push('\n');
        }
        current.push_str(trimmed);
        if heading_level(trimmed).is_none() {
            has_content = true;
        }
    }
    if has_content && !current.trim().is_empty() {
        paragraphs.push(current.trim().to_owned());
    }
    paragraphs
}

fn heading_level(line: &str) -> Option<usize> {
    let level = line
        .chars()
        .take_while(|character| *character == '#')
        .count();
    if level > 0 && line.chars().nth(level).is_some_and(char::is_whitespace) {
        Some(level)
    } else {
        None
    }
}

fn split_long_text(text: &str, max_chars: usize) -> Vec<String> {
    let mut remaining = text.trim();
    let mut chunks = Vec::new();
    while remaining.chars().count() > max_chars {
        let prefix = remaining.chars().take(max_chars).collect::<String>();
        let split_at = prefix
            .rfind(char::is_whitespace)
            .filter(|index| *index > 0)
            .unwrap_or(prefix.len());
        let (head, tail) = remaining.split_at(split_at);
        if !head.trim().is_empty() {
            chunks.push(head.trim().to_owned());
        }
        remaining = tail.trim_start();
    }
    if !remaining.is_empty() {
        chunks.push(remaining.to_owned());
    }
    chunks
}

fn push_chunk(
    chunks: &mut Vec<SemanticChunk>,
    page_number: usize,
    section: Option<String>,
    content: String,
) {
    chunks.push(SemanticChunk {
        chunk_index: chunks.len(),
        page_number,
        section,
        content_sha256: content_hash(&content),
        content,
    });
}
