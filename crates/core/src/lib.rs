//! Tipi condivisi tra i crate. Nessuna dipendenza dalla GUI.

pub mod artifacts;
pub mod diagnostic;
pub mod location;
pub mod magic;
pub mod profile;
pub mod project;

pub use artifacts::BuildArtifacts;
pub use diagnostic::{Diagnostic, DiagnosticSource, Severity};
pub use location::{PdfLocation, SourceLocation};
pub use magic::parse_magic_comments;
pub use profile::{BuildProfile, Engine, PostStep, Preset};
pub use project::{MagicComments, Project};
