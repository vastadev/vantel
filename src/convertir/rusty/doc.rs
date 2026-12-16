//! Documents: the converter's family of word-processor and book files (the maintainer's "support everything" for documents, 2026-12-10).
//! Every source is read into one small model ([`Document`]: headings, paragraphs with bold / italic / code / links, lists, code
//! blocks, quotes, tables, rules and pictures) and every target is written from it, so a new pair costs one reader or one writer:
//!
//! * TXT, Markdown, HTML → PDF, DOCX (our own PDF writer in `pdf.rs`, our own DOCX writer in `doc_write.rs`);
//! * DOCX, EPUB, ODT → TXT, Markdown, HTML.
//!
//! What a pair cannot keep is said, not hidden: [`Converted::notes`] lists it ("3 pictures were left out", "headers and footers are
//! not carried"), and the interface and the command line show those words beside the result. Page layout of a word-processor file
//! (columns, floating shapes, headers, footers, comments) is never claimed to be kept.

use std::path::{Path, PathBuf};

use anyhow::Context;

/// A text format of the document family, source or target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocFormat {
    Txt,
    Md,
    Html,
    Docx,
    Epub,
    Odt,
    Pdf,
}

impl DocFormat {
    /// The format of an extension (lower case, no dot), when it is one this family reads.
    pub fn source_of_ext(ext: &str) -> Option<DocFormat> {
        match ext {
            "txt" | "text" => Some(DocFormat::Txt),
            "md" | "markdown" => Some(DocFormat::Md),
            "html" | "htm" | "xhtml" => Some(DocFormat::Html),
            "docx" => Some(DocFormat::Docx),
            "epub" => Some(DocFormat::Epub),
            "odt" => Some(DocFormat::Odt),
            _ => None,
        }
    }

    pub fn ext(self) -> &'static str {
        match self {
            DocFormat::Txt => "txt",
            DocFormat::Md => "md",
            DocFormat::Html => "html",
            DocFormat::Docx => "docx",
            DocFormat::Epub => "epub",
            DocFormat::Odt => "odt",
            DocFormat::Pdf => "pdf",
        }
    }

    /// The name in the interface (the same in every language).
    pub fn label(self) -> &'static str {
        match self {
            DocFormat::Txt => "TXT",
            DocFormat::Md => "Markdown",
            DocFormat::Html => "HTML",
            DocFormat::Docx => "DOCX",
            DocFormat::Epub => "EPUB",
            DocFormat::Odt => "ODT",
            DocFormat::Pdf => "PDF",
        }
    }

    /// What a file of this format can be turned into by this family (TXT, Markdown and HTML into one another is `text.rs`'s).
    fn targets(self) -> &'static [DocFormat] {
        match self {
            DocFormat::Txt | DocFormat::Md | DocFormat::Html => &[DocFormat::Pdf, DocFormat::Docx],
            DocFormat::Docx | DocFormat::Epub => &[DocFormat::Txt, DocFormat::Md, DocFormat::Html],
            DocFormat::Odt => &[DocFormat::Txt, DocFormat::Md, DocFormat::Html],
            DocFormat::Pdf => &[],
        }
    }
}

/// The targets of this family for a selection of files with these extensions (lower case, no dot): the ones every file can be turned
/// into. Nothing when the selection is empty or one of the files is not read by this family.
pub fn document_targets<'a>(exts: impl IntoIterator<Item = &'a str>) -> Vec<DocFormat> {
    let mut common: Option<Vec<DocFormat>> = None;
    for ext in exts {
        let Some(f) = DocFormat::source_of_ext(ext) else { return Vec::new() };
        common = Some(match common {
            None => f.targets().to_vec(),
            Some(so_far) => so_far.into_iter().filter(|t| f.targets().contains(t)).collect(),
        });
    }
    common.unwrap_or_default()
}

/// Whether a file with this extension is one only this family reads (a word-processor file or a book, not plain text).
pub fn is_document_source(ext: &str) -> bool {
    matches!(DocFormat::source_of_ext(ext), Some(DocFormat::Docx | DocFormat::Epub | DocFormat::Odt))
}

/// A picture inside a document: PNG or JPEG bytes (anything else was turned into PNG when it was read).
#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    pub data: Vec<u8>,
    /// `"png"` or `"jpg"`.
    pub ext: &'static str,
    pub width: u32,
    pub height: u32,
    pub alt: String,
}

/// A run of text with one look.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Span {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub link: Option<String>,
}

impl Span {
    pub fn plain(text: impl Into<String>) -> Span {
        Span { text: text.into(), ..Span::default() }
    }

    /// A hard line break inside a paragraph.
    pub fn line_break() -> Span {
        Span::plain("\n")
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Heading(u8, Vec<Span>),
    Para(Vec<Span>),
    List { ordered: bool, start: u32, items: Vec<Vec<Block>> },
    Code(String),
    Quote(Vec<Block>),
    /// Rows of cells of text; the first row is a header when `header`.
    Table { rows: Vec<Vec<Vec<Span>>>, header: bool },
    Rule,
    Image(Image),
}

/// What a source was read into.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Document {
    pub title: String,
    pub blocks: Vec<Block>,
    /// What the reader could not keep (said once each, with counts).
    pub notes: Vec<String>,
}

/// The result of one file's conversion.
#[derive(Debug)]
pub struct Converted {
    pub files: Vec<PathBuf>,
    /// What was not kept, in words for the person; empty when everything was.
    pub notes: Vec<String>,
}

/// A source file larger than this is not read (it is read whole, and a word-processor file inflates).
pub const MAX_DOC_BYTES: u64 = 256 * 1024 * 1024;

/// Reads the file `source` (of the format its extension says) into a [`Document`].
pub fn read_document(source: &Path) -> anyhow::Result<Document> {
    let from = DocFormat::source_of_ext(&super::ext_of(source)).ok_or_else(|| anyhow::anyhow!("{} is not a document the converter takes", source.display()))?;
    let size = std::fs::metadata(source).with_context(|| source.display().to_string())?.len();
    anyhow::ensure!(size <= MAX_DOC_BYTES, "the file is larger than {} MB", MAX_DOC_BYTES / 1024 / 1024);
    let title = source.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let dir = source.parent().unwrap_or_else(|| Path::new("."));
    let mut doc = match from {
        DocFormat::Txt => super::doc_read::plain(&super::text::decode_text(&std::fs::read(source)?)),
        DocFormat::Md => super::doc_read::markdown(&super::text::decode_text(&std::fs::read(source)?), Some(dir)),
        DocFormat::Html => super::doc_read::html(&super::text::decode_text(&std::fs::read(source)?), Some(dir)),
        DocFormat::Docx => super::doc_read::docx(&std::fs::read(source)?)?,
        DocFormat::Epub => super::doc_read::epub(&std::fs::read(source)?)?,
        DocFormat::Odt => super::doc_read::odt(&std::fs::read(source)?)?,
        DocFormat::Pdf => anyhow::bail!("PDF is read by the system's own renderer, not as a document"),
    };
    if doc.title.is_empty() {
        doc.title = title;
    }
    Ok(doc)
}

/// Writes `doc` as format `to` into bytes. The notes the writer adds (what the target cannot hold) are appended to `notes`.
pub fn write_document(doc: &Document, to: DocFormat, notes: &mut Vec<String>) -> anyhow::Result<Vec<u8>> {
    match to {
        DocFormat::Txt => Ok(super::doc_write::txt(doc, notes).into_bytes()),
        DocFormat::Md => Ok(super::doc_write::markdown(doc, notes).into_bytes()),
        DocFormat::Html => Ok(super::doc_write::html(doc).into_bytes()),
        DocFormat::Docx => super::doc_write::docx(doc, notes),
        DocFormat::Pdf | DocFormat::Epub | DocFormat::Odt => anyhow::bail!("{} cannot be written by the converter", to.label()),
    }
}

/// The text of spans, as one string (breaks as line ends).
pub fn spans_text(spans: &[Span]) -> String {
    spans.iter().map(|s| s.text.as_str()).collect()
}

