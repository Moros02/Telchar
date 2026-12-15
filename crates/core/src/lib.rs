//! Tipi condivisi tra i crate. Nessuna dipendenza dalla GUI.

pub mod artifacts;
pub mod build_options;
pub mod completion;
pub mod cwl;
pub mod diagnostic;
pub mod keybindings;
pub mod location;
pub mod magic;
pub mod outline;
pub mod paths;
pub mod profile;
pub mod project;
pub mod settings;
pub mod syntax;
pub mod theme;
pub mod theme_import;

pub use artifacts::BuildArtifacts;
pub use build_options::{
    dividi_catena_pipe, espandi_segnaposto_comando, risolvi_catena, risolvi_comando_utente,
    tokenizza_comando, AdditionalSearchPaths, BuildOptions, CommandContext, CommandResolveError,
    CompilationFlags, MetaCommands, ResolvedStep, StdoutPolicy, UserCommand,
};
pub use completion::{filter_candidates, CompletionCandidate, CompletionCategory};
pub use diagnostic::{merge_diagnostics, resolve_files, Diagnostic, DiagnosticSource, Severity};
pub use keybindings::*;
pub use location::{PdfLocation, SourceLocation};
pub use magic::parse_magic_comments;
pub use outline::{flatten_outline, nest_by_level, OutlineSymbol, SymbolKind};
pub use paths::{normalize_path, resolve_in};
pub use profile::{BuildProfile, Engine, PostStep, Preset};
pub use project::{
    contiene_documentclass, is_project_source, ordina_sorgenti, risolvi_radice, MagicComments,
    Project,
};
pub use settings::{
    aggiorna_build_options_in_toml, aggiorna_keybindings_in_toml, risolvi_motore, BuildSettings,
    Settings, SettingsError, SettingsFile, ToolPaths,
};
pub use syntax::{CommandArgContext, DocumentZone, SyntaxContext};
pub use theme::{
    EditorSurfaceColors, EditorSyntaxColors, EditorTheme, RgbColor, RgbaColor, TokenStyleFlags,
    THEME_SCHEMA_HEADER,
};
pub use theme_import::{
    import_all_and_normalize, import_and_normalize, slugify_theme_id, ImportedTheme,
    ThemeImportError, ThemeImportKind,
};
