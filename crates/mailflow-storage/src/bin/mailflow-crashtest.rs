//! Auxiliar dos testes de durabilidade: grava um `.eml` sintético e aborta
//! o processo (sem destrutores, sem flush) no ponto pedido.
//!
//! Uso: mailflow-crashtest <raiz-do-perfil> <conta-uuid> <ponto> <bytes> <semente>
//! Não é distribuído; só os testes o executam.

use std::io::Cursor;
use std::path::PathBuf;
use std::process::ExitCode;

use mailflow_storage::Store;
use mailflow_storage::eml::FaultPoint;

/// Mesmo gerador usado pelos testes para saber o hash esperado.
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

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 6 {
        eprintln!("uso: mailflow-crashtest <raiz> <conta> <ponto> <bytes> <semente>");
        return ExitCode::from(2);
    }
    let root = PathBuf::from(&args[1]);
    let Some(point) = FaultPoint::parse(&args[3]) else {
        eprintln!("ponto desconhecido");
        return ExitCode::from(2);
    };
    let (Ok(len), Ok(seed)) = (args[4].parse::<usize>(), args[5].parse::<u64>()) else {
        return ExitCode::from(2);
    };
    std::fs::create_dir_all(root.join("database")).expect("pasta do banco");
    let mut store = Store::open(&root.join("database").join("mailflow.sqlite3")).expect("banco");
    let bytes = synthetic_eml(len, seed);
    let hook = move |p: FaultPoint| {
        if p == point {
            std::process::abort();
        }
        Ok(())
    };
    match store.eml_persist(&root, &args[2], &mut Cursor::new(bytes), &hook) {
        Ok(_) => ExitCode::SUCCESS, // o ponto não foi atingido (ex.: deduplicação)
        Err(e) => {
            eprintln!("erro: {e}");
            ExitCode::from(3)
        }
    }
}
