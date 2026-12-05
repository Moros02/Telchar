//! Tipi condivisi tra i crate. Nessuna dipendenza dalla GUI.

pub mod artifacts;
pub mod completion;
pub mod cwl;
pub mod diagnostic;
pub mod location;
pub mod magic;
pub mod outline;
pub mod profile;
pub mod project;
pub mod syntax;

pub use artifacts::BuildArtifacts;
pub use completion::{filter_candidates, CompletionCandidate, CompletionCategory};
pub use diagnostic::{merge_diagnostics, Diagnostic, DiagnosticSource, Severity};
pub use location::{PdfLocation, SourceLocation};
pub use magic::parse_magic_comments;
pub use outline::{flatten_outline, nest_by_level, OutlineSymbol, SymbolKind};
pub use profile::{BuildProfile, Engine, PostStep, Preset};
pub use project::{MagicComments, Project};
pub use syntax::{CommandArgContext, DocumentZone, SyntaxContext};
