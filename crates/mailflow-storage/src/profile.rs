//! Perfil de dados: onde ficam banco, `.eml`, caches e configuração;
//! bloqueio de instância; recusa de locais inseguros para o SQLite ativo.
//!
//! Regras (spec §7.1, ADR 0006):
//! - `MAILFLOW_DATA_DIR` (variável de ambiente) tem precedência: usado por
//!   benchmarks e testes.
//! - Arquivo `portable` ao lado do executável ativa o modo portátil, com
//!   dados em `<pasta do executável>/data`.
//! - Arquivo de ponteiro `data-location.txt` na pasta padrão aponta para uma
//!   pasta escolhida pelo usuário.
//! - Caso contrário, pasta padrão por usuário.
//!
//! O app distribuído usa a pasta `MailFlow-perfil` no Windows (`MailFlow` é onde
//! o instalador põe o programa) e `mailflow` nos demais. A compilação de desenvolvimento usa
//! `MailFlow-dev`: as duas nunca abrem o mesmo perfil por engano.

use std::ffi::OsString;
use std::fs::{self, File};
use std::path::{Component, Path, PathBuf, Prefix};

use mailflow_core::CoreError;
use serde::Serialize;

/// Nome da pasta padrão do perfil.
pub const PROFILE_DIR_NAME: &str = if cfg!(debug_assertions) {
    "MailFlow-dev"
} else if cfg!(windows) {
    "MailFlow-perfil"
} else {
    "MailFlow"
};
/// Marcador do modo portátil, ao lado do executável.
pub const PORTABLE_MARKER: &str = "portable";
/// Ponteiro para pasta escolhida pelo usuário, dentro da pasta padrão.
pub const LOCATION_POINTER: &str = "data-location.txt";
const LOCK_FILE: &str = ".mailflow.lock";
/// Tamanho máximo aceito para um caminho de dados, em bytes.
const MAX_PATH_LEN: usize = 1024;

/// Subpastas do perfil (docs/STORAGE.md).
pub const LAYOUT: &[&str] = &[
    "database",
    "accounts",
    "cache/attachments",
    "cache/thumbnails",
    "cache/avatars",
    "cache/webview",
    "backups",
    "config",
    "logs",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DataMode {
    /// Pasta por usuário (LOCALAPPDATA / XDG).
    Standard,
    /// Ao lado do executável.
    Portable,
    /// Pasta escolhida pelo usuário (ponteiro).
    Custom,
    /// `MAILFLOW_DATA_DIR`.
    Environment,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataLocation {
    pub root: PathBuf,
    pub mode: DataMode,
    /// Pasta padrão, onde fica o ponteiro (mesmo quando `root` é outra).
    pub standard_root: PathBuf,
}

impl DataLocation {
    pub fn database_path(&self) -> PathBuf {
        self.root.join("database").join("mailflow.sqlite3")
    }
}

/// Fontes de configuração, injetáveis para teste.
pub struct Inputs<'a> {
    pub env: &'a dyn Fn(&str) -> Option<OsString>,
    pub exe_dir: Option<PathBuf>,
}

impl Inputs<'_> {
    pub fn system() -> Inputs<'static> {
        Inputs {
            env: &|k| std::env::var_os(k),
            exe_dir: std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(Path::to_path_buf)),
        }
    }
}

fn standard_root(inputs: &Inputs<'_>) -> Result<PathBuf, CoreError> {
    let env = inputs.env;
    if cfg!(windows) {
        if let Some(local) = env("LOCALAPPDATA") {
            return Ok(PathBuf::from(local).join(PROFILE_DIR_NAME));
        }
    } else {
        let name = PROFILE_DIR_NAME.to_lowercase();
        if let Some(xdg) = env("XDG_DATA_HOME").filter(|v| Path::new(v).is_absolute()) {
            return Ok(PathBuf::from(xdg).join(name));
        }
        if let Some(home) = env("HOME") {
            return Ok(PathBuf::from(home).join(".local").join("share").join(name));
        }
    }
    Err(CoreError::InvalidInput(
        "pasta de dados do usuário indisponível".into(),
    ))
}

/// Decide a pasta de dados. Não cria nada.
pub fn resolve(inputs: &Inputs<'_>) -> Result<DataLocation, CoreError> {
    let standard = standard_root(inputs)?;
    if let Some(dir) = (inputs.env)("MAILFLOW_DATA_DIR") {
        return Ok(DataLocation {
            root: validate_root(Path::new(&dir))?,
            mode: DataMode::Environment,
            standard_root: standard,
        });
    }
    if let Some(exe) = &inputs.exe_dir
        && exe.join(PORTABLE_MARKER).is_file()
    {
        return Ok(DataLocation {
            root: exe.join("data"),
            mode: DataMode::Portable,
            standard_root: standard,
        });
    }
    let pointer = standard.join(LOCATION_POINTER);
    if pointer.is_file() {
        let raw = fs::read_to_string(&pointer).map_err(io_err)?;
        return Ok(DataLocation {
            root: validate_root(Path::new(raw.trim()))?,
            mode: DataMode::Custom,
            standard_root: standard,
        });
    }
    Ok(DataLocation {
        root: standard.clone(),
        mode: DataMode::Standard,
        standard_root: standard,
    })
}

/// Caminho de dados aceitável: absoluto, local e sem `..`.
pub fn validate_root(p: &Path) -> Result<PathBuf, CoreError> {
    let bad = |m: &str| CoreError::InvalidInput(format!("pasta de dados: {m}"));
    let s = p.as_os_str();
    if s.is_empty() || s.len() > MAX_PATH_LEN {
        return Err(bad("tamanho inválido"));
    }
    if !p.is_absolute() {
        return Err(bad("precisa ser um caminho absoluto"));
    }
    if p.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(bad("não pode conter '..'"));
    }
    Ok(p.to_path_buf())
}

/// Problemas que impedem usar a pasta para o SQLite ativo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LocationIssue {
    Network,
    Removable,
    Synced { provider: String },
}

impl LocationIssue {
    pub fn describe(&self) -> String {
        match self {
            LocationIssue::Network => "a pasta está numa unidade de rede".into(),
            LocationIssue::Removable => "a pasta está numa mídia removível".into(),
            LocationIssue::Synced { provider } => {
                format!("a pasta é sincronizada por {provider}")
            }
        }
    }
}

/// Informações do volume obtidas do SO (separadas para teste).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VolumeInfo {
    pub remote: bool,
    pub removable: bool,
    pub label: String,
}

const SYNC_NAMES: &[(&str, &str)] = &[
    ("onedrive", "OneDrive"),
    ("google drive", "Google Drive"),
    ("googledrive", "Google Drive"),
    ("my drive", "Google Drive"),
    ("meu drive", "Google Drive"),
    ("dropbox", "Dropbox"),
    ("icloud drive", "iCloud"),
    ("iclouddrive", "iCloud"),
    ("nextcloud", "Nextcloud"),
    ("pcloud", "pCloud"),
    ("mega", "MEGA"),
];

/// Avalia o caminho a partir de informações já coletadas. Pura e testável.
pub fn assess(
    path: &Path,
    volume: &VolumeInfo,
    synced_roots: &[(PathBuf, String)],
) -> Vec<LocationIssue> {
    let mut issues = Vec::new();
    let unc = matches!(
        path.components().next(),
        Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::UNC(..) | Prefix::VerbatimUNC(..))
    );
    if volume.remote || unc {
        issues.push(LocationIssue::Network);
    }
    if volume.removable {
        issues.push(LocationIssue::Removable);
    }
    let label = volume.label.to_lowercase();
    let mut provider = SYNC_NAMES
        .iter()
        .find(|(n, _)| label.contains(n))
        .map(|(_, p)| p.to_string());
    if provider.is_none() {
        provider = synced_roots
            .iter()
            .find(|(root, _)| starts_with_ci(path, root))
            .map(|(_, p)| p.clone());
    }
    if provider.is_none() {
        // Separa por barra e barra invertida em qualquer SO: no Unix a invertida não é separador,
        // mas um caminho de Windows (ex.: vindo de configuração) deve ser reconhecido igual.
        let lower = path.to_string_lossy().to_lowercase();
        provider = lower.split(['/', '\\']).find_map(|n| {
            SYNC_NAMES
                .iter()
                .find(|(name, _)| n == *name || n.starts_with(&format!("{name} - ")))
                .map(|(_, p)| p.to_string())
        });
    }
    if let Some(provider) = provider {
        issues.push(LocationIssue::Synced { provider });
    }
    issues
}

fn starts_with_ci(path: &Path, root: &Path) -> bool {
    let p = path.to_string_lossy().to_lowercase().replace('\\', "/");
    let r = root.to_string_lossy().to_lowercase().replace('\\', "/");
    let r = r.trim_end_matches('/');
    !r.is_empty() && (p == r || p.starts_with(&format!("{r}/")))
}

/// Pastas sincronizadas conhecidas pelas variáveis de ambiente do SO.
pub fn synced_roots_from_env(env: &dyn Fn(&str) -> Option<OsString>) -> Vec<(PathBuf, String)> {
    ["OneDrive", "OneDriveConsumer", "OneDriveCommercial"]
        .iter()
        .filter_map(|k| env(k).map(|v| (PathBuf::from(v), "OneDrive".to_string())))
        .collect()
}

/// Verifica o local real no SO.
pub fn check_location(path: &Path) -> Vec<LocationIssue> {
    let env = |k: &str| std::env::var_os(k);
    assess(path, &os::volume_info(path), &synced_roots_from_env(&env))
}

/// Espaço livre no volume da pasta, em bytes (None se o SO não informar).
pub fn free_space(path: &Path) -> Option<u64> {
    os::free_space(path)
}

/// Perfil aberto: mantém o bloqueio exclusivo enquanto existir.
#[derive(Debug)]
pub struct Profile {
    pub location: DataLocation,
    _lock: File,
}

impl Profile {
    /// Cria a estrutura de pastas, recusa locais inseguros e adquire o
    /// bloqueio de instância.
    pub fn open(location: DataLocation) -> Result<Self, ProfileError> {
        let issues = check_location(&location.root);
        if !issues.is_empty() {
            return Err(ProfileError::UnsafeLocation(issues));
        }
        for sub in LAYOUT {
            fs::create_dir_all(location.root.join(sub))
                .map_err(|e| ProfileError::Io(e.kind().to_string()))?;
        }
        restrict_permissions(&location.root);
        let lock = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(location.root.join(LOCK_FILE))
            .map_err(|e| ProfileError::Io(e.kind().to_string()))?;
        match lock.try_lock() {
            Ok(()) => Ok(Profile {
                location,
                _lock: lock,
            }),
            Err(fs::TryLockError::WouldBlock) => Err(ProfileError::Locked),
            Err(fs::TryLockError::Error(e)) => Err(ProfileError::Io(e.kind().to_string())),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ProfileError {
    #[error("o perfil já está aberto em outra instância do MailFlow")]
    Locked,
    #[error("local inadequado para os dados: {}", describe_all(.0))]
    UnsafeLocation(Vec<LocationIssue>),
    #[error("erro de arquivo ao preparar o perfil ({0})")]
    Io(String),
}

fn describe_all(issues: &[LocationIssue]) -> String {
    issues
        .iter()
        .map(LocationIssue::describe)
        .collect::<Vec<_>>()
        .join("; ")
}

/// Grava o ponteiro para uma pasta escolhida pelo usuário. Só aceita pasta
/// nova ou vazia (não há migração de dados nesta fase).
pub fn set_custom_root(standard_root: &Path, target: &Path) -> Result<(), CoreError> {
    let target = validate_root(target)?;
    let issues = check_location(&target);
    if !issues.is_empty() {
        return Err(CoreError::InvalidInput(format!(
            "local inadequado: {}",
            describe_all(&issues)
        )));
    }
    if target.exists() {
        let mut entries = fs::read_dir(&target).map_err(io_err)?;
        if entries.next().is_some() {
            return Err(CoreError::InvalidInput(
                "escolha uma pasta nova ou vazia".into(),
            ));
        }
    }
    fs::create_dir_all(&target).map_err(io_err)?;
    // Teste de escrita real.
    let probe = target.join(".mailflow-probe");
    fs::write(&probe, b"ok").map_err(io_err)?;
    fs::remove_file(&probe).map_err(io_err)?;
    fs::create_dir_all(standard_root).map_err(io_err)?;
    crate::eml::write_durable(
        &standard_root.join(LOCATION_POINTER),
        target.to_string_lossy().as_bytes(),
    )
    .map_err(io_err)
}

/// Anotação deixada num perfil restaurado: de onde ele veio.
const RESTORED_NOTE: &str = "restored-from.txt";

/// Passa a usar um perfil restaurado no próximo início. O perfil atual fica
/// intacto e anotado, para que seja possível voltar a ele.
pub fn adopt_restored_root(current: &DataLocation, target: &Path) -> Result<(), CoreError> {
    let target = validate_root(target)?;
    if !target.join("database").join("mailflow.sqlite3").is_file() {
        return Err(CoreError::NotFound);
    }
    crate::eml::write_durable(
        &target.join("config").join(RESTORED_NOTE),
        current.root.to_string_lossy().as_bytes(),
    )
    .map_err(io_err)?;
    point_to(&current.standard_root, &target)
}

/// Perfil que estava em uso antes da restauração, se este veio de uma e o
/// anterior ainda existe.
pub fn previous_root(current: &DataLocation) -> Option<PathBuf> {
    let raw = fs::read_to_string(current.root.join("config").join(RESTORED_NOTE)).ok()?;
    let p = validate_root(Path::new(raw.trim())).ok()?;
    p.join("database")
        .join("mailflow.sqlite3")
        .is_file()
        .then_some(p)
}

/// Volta, no próximo início, ao perfil anterior à restauração.
pub fn return_to_previous(current: &DataLocation) -> Result<(), CoreError> {
    let prev = previous_root(current).ok_or(CoreError::NotFound)?;
    point_to(&current.standard_root, &prev)
}

fn point_to(standard_root: &Path, target: &Path) -> Result<(), CoreError> {
    if target == standard_root {
        return clear_custom_root(standard_root);
    }
    fs::create_dir_all(standard_root).map_err(io_err)?;
    crate::eml::write_durable(
        &standard_root.join(LOCATION_POINTER),
        target.to_string_lossy().as_bytes(),
    )
    .map_err(io_err)
}

/// Remove o ponteiro e volta à pasta padrão no próximo início.
pub fn clear_custom_root(standard_root: &Path) -> Result<(), CoreError> {
    match fs::remove_file(standard_root.join(LOCATION_POINTER)) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(io_err(e)),
    }
}

pub(crate) fn io_err(e: std::io::Error) -> CoreError {
    CoreError::Storage(format!("arquivo: {}", e.kind()))
}

#[cfg(unix)]
fn restrict_permissions(root: &Path) {
    use std::os::unix::fs::PermissionsExt;
    // Melhor esforço: o diretório do perfil só é acessível ao usuário.
    let _ = fs::set_permissions(root, fs::Permissions::from_mode(0o700));
}

#[cfg(not(unix))]
fn restrict_permissions(_root: &Path) {
    // Windows: LOCALAPPDATA já é restrito ao usuário pela ACL herdada.
}

#[cfg(windows)]
mod os {
    use std::os::windows::ffi::OsStrExt;
    use std::path::{Component, Path, Prefix};

    use windows_sys::Win32::Storage::FileSystem::{
        GetDiskFreeSpaceExW, GetDriveTypeW, GetVolumeInformationW,
    };

    use super::VolumeInfo;

    const DRIVE_REMOVABLE: u32 = 2;
    const DRIVE_REMOTE: u32 = 4;

    fn wide(s: &str) -> Vec<u16> {
        std::ffi::OsStr::new(s).encode_wide().chain([0]).collect()
    }

    /// Raiz do volume (`C:\`) quando o caminho começa por letra de unidade.
    fn drive_root(path: &Path) -> Option<String> {
        match path.components().next()? {
            Component::Prefix(p) => match p.kind() {
                Prefix::Disk(l) | Prefix::VerbatimDisk(l) => Some(format!("{}:\\", l as char)),
                _ => None,
            },
            _ => None,
        }
    }

    pub fn volume_info(path: &Path) -> VolumeInfo {
        let Some(root) = drive_root(path) else {
            return VolumeInfo::default();
        };
        let w = wide(&root);
        // SAFETY: `w` é uma string UTF-16 terminada em zero e válida durante as chamadas;
        // o buffer de rótulo tem o tamanho informado.
        unsafe {
            let kind = GetDriveTypeW(w.as_ptr());
            let mut label = [0u16; 261];
            let ok = GetVolumeInformationW(
                w.as_ptr(),
                label.as_mut_ptr(),
                label.len() as u32,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                0,
            );
            let label = if ok != 0 {
                let end = label.iter().position(|&c| c == 0).unwrap_or(label.len());
                String::from_utf16_lossy(&label[..end])
            } else {
                String::new()
            };
            VolumeInfo {
                remote: kind == DRIVE_REMOTE,
                removable: kind == DRIVE_REMOVABLE,
                label,
            }
        }
    }

    pub fn free_space(path: &Path) -> Option<u64> {
        let w: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        let mut free = 0u64;
        // SAFETY: `w` termina em zero; os ponteiros de saída nulos são permitidos pela API.
        let ok = unsafe {
            GetDiskFreeSpaceExW(
                w.as_ptr(),
                &mut free,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        (ok != 0).then_some(free)
    }
}

#[cfg(not(windows))]
mod os {
    use std::path::Path;

    use super::VolumeInfo;

    /// Linux/macOS: tipo de volume não verificado nesta fase (só pastas
    /// sincronizadas por nome). Ver ADR 0006.
    pub fn volume_info(_path: &Path) -> VolumeInfo {
        VolumeInfo::default()
    }

    pub fn free_space(_path: &Path) -> Option<u64> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env_of(pairs: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<OsString> {
        move |k| {
            pairs
                .iter()
                .find(|(n, _)| *n == k)
                .map(|(_, v)| OsString::from(v))
        }
    }

    fn tmp(name: &str) -> PathBuf {
        let d =
            std::env::temp_dir().join(format!("mailflow-profile-{name}-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn env_dir_wins() {
        let base = tmp("env");
        let dir = base.join("bench");
        let dir_s: &'static str = Box::leak(dir.to_string_lossy().into_owned().into_boxed_str());
        let local: &'static str = Box::leak(base.to_string_lossy().into_owned().into_boxed_str());
        let pairs: &'static [(&str, &str)] = Box::leak(Box::new([
            ("MAILFLOW_DATA_DIR", dir_s),
            ("LOCALAPPDATA", local),
            ("HOME", local),
        ]));
        let env = env_of(pairs);
        let loc = resolve(&Inputs {
            env: &env,
            exe_dir: None,
        })
        .unwrap();
        assert_eq!(loc.mode, DataMode::Environment);
        assert_eq!(loc.root, dir);
    }

    #[test]
    fn portable_then_pointer_then_standard() {
        let base = tmp("modes");
        let local: &'static str = Box::leak(base.to_string_lossy().into_owned().into_boxed_str());
        let pairs: &'static [(&str, &str)] =
            Box::leak(Box::new([("LOCALAPPDATA", local), ("HOME", local)]));
        let env = env_of(pairs);
        let exe = base.join("app");
        fs::create_dir_all(&exe).unwrap();
        let inputs = Inputs {
            env: &env,
            exe_dir: Some(exe.clone()),
        };

        let std_loc = resolve(&inputs).unwrap();
        assert_eq!(std_loc.mode, DataMode::Standard);

        let custom = base.join("escolhida");
        set_custom_root(&std_loc.standard_root, &custom).unwrap();
        let c = resolve(&inputs).unwrap();
        assert_eq!((c.mode, c.root.clone()), (DataMode::Custom, custom.clone()));

        fs::write(exe.join(PORTABLE_MARKER), b"").unwrap();
        let p = resolve(&inputs).unwrap();
        assert_eq!((p.mode, p.root), (DataMode::Portable, exe.join("data")));

        fs::remove_file(exe.join(PORTABLE_MARKER)).unwrap();
        clear_custom_root(&std_loc.standard_root).unwrap();
        assert_eq!(resolve(&inputs).unwrap().mode, DataMode::Standard);
    }

    #[test]
    fn restored_profile_is_adopted_and_can_be_left() {
        let base = tmp("restored");
        let loc = |root: PathBuf| DataLocation {
            root,
            mode: DataMode::Standard,
            standard_root: base.join("std"),
        };
        let old = loc(base.join("std"));
        let new = loc(base.join("novo"));
        for l in [&old, &new] {
            fs::create_dir_all(l.root.join("config")).unwrap();
            fs::create_dir_all(l.root.join("database")).unwrap();
        }
        fs::write(old.database_path(), b"x").unwrap();
        assert!(adopt_restored_root(&old, &new.root).is_err(), "sem banco");
        fs::write(new.database_path(), b"x").unwrap();
        assert_eq!(previous_root(&old), None);
        adopt_restored_root(&old, &new.root).unwrap();
        let pointer = old.root.join(LOCATION_POINTER);
        assert_eq!(
            fs::read_to_string(&pointer).unwrap(),
            new.root.to_string_lossy()
        );
        assert_eq!(previous_root(&new), Some(old.root.clone()));
        return_to_previous(&new).unwrap();
        assert!(!pointer.exists(), "a pasta padrão dispensa ponteiro");
        assert!(new.database_path().is_file() && old.database_path().is_file());
    }

    #[test]
    fn custom_root_must_be_empty_absolute_and_safe() {
        let base = tmp("custom");
        let std_root = base.join("std");
        assert!(set_custom_root(&std_root, Path::new("relativa")).is_err());
        assert!(set_custom_root(&std_root, &base.join("a").join("..").join("b")).is_err());
        let full = base.join("cheia");
        fs::create_dir_all(&full).unwrap();
        fs::write(full.join("x"), b"1").unwrap();
        assert!(set_custom_root(&std_root, &full).is_err());
        assert!(set_custom_root(&std_root, &base.join("Dropbox").join("mf")).is_err());
    }

    #[test]
    fn assess_detects_synced_network_removable() {
        let none = VolumeInfo::default();
        let p = |s: &str| PathBuf::from(s);
        assert!(assess(&p("/home/u/.local/share/mailflow"), &none, &[]).is_empty());

        let gd = VolumeInfo {
            label: "Google Drive".into(),
            ..Default::default()
        };
        assert_eq!(
            assess(&p("G:\\Meu Drive\\x"), &gd, &[]),
            vec![LocationIssue::Synced {
                provider: "Google Drive".into()
            }]
        );
        let od = vec![(p("C:\\Users\\u\\OneDrive"), "OneDrive".to_string())];
        assert_eq!(
            assess(&p("c:\\users\\u\\onedrive\\docs\\mf"), &none, &od).len(),
            1
        );
        assert!(assess(&p("C:\\Users\\u\\OneDriveX\\mf"), &none, &od).is_empty());
        assert_eq!(
            assess(&p("/home/u/Dropbox/mf"), &none, &[]),
            vec![LocationIssue::Synced {
                provider: "Dropbox".into()
            }]
        );
        assert_eq!(
            assess(&p("C:\\Users\\u\\OneDrive - Empresa\\mf"), &none, &[]).len(),
            1
        );
        let net = VolumeInfo {
            remote: true,
            ..Default::default()
        };
        assert_eq!(
            assess(&p("Z:\\mf"), &net, &[]),
            vec![LocationIssue::Network]
        );
        let usb = VolumeInfo {
            removable: true,
            ..Default::default()
        };
        assert_eq!(
            assess(&p("E:\\mf"), &usb, &[]),
            vec![LocationIssue::Removable]
        );
        // "mega" só casa com o nome exato da pasta, não com substrings.
        assert!(assess(&p("/home/u/megasena/mf"), &none, &[]).is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn unc_path_is_network() {
        let v = VolumeInfo::default();
        assert_eq!(
            assess(Path::new(r"\\servidor\share\mf"), &v, &[]),
            vec![LocationIssue::Network]
        );
    }

    #[test]
    fn second_open_is_locked() {
        let base = tmp("lock");
        let loc = DataLocation {
            root: base.join("perfil"),
            mode: DataMode::Environment,
            standard_root: base.clone(),
        };
        let first = Profile::open(loc.clone()).unwrap();
        for sub in LAYOUT {
            assert!(loc.root.join(sub).is_dir(), "{sub}");
        }
        assert!(matches!(
            Profile::open(loc.clone()),
            Err(ProfileError::Locked)
        ));
        drop(first);
        Profile::open(loc).unwrap();
    }
}
