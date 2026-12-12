//! Motore dati dell'autocompletamento combinato: dizionari `.cwl`/`.tcwl`, configurazione
//! utente (`supersede.tcwl`, `scores.tcwl` con frecency) e ranker a 4 fasce.
//!
//! Solo `std`: nessun runtime asincrono, nessuna GUI. Le uniche operazioni di I/O sono sincrone
//! e confinate in `user_config` (lettura, scrittura atomica) e `parser::load_dictionary`.

pub mod parser;
pub mod ranker;
pub mod user_config;

pub use parser::{
    command_key, decode_cwl_bytes, load_dictionary, parse_cwl, CwlDictionary, DictEntry, ZoneMask,
};
pub use ranker::{
    arg_kind, env_kind, frecency_bonus, frecency_weight, merge_and_rank, ArgKind, EnvKind,
    LocalSources, RankInput, RankOptions, RankTier, RankedCandidate, BONUS_CONTESTO, FRECENCY_MAX,
};
pub use user_config::{
    create_if_missing, now_unix_secs, parse_supersede, read_to_string_opt, write_atomic,
    ConfigError, FrequentEntry, ScoresConfig, SupersedeList, DEFAULT_SCORES, DEFAULT_SUPERSEDE,
};

/// Segnalazione non fatale durante la lettura di un file: la riga e' ignorata, il resto vale.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileWarning {
    /// 1-based.
    pub line: usize,
    pub message: String,
}
