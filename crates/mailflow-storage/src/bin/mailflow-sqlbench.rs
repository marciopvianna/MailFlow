//! Microbenchmark das consultas da Fase 0 sobre a base sintética.
//!
//! Uso: `cargo run --release -p mailflow-storage --bin mailflow-sqlbench -- [--messages N] [--accounts N] [--dir PASTA] [--runs N]`
//!
//! Cria (ou reaproveita) `mailflow-bench-<N>.sqlite3` em PASTA, mede cada consulta
//! `runs` vezes e imprime mediana e p95 em milissegundos, mais o plano de consulta.

use std::path::PathBuf;
use std::time::Instant;

use mailflow_core::{ConversationFilter, ConversationQuery};
use mailflow_storage::{SeedConfig, Store, synthetic::seed};

struct Args {
    messages: u32,
    accounts: u32,
    dir: PathBuf,
    runs: usize,
}

fn find(text: &str, limit: u32) -> mailflow_core::SearchQuery {
    mailflow_core::SearchQuery {
        text: text.into(),
        limit,
        ..Default::default()
    }
}

fn parse() -> Result<Args, String> {
    let mut a = Args {
        messages: 50_000,
        accounts: 3,
        dir: std::env::temp_dir(),
        runs: 50,
    };
    let mut it = std::env::args().skip(1);
    while let Some(flag) = it.next() {
        let val = it
            .next()
            .ok_or_else(|| format!("falta valor para {flag}"))?;
        match flag.as_str() {
            "--messages" => a.messages = val.parse().map_err(|_| "--messages inválido")?,
            "--accounts" => a.accounts = val.parse().map_err(|_| "--accounts inválido")?,
            "--dir" => a.dir = PathBuf::from(val),
            "--runs" => a.runs = val.parse().map_err(|_| "--runs inválido")?,
            _ => return Err(format!("opção desconhecida: {flag}")),
        }
    }
    Ok(a)
}

fn stats(mut v: Vec<f64>) -> (f64, f64) {
    v.sort_by(f64::total_cmp);
    let med = v[v.len() / 2];
    let p95 = v[((v.len() as f64 * 0.95).ceil() as usize)
        .saturating_sub(1)
        .min(v.len() - 1)];
    (med, p95)
}

fn time<T>(runs: usize, mut f: impl FnMut() -> T) -> (f64, f64) {
    f(); // aquecimento
    let mut v = Vec::with_capacity(runs);
    for _ in 0..runs {
        let t = Instant::now();
        std::hint::black_box(f());
        v.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    stats(v)
}

fn main() {
    let args = match parse() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    };
    let path = args.dir.join(format!(
        "mailflow-bench-{}-{}.sqlite3",
        args.accounts, args.messages
    ));
    let mut store = Store::open(&path).expect("abrir banco");
    if store.is_empty().expect("consultar banco") {
        let t = Instant::now();
        let cfg = SeedConfig {
            accounts: args.accounts,
            messages: args.messages,
            ..SeedConfig::default()
        };
        let r = seed(&mut store, &cfg).expect("gerar dados");
        println!(
            "seed: {} contas, {} conversas, {} mensagens, {} convites em {:.1} s",
            r.accounts,
            r.conversations,
            r.messages,
            r.invites,
            t.elapsed().as_secs_f64()
        );
    }
    let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    println!(
        "banco: {} ({:.1} MB)",
        path.display(),
        size as f64 / 1_048_576.0
    );
    println!("execuções por consulta: {}\n", args.runs);
    println!("{:<44} {:>10} {:>10}", "consulta", "mediana ms", "p95 ms");

    let q = |cursor: Option<String>, filter| ConversationQuery {
        cursor,
        filter,
        folder_id: None,
        account_id: None,
        mailbox_id: None,
        limit: 100,
    };
    let report =
        |name: &str, (med, p95): (f64, f64)| println!("{name:<44} {med:>10.3} {p95:>10.3}");

    report(
        "conversas: primeira página (100)",
        time(args.runs, || {
            store
                .conversations_list(&q(None, ConversationFilter::All))
                .unwrap()
        }),
    );

    // Cursor profundo: ~20 páginas adiante.
    let mut cur = None;
    for _ in 0..20 {
        let p = store
            .conversations_list(&q(cur.clone(), ConversationFilter::All))
            .unwrap();
        if p.next_cursor.is_none() {
            break;
        }
        cur = p.next_cursor;
    }
    report(
        "conversas: página 21 (cursor)",
        time(args.runs, || {
            store
                .conversations_list(&q(cur.clone(), ConversationFilter::All))
                .unwrap()
        }),
    );
    report(
        "conversas: não lidas",
        time(args.runs, || {
            store
                .conversations_list(&q(None, ConversationFilter::Unread))
                .unwrap()
        }),
    );
    report(
        "conversas: pasta Projetos (com subpasta)",
        time(args.runs, || {
            store
                .conversations_list(&ConversationQuery {
                    folder_id: Some(1),
                    ..q(None, ConversationFilter::All)
                })
                .unwrap()
        }),
    );
    report(
        "mensagens: 50 mais novas (conversa 1)",
        time(args.runs, || store.messages_page(1, None, 50).unwrap()),
    );
    let mid = store.messages_page(1, None, 100).unwrap().next_cursor;
    report(
        "mensagens: 50 anteriores (cursor)",
        time(args.runs, || {
            store.messages_page(1, mid.as_deref(), 50).unwrap()
        }),
    );
    report(
        "busca: \"proposta\" (50)",
        time(args.runs, || store.search(&find("proposta", 50)).unwrap()),
    );
    report(
        "busca: \"relatorio semanal\" sem acento",
        time(args.runs, || {
            store.search(&find("relatorio semanal", 50)).unwrap()
        }),
    );
    report(
        "busca: prefixo \"homolog\"",
        time(args.runs, || store.search(&find("homolog", 50)).unwrap()),
    );
    let now = SeedConfig::default().now;
    report(
        "agenda: 60 dias",
        time(args.runs, || {
            store
                .invites_range(now - 7 * 86_400, now + 60 * 86_400)
                .unwrap()
        }),
    );

    println!("\nplanos de consulta (EXPLAIN QUERY PLAN):");
    for (name, sql) in [
        (
            "lista",
            "SELECT id FROM conversations WHERE (last_at < 1 OR (last_at = 1 AND id < 1)) ORDER BY last_at DESC, id DESC LIMIT 101",
        ),
        (
            "não lidas",
            "SELECT id FROM conversations WHERE unread > 0 ORDER BY last_at DESC, id DESC LIMIT 101",
        ),
        (
            "mensagens",
            "SELECT id FROM messages WHERE conversation_id = 1 ORDER BY sent_at DESC, id DESC LIMIT 51",
        ),
        (
            "agenda",
            "SELECT id FROM invites WHERE starts_at >= 0 AND starts_at < 1 ORDER BY starts_at",
        ),
    ] {
        for line in store.explain(sql).unwrap() {
            println!("  {name:<10} {line}");
        }
    }
}
