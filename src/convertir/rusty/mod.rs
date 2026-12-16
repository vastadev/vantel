//! Piezas de RustyFiles 1.2.2 (c) 2026 Özer Güzel, licencia MIT (ver LICENCIA-MIT.txt), copiadas con
//! cambios menores: lector de Word, EPUB, ODT, Markdown y HTML; escritor de Word, Markdown, HTML y
//! texto; codificadores MP3 y JPEG XL. Se quitaron sus pruebas y lo que Vantel no usa.
#![allow(dead_code, clippy::all)]

pub mod doc;
mod doc_read;
mod doc_write;
pub mod jxl;
pub mod mp3;
mod mp3_tables;
mod text;

fn ext_of(p: &std::path::Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}
