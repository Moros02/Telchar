use crate::profile::Engine;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct Project {
    /// File radice da compilare (puo' differire dal file aperto nell'editor).
    pub root: PathBuf,
}

impl Project {
    pub fn dir(&self) -> &Path {
        self.root
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."))
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct MagicComments {
    pub root: Option<PathBuf>,
    pub program: Option<Engine>,
    pub encoding: Option<String>,
}
