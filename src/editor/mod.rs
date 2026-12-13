//! Vantel Notas (el editor de texto; las notas rapidas de la barra estan en `notas.rs`).

pub mod archivo;
pub mod texto;
mod color;
mod md;
mod ventana;

pub use ventana::ejecutar;
