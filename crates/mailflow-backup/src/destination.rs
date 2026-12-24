//! Onde as cópias ficam. O contrato é pequeno para caber em outros destinos
//! (o Google Drive fica em `mailflow-drive`); nomes são sempre gerados pelo MailFlow.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

pub trait Destination: Send + Sync {
    /// Publica um arquivo inteiro: quem lê vê o arquivo completo ou nenhum.
    fn put(&self, name: &str, from: &Path) -> io::Result<()>;
    fn open(&self, name: &str) -> io::Result<Box<dyn Read>>;
    /// Arquivos completos de uma pasta: (nome, tamanho). Pasta ausente = vazio.
    fn list(&self, dir: &str) -> io::Result<Vec<(String, u64)>>;
    fn remove(&self, name: &str) -> io::Result<()>;
    /// Bytes livres, se o destino souber informar.
    fn free_space(&self) -> Option<u64>;
    /// Verdadeiro se `put` só termina com o destino confirmando o SHA-256 do
    /// que guardou. Dispensa baixar de novo cada pacote para conferir.
    fn confirms_content(&self) -> bool {
        false
    }
    /// Última leitura que parou por falha do destino, e não por arquivo
    /// danificado. Os leitores de cima (tar, zstd, age) escondem o motivo.
    fn take_read_failure(&self) -> Option<io::Error> {
        None
    }
}

/// Um arquivo do destino lido da cópia local que acabou de ser enviada.
pub(crate) struct Sent<'a> {
    pub dest: &'a dyn Destination,
    pub name: &'a str,
    pub local: &'a Path,
}

impl Destination for Sent<'_> {
    fn put(&self, name: &str, from: &Path) -> io::Result<()> {
        self.dest.put(name, from)
    }
    fn open(&self, name: &str) -> io::Result<Box<dyn Read>> {
        if name == self.name {
            return Ok(Box::new(File::open(self.local)?));
        }
        self.dest.open(name)
    }
    fn list(&self, dir: &str) -> io::Result<Vec<(String, u64)>> {
        self.dest.list(dir)
    }
    fn remove(&self, name: &str) -> io::Result<()> {
        self.dest.remove(name)
    }
    fn free_space(&self) -> Option<u64> {
        self.dest.free_space()
    }
}

/// Pasta neste computador, em disco externo ou na rede.
pub struct LocalFolder {
    root: PathBuf,
}

impl LocalFolder {
    /// `root` = pasta deste backup (já com o identificador).
    pub fn new(root: PathBuf) -> Self {
        LocalFolder { root }
    }

    fn path(&self, name: &str) -> io::Result<PathBuf> {
        let ok = !name.is_empty()
            && name.split('/').all(|p| {
                !p.is_empty()
                    && !p.starts_with('.')
                    && p.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
            });
        if !ok {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        Ok(name.split('/').fold(self.root.clone(), |p, s| p.join(s)))
    }
}

impl Destination for LocalFolder {
    fn put(&self, name: &str, from: &Path) -> io::Result<()> {
        let to = self.path(name)?;
        let dir = to.parent().ok_or(io::ErrorKind::InvalidInput)?;
        fs::create_dir_all(dir)?;
        let tmp = dir.join(format!(".{}.parcial", uuid::Uuid::new_v4().simple()));
        let copy = || -> io::Result<()> {
            let mut src = File::open(from)?;
            let mut out = File::create_new(&tmp)?;
            let mut buf = vec![0u8; 256 * 1024];
            loop {
                let n = src.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                out.write_all(&buf[..n])?;
            }
            out.sync_all()?;
            drop(out);
            fs::rename(&tmp, &to)
        };
        let r = copy();
        if r.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        r
    }

    fn open(&self, name: &str) -> io::Result<Box<dyn Read>> {
        Ok(Box::new(File::open(self.path(name)?)?))
    }

    fn list(&self, dir: &str) -> io::Result<Vec<(String, u64)>> {
        let rd = match fs::read_dir(self.path(dir)?) {
            Ok(rd) => rd,
            // A pasta do backup precisa existir; a subpasta pode não ter nascido.
            Err(e) if e.kind() == io::ErrorKind::NotFound && self.root.is_dir() => {
                return Ok(Vec::new());
            }
            Err(e) => return Err(e),
        };
        let mut out = Vec::new();
        for e in rd {
            let e = e?;
            let name = e.file_name().to_string_lossy().into_owned();
            let meta = e.metadata()?;
            if meta.is_file() && !name.starts_with('.') {
                out.push((name, meta.len()));
            }
        }
        Ok(out)
    }

    fn remove(&self, name: &str) -> io::Result<()> {
        match fs::remove_file(self.path(name)?) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            r => r,
        }
    }

    fn free_space(&self) -> Option<u64> {
        mailflow_storage::profile::free_space(&self.root)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_never_leave_the_folder() {
        let d = LocalFolder::new(PathBuf::from("base"));
        for bad in [
            "", "..", "a/../b", "/a", "a\\b", "C:x", "a//b", ".oculto", "a/.b",
        ] {
            assert!(d.path(bad).is_err(), "{bad}");
        }
        assert_eq!(
            d.path("packs/ab.age").unwrap(),
            Path::new("base").join("packs").join("ab.age")
        );
    }
}
