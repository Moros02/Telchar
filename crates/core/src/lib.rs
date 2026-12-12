//! Tipi condivisi tra i crate. Nessuna dipendenza dalla GUI.

pub mod artifacts;
pub mod completion;
pub mod cwl;
pub mod diagnostic;
pub mod location;
pub mod magic;
pub mod outline;
pub mod paths;
pub mod profile;
pub mod project;
pub mod settings;
pub mod syntax;
pub mod theme;

pub use artifacts::BuildArtifacts;
pub use completion::{filter_candidates, CompletionCandidate, CompletionCategory};
pub use diagnostic::{merge_diagnostics, resolve_files, Diagnostic, DiagnosticSource, Severity};
pub use location::{PdfLocation, SourceLocation};
pub use magic::parse_magic_comments;
pub use outline::{flatten_outline, nest_by_level, OutlineSymbol, SymbolKind};
pub use paths::{normalize_path, resolve_in};
pub use profile::{BuildProfile, Engine, PostStep, Preset};
pub use project::{
    contiene_documentclass, is_project_source, ordina_sorgenti, risolvi_radice, MagicComments,
    Project,
};
pub use settings::{risolvi_motore, BuildSettings, Settings, SettingsError, SettingsFile, ToolPaths};
pub use syntax::{CommandArgContext, DocumentZone, SyntaxContext};
pub use theme::{EditorSurfaceColors, EditorSyntaxColors, EditorTheme, RgbColor, RgbaColor};
