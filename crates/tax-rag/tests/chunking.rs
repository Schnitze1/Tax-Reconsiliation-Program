use tax_rag::{ChunkingConfig, DocumentMediaType, RagError, chunk_source};

#[test]
fn markdown_chunks_preserve_page_section_and_paragraph_boundaries() {
    let source = "# Alpha\n\nFirst paragraph stays whole.\n\n\
                  Second paragraph also stays whole.\n\x0C\
                  ## Beta\n\nThird paragraph is page two.\n\n\
                  Fourth paragraph remains separate.";

    let chunks = chunk_source(
        source,
        DocumentMediaType::Markdown,
        ChunkingConfig::new(48).expect("valid test chunk size"),
    )
    .expect("Markdown should chunk");

    assert_eq!(chunks.len(), 4);
    assert_eq!(
        chunks
            .iter()
            .map(|chunk| chunk.page_number)
            .collect::<Vec<_>>(),
        vec![1, 1, 2, 2]
    );
    assert_eq!(
        chunks
            .iter()
            .map(|chunk| chunk.section.as_deref())
            .collect::<Vec<_>>(),
        vec![
            Some("Alpha"),
            Some("Alpha"),
            Some("Alpha > Beta"),
            Some("Alpha > Beta")
        ]
    );
    assert_eq!(chunks[0].content, "# Alpha\n\nFirst paragraph stays whole.");
    assert_eq!(chunks[1].content, "Second paragraph also stays whole.");
    assert_eq!(chunks[2].content, "## Beta\n\nThird paragraph is page two.");
    assert_eq!(chunks[3].content, "Fourth paragraph remains separate.");
    assert!(chunks.iter().all(|chunk| chunk.content_sha256.len() == 64));
    assert_eq!(
        chunks
            .iter()
            .map(|chunk| chunk.chunk_index)
            .collect::<Vec<_>>(),
        vec![0, 1, 2, 3]
    );
}

#[test]
fn long_unicode_paragraph_is_split_only_at_utf8_boundaries() {
    let source = "αβγδ εζηθ ".repeat(20);
    let chunks = chunk_source(
        source.trim(),
        DocumentMediaType::PlainText,
        ChunkingConfig::new(64).expect("valid test chunk size"),
    )
    .expect("Unicode text should chunk");

    assert!(chunks.len() > 1);
    assert!(chunks.iter().all(|chunk| {
        !chunk.content.is_empty()
            && chunk.content.chars().count() <= 64
            && chunk.page_number == 1
            && chunk.section.is_none()
    }));
}

#[test]
fn invalid_chunk_size_and_blank_source_are_rejected() {
    assert!(matches!(
        ChunkingConfig::new(0),
        Err(RagError::InvalidChunkingConfiguration(_))
    ));
    assert!(matches!(
        chunk_source(
            " \n\x0C ",
            DocumentMediaType::PlainText,
            ChunkingConfig::default(),
        ),
        Err(RagError::InvalidSource(_))
    ));
}
