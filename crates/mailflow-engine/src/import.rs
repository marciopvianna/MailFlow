//! Importação de EML, MBOX e Thunderbird (ADR 0018).
//!
//! A origem é só lida. [`scan`] encontra as mensagens; [`Engine::import`]
//! grava as que a conta ainda não tem. Interromper no meio não perde nem
//! repete: o que já entrou é reconhecido na próxima vez.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use mailflow_mail::imap::decode_mailbox_name;
use mailflow_storage::eml::{MAX_EML_BYTES, no_faults};
use serde::Serialize;

use crate::mbox::{self, Item};
use crate::sync::summary_row;
use crate::{Engine, EngineError};

const MAX_DEPTH: usize = 16;
const MAX_FILES: usize = 500_000;

/// Pastas de origem que começam desmarcadas.
const SKIP: [&str; 14] = [
    "trash",
    "lixeira",
    "deleted messages",
    "deleted items",
    "itens excluídos",
    "junk",
    "junk e-mail",
    "spam",
    "lixo eletrônico",
    "drafts",
    "rascunhos",
    "templates",
    "modelos",
    "unsent messages",
];
const SENT: [&str; 8] = [
    "sent",
    "enviados",
    "sent mail",
    "sent items",
    "sent messages",
    "itens enviados",
    "e-mails enviados",
    "mensagens enviadas",
];

#[derive(Debug, Clone)]
struct Source {
    path: PathBuf,
    bytes: u64,
}

/// Mensagens de uma pasta de origem.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Group {
    pub name: String,
    pub messages: u32,
    pub bytes: u64,
    /// Lixeira, spam, rascunhos: ficam desmarcados na tela.
    pub skip: bool,
    #[serde(skip)]
    in_sent: bool,
    #[serde(skip)]
    files: Vec<Source>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct ImportReport {
    pub added: u32,
    /// A conta já tinha.
    pub existing: u32,
    /// Apagadas no Thunderbird, à espera da compactação.
    pub deleted: u32,
    /// Não são mensagens, ou passam do tamanho aceito.
    pub invalid: u32,
    pub unreadable_files: u32,
    pub cancelled: bool,
}

fn role_of(name: &str) -> (bool, bool) {
    let last = name.rsplit(" / ").next().unwrap_or(name).to_lowercase();
    (SKIP.contains(&last.as_str()), SENT.contains(&last.as_str()))
}

fn looks_like_mbox(path: &Path) -> bool {
    let mut head = Vec::new();
    File::open(path)
        .and_then(|f| f.take(512).read_to_end(&mut head))
        .is_ok()
        && head
            .split_inclusive(|b| *b == b'\n')
            .next()
            .is_some_and(mbox::is_from_line)
}

fn has_ext(p: &Path, ext: &str) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext))
}

/// Pasta de origem como o usuário a conhece: sem `.sbd` nem `.mbox`.
fn shown(rel: &Path) -> String {
    let parts: Vec<String> = rel
        .components()
        .map(|c| {
            // Nomes de pastas IMAP vêm em UTF-7 modificado, como no servidor.
            let s = decode_mailbox_name(&c.as_os_str().to_string_lossy());
            match [".sbd", ".mbox"].iter().find_map(|x| s.strip_suffix(x)) {
                Some(cut) => cut.to_string(),
                None => s,
            }
        })
        .collect();
    parts.join(" / ")
}

fn file_name(p: &Path) -> String {
    shown(Path::new(p.file_name().unwrap_or_default()))
}

#[derive(Default)]
struct Walk {
    groups: BTreeMap<String, Vec<Source>>,
    files: usize,
}

impl Walk {
    fn add(&mut self, name: String, path: PathBuf, bytes: u64) {
        self.files += 1;
        self.groups
            .entry(name)
            .or_default()
            .push(Source { path, bytes });
    }

    /// Atalhos não são seguidos: a busca fica na pasta escolhida.
    fn dir(&mut self, root: &Path, dir: &Path, depth: usize) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        let name = |p: &Path| match shown(p.strip_prefix(root).unwrap_or(p)) {
            s if s.is_empty() => file_name(root),
            s => s,
        };
        // Maildir (`pasta/cur/…`): arquivos sem extensão, um por mensagem.
        let maildir = dir
            .parent()
            .filter(|p| dir.ends_with("cur") || (dir.ends_with("new") && p.join("cur").is_dir()));
        for e in entries.flatten() {
            if self.files >= MAX_FILES {
                return;
            }
            let (path, Ok(kind)) = (e.path(), e.file_type()) else {
                continue;
            };
            if kind.is_dir() {
                if depth < MAX_DEPTH {
                    self.dir(root, &path, depth + 1);
                }
                continue;
            }
            let bytes = e.metadata().map(|m| m.len()).unwrap_or(0);
            if !kind.is_file() || bytes == 0 {
                continue;
            }
            if maildir.is_some() || has_ext(&path, "eml") {
                self.add(name(maildir.unwrap_or(dir)), path, bytes);
            } else if looks_like_mbox(&path) {
                self.add(name(&path), path, bytes);
            }
        }
    }
}

/// Mensagens de um arquivo: um `.eml`, ou um MBOX com qualquer extensão.
fn read_file(s: &Source, mut f: impl FnMut(Item<'_>, u64) -> bool) -> std::io::Result<()> {
    if looks_like_mbox(&s.path) {
        let r = BufReader::with_capacity(256 * 1024, File::open(&s.path)?);
        return mbox::read(r, MAX_EML_BYTES, f);
    }
    if s.bytes > MAX_EML_BYTES {
        f(Item::TooBig, s.bytes);
        return Ok(());
    }
    let mut raw = Vec::new();
    File::open(&s.path)?
        .take(MAX_EML_BYTES)
        .read_to_end(&mut raw)?;
    f(Item::Message(&raw), s.bytes);
    Ok(())
}

/// Procura mensagens nos arquivos e pastas escolhidos. `progress` recebe os
/// bytes lidos e o total. `None` se foi cancelado.
pub fn scan(
    roots: &[PathBuf],
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u64, u64),
) -> Option<Vec<Group>> {
    let mut w = Walk::default();
    for r in roots {
        let bytes = fs::metadata(r).map(|m| m.len()).unwrap_or(0);
        if r.is_dir() {
            w.dir(r, r, 0);
        } else if has_ext(r, "eml") && bytes > 0 {
            w.add("Arquivos .eml".into(), r.clone(), bytes);
        } else if looks_like_mbox(r) {
            w.add(file_name(r), r.clone(), bytes);
        }
    }
    let total = w.groups.values().flatten().map(|s| s.bytes).sum();
    let mut before = 0u64;
    let mut out = Vec::new();
    for (name, files) in w.groups {
        let (skip, in_sent) = role_of(&name);
        let mut g = Group {
            name,
            skip,
            in_sent,
            ..Group::default()
        };
        for s in files {
            // Arquivo ilegível aqui é contado na importação.
            let _ = read_file(&s, |i, pos| {
                g.messages += u32::from(matches!(i, Item::Message(_)));
                progress(before + pos, total);
                !cancel.load(Ordering::Relaxed)
            });
            if cancel.load(Ordering::Relaxed) {
                return None;
            }
            before += s.bytes;
            progress(before, total);
            g.bytes += s.bytes;
            g.files.push(s);
        }
        if g.messages > 0 {
            out.push(g);
        }
    }
    Some(out)
}

/// Pastas de mensagens dos perfis do Thunderbird deste usuário.
pub fn thunderbird_roots() -> Vec<PathBuf> {
    let base = |var: &str, rel: &str| std::env::var_os(var).map(|v| PathBuf::from(v).join(rel));
    let bases = if cfg!(windows) {
        vec![base("APPDATA", "Thunderbird/Profiles")]
    } else {
        vec![
            base("HOME", ".thunderbird"),
            base("HOME", "snap/thunderbird/common/.thunderbird"),
            base("HOME", ".var/app/org.mozilla.Thunderbird/.thunderbird"),
        ]
    };
    bases
        .into_iter()
        .flatten()
        .filter_map(|b| fs::read_dir(b).ok())
        .flat_map(|d| d.flatten())
        .flat_map(|p| ["Mail", "ImapMail"].map(|k| p.path().join(k)))
        .filter(|p| p.is_dir())
        .collect()
}

/// `X-Mozilla-Status` com a marca de apagada (0x0008), só no cabeçalho.
fn deleted_in_thunderbird(raw: &[u8]) -> bool {
    raw.split(|b| *b == b'\n')
        .map(|l| l.trim_ascii())
        .take_while(|l| !l.is_empty())
        .find_map(|l| {
            let v = std::str::from_utf8(l.strip_prefix(b"X-Mozilla-Status:")?).ok()?;
            u32::from_str_radix(v.trim(), 16).ok()
        })
        .is_some_and(|f| f & 0x0008 != 0)
}

impl Engine {
    /// Grava na conta as mensagens dos grupos que ela ainda não tem. As
    /// conversas aparecem depois de [`Engine::index_account`].
    pub fn import(
        &self,
        account: &str,
        groups: &[Group],
        folder_id: Option<i64>,
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(u64, u64),
    ) -> Result<ImportReport, EngineError> {
        self.account(account)?;
        let mut rep = ImportReport::default();
        let total = groups.iter().map(|g| g.bytes).sum();
        let mut before = 0u64;
        for (g, s) in groups
            .iter()
            .flat_map(|g| g.files.iter().map(move |s| (g, s)))
        {
            let mut failed: Option<EngineError> = None;
            let read = read_file(s, |item, pos| {
                if cancel.load(Ordering::Relaxed) {
                    rep.cancelled = true;
                    return false;
                }
                match item {
                    Item::Message(raw) => {
                        failed = self.import_one(account, g, raw, folder_id, &mut rep).err();
                    }
                    Item::TooBig => rep.invalid += 1,
                }
                progress(before + pos, total);
                failed.is_none()
            });
            if let Some(e) = failed {
                return Err(e);
            }
            if rep.cancelled {
                break;
            }
            rep.unreadable_files += u32::from(read.is_err());
            before += s.bytes;
            progress(before, total);
        }
        Ok(rep)
    }

    fn import_one(
        &self,
        account: &str,
        g: &Group,
        raw: &[u8],
        folder_id: Option<i64>,
        rep: &mut ImportReport,
    ) -> Result<(), EngineError> {
        // Marca de UTF-8 no começo não faz parte da mensagem.
        let mut raw = raw.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(raw);
        if !mbox::is_header(raw) {
            rep.invalid += 1;
            return Ok(());
        }
        if deleted_in_thunderbird(raw) {
            rep.deleted += 1;
            return Ok(());
        }
        let summary = summary_row(raw);
        let mut db = self.db()?;
        let new = !db.import_known(account, &summary)? && {
            let stored = db.eml_persist(&self.root, account, &mut raw, &no_faults)?;
            db.import_record(&stored.id, account, &summary, &g.name, g.in_sent, folder_id)?
        };
        if new {
            rep.added += 1;
        } else {
            rep.existing += 1;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_names_and_roles() {
        assert_eq!(
            shown(Path::new("Local Folders/Clientes.sbd/Norte")),
            "Local Folders / Clientes / Norte"
        );
        assert_eq!(shown(Path::new("Not&AO0-cias.mbox")), "Notícias");
        assert_eq!(role_of("imap.example.org / Lixeira"), (true, false));
        assert_eq!(role_of("Local Folders / Sent"), (false, true));
        assert_eq!(role_of("Spam / Clientes"), (false, false));
    }

    #[test]
    fn deleted_mark_counts_only_in_the_header() {
        let d = deleted_in_thunderbird;
        assert!(d(b"X-Mozilla-Status: 0009\r\nSubject: a\r\n\r\n"));
        assert!(!d(b"X-Mozilla-Status: 0001\r\n\r\n"));
        assert!(!d(b"Subject: a\r\n\r\nX-Mozilla-Status: 0008\r\n"));
    }
}
