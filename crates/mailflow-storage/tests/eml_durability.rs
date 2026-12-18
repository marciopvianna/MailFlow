//! Durabilidade do armazenamento `.eml` (docs/TEST_PLAN.md, Fase 1).
//!
//! - crash real: processo filho abortado em cada ponto da escrita;
//! - falha comum (erro de E/S) em cada ponto, no mesmo processo;
//! - recuperação: temporários órfãos, `.eml` sem registro, duplicatas,
//!   arquivos ausentes e que voltam.

use std::fs;
use std::io::{self, Cursor};
use std::path::{Path, PathBuf};
use std::process::Command;

use mailflow_storage::Store;
use mailflow_storage::eml::{FaultPoint, RecoveryMode, hash_file, no_faults};

const ACCOUNT: &str = "6f1c2a4e-8b3d-4c5e-9f70-112233445566";

fn synthetic_eml(len: usize, seed: u64) -> Vec<u8> {
    let mut x = seed | 1;
    let mut out = b"From: a@example.invalid\r\nSubject: teste\r\n\r\n".to_vec();
    while out.len() < len {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        out.push(b'a' + (x % 26) as u8);
    }
    out.truncate(len);
    out
}

fn sha_of(bytes: &[u8]) -> String {
    let dir = fresh("sha");
    let p = dir.join("x");
    fs::write(&p, bytes).unwrap();
    hash_file(&p).unwrap().0
}

fn fresh(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!(
        "mailflow-eml-{name}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(d.join("database")).unwrap();
    d
}

fn open(root: &Path) -> Store {
    Store::open(&root.join("database").join("mailflow.sqlite3")).unwrap()
}

/// Todos os arquivos sob `accounts/` com o sufixo dado.
fn files_with(root: &Path, suffix: &str) -> Vec<PathBuf> {
    fn walk(dir: &Path, suffix: &str, out: &mut Vec<PathBuf>) {
        if let Ok(rd) = fs::read_dir(dir) {
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, suffix, out);
                } else if p.to_string_lossy().ends_with(suffix) {
                    out.push(p);
                }
            }
        }
    }
    let mut out = Vec::new();
    walk(&root.join("accounts"), suffix, &mut out);
    out
}

#[test]
fn persist_keeps_bytes_and_dedupes() {
    let root = fresh("persist");
    let mut s = open(&root);
    let bytes = synthetic_eml(200 * 1024, 7);
    let a = s
        .eml_persist(&root, ACCOUNT, &mut Cursor::new(&bytes), &no_faults)
        .unwrap();
    assert!(!a.deduplicated);
    assert_eq!(a.size, bytes.len() as u64);
    assert_eq!(a.sha256, sha_of(&bytes));
    let on_disk = fs::read(root.join(&a.rel_path)).unwrap();
    assert_eq!(on_disk, bytes, "bytes gravados devem ser idênticos");
    assert!(a.rel_path.ends_with(&format!("{}.eml", a.id)));
    assert!(s.eml_verify(&root, &a.id).unwrap());

    let b = s
        .eml_persist(&root, ACCOUNT, &mut Cursor::new(&bytes), &no_faults)
        .unwrap();
    assert!(b.deduplicated);
    assert_eq!(b.id, a.id);
    assert_eq!(files_with(&root, ".eml").len(), 1);
    assert!(files_with(&root, ".part").is_empty());
    let st = s.eml_stats().unwrap();
    assert_eq!((st.complete, st.pending_writes), (1, 0));
}

#[test]
fn persist_never_dedupes_against_a_broken_twin() {
    for corrupt in [false, true] {
        let root = fresh("twin");
        let mut s = open(&root);
        let bytes = synthetic_eml(4096, 11);
        let a = s
            .eml_persist(&root, ACCOUNT, &mut Cursor::new(&bytes), &no_faults)
            .unwrap();
        if corrupt {
            fs::write(root.join(&a.rel_path), b"alterado").unwrap();
        } else {
            fs::remove_file(root.join(&a.rel_path)).unwrap();
        }
        // A mesma mensagem chega de novo: tem de ser guardada, não descartada.
        let b = s
            .eml_persist(&root, ACCOUNT, &mut Cursor::new(&bytes), &no_faults)
            .unwrap();
        assert!(!b.deduplicated, "corrupt={corrupt}");
        assert_eq!(s.eml_read(&root, &b.id).unwrap(), bytes);
        let st = s.eml_stats().unwrap();
        assert_eq!((st.complete, st.missing), (1, 0));
        // O arquivo alterado nunca é apagado.
        assert_eq!(files_with(&root, ".eml").len(), if corrupt { 2 } else { 1 });
    }
}

#[test]
fn rejects_bad_account_and_empty_message() {
    let root = fresh("reject");
    let mut s = open(&root);
    for bad in ["../x", "conta", "", "6f1c2a4e8b3d4c5e9f70112233445566/.."] {
        assert!(
            s.eml_persist(&root, bad, &mut Cursor::new(b"x"), &no_faults)
                .is_err(),
            "{bad}"
        );
    }
    assert!(
        s.eml_persist(&root, ACCOUNT, &mut Cursor::new(b""), &no_faults)
            .is_err()
    );
    assert!(files_with(&root, ".part").is_empty());
    assert_eq!(s.eml_stats().unwrap().pending_writes, 0);
}

#[test]
fn crash_at_each_point_recovers_without_loss() {
    let exe = env!("CARGO_BIN_EXE_mailflow-crashtest");
    for (i, point) in FaultPoint::ALL.into_iter().enumerate() {
        let root = fresh(point.name());
        let len = 300 * 1024;
        let seed = 100 + i as u64;
        let status = Command::new(exe)
            .args([
                root.to_str().unwrap(),
                ACCOUNT,
                point.name(),
                &len.to_string(),
                &seed.to_string(),
            ])
            .status()
            .unwrap();
        assert!(
            !status.success(),
            "{}: o processo deveria abortar",
            point.name()
        );
        assert_ne!(
            status.code(),
            Some(3),
            "{}: erro em vez de crash",
            point.name()
        );

        let mut s = open(&root);
        let rep = s.eml_recover(&root, RecoveryMode::Full).unwrap();
        let st = s.eml_stats().unwrap();
        assert_eq!(st.pending_writes, 0, "{}: journal limpo", point.name());
        assert!(files_with(&root, ".part").is_empty(), "{}", point.name());

        let published = matches!(point, FaultPoint::Renamed | FaultPoint::BeforeCommit);
        if published {
            // O arquivo já estava publicado: deve ser registrado, íntegro.
            assert_eq!(rep.completed, 1, "{}: {rep:?}", point.name());
            assert_eq!(st.complete, 1);
            let files = files_with(&root, ".eml");
            assert_eq!(files.len(), 1);
            let expected = synthetic_eml(len, seed);
            assert_eq!(fs::read(&files[0]).unwrap(), expected, "{}", point.name());
        } else {
            // Nada publicado: descartado; a origem (servidor) ainda tem a mensagem.
            assert_eq!(rep.discarded, 1, "{}: {rep:?}", point.name());
            assert_eq!(st.complete, 0);
            assert!(files_with(&root, ".eml").is_empty());
        }

        // A recuperação é idempotente.
        let again = s.eml_recover(&root, RecoveryMode::Full).unwrap();
        assert!(!again.changed(), "{}: {again:?}", point.name());

        // Regravar a mesma mensagem depois do crash funciona e não duplica.
        let r = s
            .eml_persist(
                &root,
                ACCOUNT,
                &mut Cursor::new(synthetic_eml(len, seed)),
                &no_faults,
            )
            .unwrap();
        assert_eq!(r.deduplicated, published, "{}", point.name());
        assert_eq!(files_with(&root, ".eml").len(), 1);
        let _ = fs::remove_dir_all(&root);
    }
}

#[test]
fn io_error_at_each_point_leaves_consistent_state() {
    for point in FaultPoint::ALL {
        let root = fresh(&format!("err-{}", point.name()));
        let mut s = open(&root);
        let bytes = synthetic_eml(150 * 1024, 9);
        let hook = move |p: FaultPoint| {
            if p == point {
                Err(io::Error::other("falha injetada"))
            } else {
                Ok(())
            }
        };
        assert!(
            s.eml_persist(&root, ACCOUNT, &mut Cursor::new(&bytes), &hook)
                .is_err()
        );
        let st = s.eml_stats().unwrap();
        assert_eq!(st.pending_writes, 0, "{}", point.name());
        assert!(files_with(&root, ".part").is_empty(), "{}", point.name());
        let published = matches!(point, FaultPoint::Renamed | FaultPoint::BeforeCommit);
        // Arquivo publicado nunca é apagado; fica registrado.
        assert_eq!(st.complete, u64::from(published), "{}", point.name());
        assert_eq!(files_with(&root, ".eml").len(), usize::from(published));
        let _ = fs::remove_dir_all(&root);
    }
}

#[test]
fn full_scan_adopts_orphans_removes_twins_and_tracks_missing() {
    let root = fresh("scan");
    let mut s = open(&root);
    let a = s
        .eml_persist(
            &root,
            ACCOUNT,
            &mut Cursor::new(synthetic_eml(5000, 1)),
            &no_faults,
        )
        .unwrap();
    let dir = root.join(&a.rel_path).parent().unwrap().to_path_buf();

    // Órfão com conteúdo novo (ex.: banco restaurado de backup antigo).
    let orphan = dir.join("0b7e9a52-1d2c-4e3f-8a9b-aabbccddeeff.eml");
    fs::write(&orphan, synthetic_eml(4000, 2)).unwrap();
    // Cópia idêntica a uma já registrada, com outro nome.
    let twin = dir.join("1c8f0b63-2e3d-4f40-9bac-bbccddeeff00.eml");
    fs::copy(root.join(&a.rel_path), &twin).unwrap();
    // Arquivos fora do padrão: ignorados e preservados.
    let foreign = dir.join("nota.txt");
    fs::write(&foreign, b"x").unwrap();
    let bad_name = dir.join("assunto da mensagem.eml");
    fs::write(&bad_name, b"y").unwrap();
    // Temporário perdido.
    let stray = root
        .join("accounts")
        .join(ACCOUNT)
        .join("messages")
        .join(".tmp")
        .join("x.part");
    fs::create_dir_all(stray.parent().unwrap()).unwrap();
    fs::write(&stray, b"z").unwrap();

    let quick = s.eml_recover(&root, RecoveryMode::Quick).unwrap();
    assert_eq!((quick.stray_temps, quick.adopted), (1, 0));

    let rep = s.eml_recover(&root, RecoveryMode::Full).unwrap();
    assert_eq!(rep.adopted, 1, "{rep:?}");
    assert_eq!(rep.duplicates_removed, 1, "{rep:?}");
    assert!(orphan.exists() && !twin.exists());
    assert!(foreign.exists() && bad_name.exists());
    assert_eq!(s.eml_stats().unwrap().complete, 2);

    // Arquivo some (ex.: apagado fora do app) e depois volta.
    let path = root.join(&a.rel_path);
    let saved = fs::read(&path).unwrap();
    fs::remove_file(&path).unwrap();
    let rep = s.eml_recover(&root, RecoveryMode::Full).unwrap();
    assert_eq!(rep.missing, 1);
    assert_eq!(s.eml_stats().unwrap().missing, 1);
    assert!(!s.eml_verify(&root, &a.id).unwrap());
    fs::write(&path, &saved).unwrap();
    let rep = s.eml_recover(&root, RecoveryMode::Full).unwrap();
    assert_eq!(rep.restored, 1);
    assert!(s.eml_verify(&root, &a.id).unwrap());

    // Arquivo alterado fora do app: mantido, contado, nunca apagado.
    fs::write(&path, b"adulterado").unwrap();
    assert!(!s.eml_verify(&root, &a.id).unwrap());
    assert!(path.exists());
    let _ = fs::remove_dir_all(&root);
}
