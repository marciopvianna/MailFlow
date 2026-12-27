//! Pasta escolhida pelo usuário: um caminho no computador, um endereço
//! `content://` no Android (ADR 0030). O resto do app não precisa saber qual.

use std::fs::File;
use std::io;
use std::path::Path;

use mailflow_backup::{self as bk, BackupError, Destination};
use tauri::AppHandle;

use crate::commands::CmdError;

#[derive(Clone)]
pub(crate) struct Folder(At);

#[cfg(not(target_os = "android"))]
type At = std::path::PathBuf;
#[cfg(target_os = "android")]
type At = crate::documents::DocFolder;

/// Abre o diálogo do sistema. `None` = fechado sem escolher.
pub(crate) fn pick(app: &AppHandle, title: &str) -> Result<Option<Folder>, CmdError> {
    #[cfg(not(target_os = "android"))]
    {
        Ok(crate::pick_folder(app, title).map(Folder))
    }
    #[cfg(target_os = "android")]
    {
        let _ = (app, title);
        match crate::android::pick_tree() {
            Ok(uri) => Ok(uri.as_deref().map(Folder::from_text)),
            Err(_) => Err(CmdError::new(
                "destination",
                "Este celular não abriu a escolha de pastas.".into(),
            )),
        }
    }
}

#[cfg(not(target_os = "android"))]
impl Folder {
    /// Como foi guardada no banco.
    pub fn from_text(s: &str) -> Folder {
        Folder(s.into())
    }

    pub fn text(&self) -> String {
        self.0.to_string_lossy().into_owned()
    }

    /// Fica dentro da pasta de dados do MailFlow?
    pub fn inside(&self, root: &Path) -> bool {
        self.0.starts_with(root)
    }

    pub fn same_disk(&self, root: &Path) -> bool {
        crate::backup_cmds::same_disk(&self.0, root)
    }

    pub fn exists(&self) -> bool {
        self.0.is_dir()
    }

    /// Subpasta, criada se faltar.
    pub fn sub(&self, name: &str) -> io::Result<Folder> {
        let p = self.0.join(name);
        std::fs::create_dir_all(&p)?;
        Ok(Folder(p))
    }

    /// Arquivo novo; falha se o nome já existe.
    pub fn new_file(&self, name: &str) -> io::Result<File> {
        File::create_new(self.0.join(name))
    }

    /// Salva um anexo, com outro nome se este já existe.
    pub fn save(&self, name: &str, data: &[u8]) -> io::Result<()> {
        use crate::compose_cmds::{free_name, write_file};
        let name = free_name(name, |n| self.0.join(n).exists());
        write_file(&self.0.join(name), data)
    }

    pub fn free_space(&self) -> Option<u64> {
        mailflow_storage::profile::free_space(&self.0)
    }

    pub fn dest(&self) -> Box<dyn Destination> {
        Box::new(bk::LocalFolder::new(self.0.clone()))
    }

    pub fn backups(&self) -> Result<Vec<(Folder, bk::Marker)>, BackupError> {
        let all = bk::find_backups(&self.0)?;
        Ok(all.into_iter().map(|(p, m)| (Folder(p), m)).collect())
    }

    /// Mantém o acesso à pasta depois de fechar o app.
    pub fn keep(&self) -> io::Result<()> {
        Ok(())
    }

    pub fn let_go(&self) {}
}

#[cfg(target_os = "android")]
impl Folder {
    pub fn from_text(s: &str) -> Folder {
        Folder(crate::documents::DocFolder::new(
            std::sync::Arc::new(crate::android::Saf),
            s.to_string(),
        ))
    }

    pub fn text(&self) -> String {
        self.0.uri().to_string()
    }

    /// A área privada do app não aparece na escolha de pastas.
    pub fn inside(&self, _: &Path) -> bool {
        false
    }

    pub fn same_disk(&self, _: &Path) -> bool {
        crate::documents::on_this_phone(self.0.uri())
    }

    pub fn exists(&self) -> bool {
        use crate::documents::Documents;
        crate::android::Saf.children(self.0.uri()).is_ok()
    }

    pub fn sub(&self, name: &str) -> io::Result<Folder> {
        self.0.sub(name).map(Folder)
    }

    pub fn new_file(&self, name: &str) -> io::Result<File> {
        use crate::documents::Documents;
        let d = crate::android::Saf.create(self.0.uri(), name, false)?;
        crate::android::Saf.open(&d.uri, true)
    }

    /// O provedor também evita nome repetido, mas perde a extensão.
    pub fn save(&self, name: &str, data: &[u8]) -> io::Result<()> {
        use crate::documents::Documents;
        let there = crate::android::Saf.children(self.0.uri())?;
        let name = crate::compose_cmds::free_name(name, |n| there.iter().any(|d| d.name == n));
        let d = crate::android::Saf.create(self.0.uri(), &name, false)?;
        let r = crate::android::Saf
            .open(&d.uri, true)
            .and_then(|mut f| io::Write::write_all(&mut f, data));
        if r.is_err() {
            let _ = crate::android::Saf.delete(&d.uri);
        }
        r
    }

    pub fn free_space(&self) -> Option<u64> {
        self.0.free_space()
    }

    pub fn dest(&self) -> Box<dyn Destination> {
        Box::new(self.0.clone())
    }

    pub fn backups(&self) -> Result<Vec<(Folder, bk::Marker)>, BackupError> {
        let docs: std::sync::Arc<dyn crate::documents::Documents> =
            std::sync::Arc::new(crate::android::Saf);
        let all = crate::documents::find_backups(&docs, self.0.uri())?;
        Ok(all
            .into_iter()
            .map(|(uri, m)| (Folder::from_text(&uri), m))
            .collect())
    }

    pub fn keep(&self) -> io::Result<()> {
        crate::android::keep_tree(self.0.uri(), true)
    }

    pub fn let_go(&self) {
        let _ = crate::android::keep_tree(self.0.uri(), false);
    }
}
