use sha2::{Digest, Sha256};
use thiserror::Error;

const MAX_DOCUMENT_BYTES: usize = 1_048_576;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChunkDraft {
    pub index: usize,
    pub page_number: Option<u32>,
    pub section_title: Option<String>,
    pub content: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IngestedText {
    pub text: String,
    pub sha256: String,
}

#[derive(Debug, Error)]
pub enum IngestError {
    #[error("document must be valid UTF-8 text")]
    InvalidUtf8,
    #[error("document exceeds the 1 MiB plain-text limit")]
    TooLarge,
    #[error("document contains an unsupported control character")]
    UnsupportedControlCharacter,
}

pub fn ingest_text(bytes: &[u8]) -> Result<IngestedText, IngestError> {
    if bytes.len() > MAX_DOCUMENT_BYTES {
        return Err(IngestError::TooLarge);
    }
    if bytes
        .iter()
        .any(|byte| *byte == 0 || (*byte < 0x20 && !matches!(*byte, b'\n' | b'\r' | b'\t')))
    {
        return Err(IngestError::UnsupportedControlCharacter);
    }
    let text = std::str::from_utf8(bytes)
        .map_err(|_| IngestError::InvalidUtf8)?
        .to_owned();
    Ok(IngestedText {
        sha256: hex_digest(text.as_bytes()),
        text,
    })
}

pub fn chunk_document(text: &str) -> Result<Vec<ChunkDraft>, IngestError> {
    let ingested = ingest_text(text.as_bytes())?;
    let mut chunks = Vec::new();
    let mut page_number = None;
    let mut section_title = None;
    let mut paragraph = String::new();

    for line in ingested.text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            flush_paragraph(&mut chunks, &mut paragraph, page_number, &section_title);
            continue;
        }
        if let Some(page) = parse_page_heading(trimmed) {
            flush_paragraph(&mut chunks, &mut paragraph, page_number, &section_title);
            page_number = Some(page);
            section_title = None;
            continue;
        }
        if let Some(heading) = trimmed.strip_prefix('#') {
            flush_paragraph(&mut chunks, &mut paragraph, page_number, &section_title);
            section_title = Some(heading.trim_start_matches('#').trim().to_owned());
            continue;
        }
        if !paragraph.is_empty() {
            paragraph.push('\n');
        }
        paragraph.push_str(trimmed);
    }
    flush_paragraph(&mut chunks, &mut paragraph, page_number, &section_title);
    Ok(chunks)
}

fn parse_page_heading(line: &str) -> Option<u32> {
    let rest = line.strip_prefix("## Page ")?;
    let number = rest
        .split(|character: char| character == ':' || character.is_whitespace())
        .next()?;
    number.parse().ok()
}

fn flush_paragraph(
    chunks: &mut Vec<ChunkDraft>,
    paragraph: &mut String,
    page_number: Option<u32>,
    section_title: &Option<String>,
) {
    let content = paragraph.trim();
    if content.is_empty() {
        paragraph.clear();
        return;
    }
    chunks.push(ChunkDraft {
        index: chunks.len(),
        page_number,
        section_title: section_title.clone(),
        content: content.to_owned(),
    });
    paragraph.clear();
}

pub fn content_hash(content: &str) -> String {
    hex_digest(content.as_bytes())
}

fn hex_digest(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut output = String::with_capacity(64);
    for byte in digest {
        output.push_str(&format!("{byte:02x}"));
    }
    output
}
