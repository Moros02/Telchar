//! Orchestrazione della compilazione LaTeX. Nessuna dipendenza dalla GUI.

pub mod bib;
pub mod log;
pub mod plan;
pub mod process;
pub mod run;

pub use bib::{AuxFingerprint, BibStamp};
pub use plan::{comando_post, expected_artifacts, plan, CommandSpec};
pub use run::{
    start, BuildCanceller, BuildEvent, BuildHandle, BuildId, BuildRequest, CompileError,
    CompileOutput, EventReceiver, MAX_PASSATE_TEX,
};
pub use telchar_core::BuildArtifacts;
