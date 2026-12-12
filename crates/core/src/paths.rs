//! Normalizzazione *lessicale* dei percorsi (nessun accesso al disco, nessun symlink).
//! Serve a far coincidere `Diagnostic.file`, `Project::root` e le chiavi dei buffer aperti.

use std::path::{Component, Path, PathBuf};

/// Toglie i `.` e risolve i `..` senza toccare il file system.
/// `/a/./b/../c` -> `/a/c`; `..` oltre la radice assoluta si ferma alla radice;
/// i `..` iniziali di un percorso relativo si conservano. Percorso vuoto -> `.`.
pub fn normalize_path(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => match out.components().next_back() {
                Some(Component::Normal(_)) => {
                    out.pop();
                }
                Some(Component::RootDir) | Some(Component::Prefix(_)) => {}
                _ => out.push(".."),
            },
            altro => out.push(altro.as_os_str()),
        }
    }
    if out.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        out
    }
}

/// `p` risolto rispetto a `base` (se e' relativo) e normalizzato.
pub fn resolve_in(base: &Path, p: &Path) -> PathBuf {
    if p.is_absolute() {
        normalize_path(p)
    } else {
        normalize_path(&base.join(p))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toglie_punti_e_risolve_i_genitori() {
        assert_eq!(normalize_path(Path::new("/a/./b/../c")), PathBuf::from("/a/c"));
        assert_eq!(normalize_path(Path::new("a/b/../../c")), PathBuf::from("c"));
    }

    #[test]
    fn non_esce_dalla_radice() {
        assert_eq!(normalize_path(Path::new("/a/../..")), PathBuf::from("/"));
    }

    #[test]
    fn conserva_i_genitori_iniziali_dei_percorsi_relativi() {
        assert_eq!(normalize_path(Path::new("../x/./y")), PathBuf::from("../x/y"));
        assert_eq!(normalize_path(Path::new("a/../../x")), PathBuf::from("../x"));
    }

    #[test]
    fn vuoto_o_solo_punto() {
        assert_eq!(normalize_path(Path::new("")), PathBuf::from("."));
        assert_eq!(normalize_path(Path::new("./")), PathBuf::from("."));
        assert_eq!(normalize_path(Path::new("a/..")), PathBuf::from("."));
    }

    #[test]
    fn resolve_in_relativo_e_assoluto() {
        assert_eq!(
            resolve_in(Path::new("/p/sez"), Path::new("../main.tex")),
            PathBuf::from("/p/main.tex")
        );
        assert_eq!(
            resolve_in(Path::new("/p"), Path::new("/x/./y.tex")),
            PathBuf::from("/x/y.tex")
        );
        assert_eq!(
            resolve_in(Path::new("/p"), Path::new("./intro.tex")),
            PathBuf::from("/p/intro.tex")
        );
    }

    #[test]
    fn idempotente() {
        let p = normalize_path(Path::new("/a/b/../c/./d"));
        assert_eq!(normalize_path(&p), p);
    }
}
