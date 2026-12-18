//! Autoteste de isolamento no WebView real (scripts/selftest-isolation.ps1).
//!
//! `MAILFLOW_SELFTEST=isolation`: o visualizador carrega a fixture hostil com
//! todas as proteções. Passa se nenhuma conexão chegar ao espião TCP local e
//! nenhuma chamada chegar ao command `selftest_canary`.
//!
//! `MAILFLOW_SELFTEST=isolation-layers`: só sandbox + CSP, sem o bloqueio de
//! rede do WebView. Passa se não houver nenhuma requisição HTTP nem IPC; as
//! pré-conexões TCP sem pedido são contadas à parte (resíduo conhecido: um
//! `<iframe>` aninhado provoca pré-conexão no Chromium, ver ADR 0009).
//!
//! `MAILFLOW_SELFTEST=isolation-control`: a mesma fixture sem sandbox, sem
//! CSP e sem bloqueio de rede. Passa se o espião **receber** conexões,
//! provando que o detector funciona (controle positivo).
//!
//! O processo encerra sozinho com código 0 (passou) ou 2 (falhou); 3 se a
//! página principal não reportar a tempo (ex.: foi navegada para fora).

use std::io::{BufRead, BufReader};
use std::net::TcpListener;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Serialize;

const PRECONNECT: &str = "(sem-pedido)";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SelfTestMode {
    /// Todas as camadas de produção.
    Isolation,
    /// Sandbox + CSP, sem bloqueio de rede.
    IsolationLayers,
    /// Nenhuma camada (controle positivo).
    IsolationControl,
}

impl SelfTestMode {
    pub fn name(self) -> &'static str {
        match self {
            SelfTestMode::Isolation => "isolation",
            SelfTestMode::IsolationLayers => "isolation-layers",
            SelfTestMode::IsolationControl => "isolation-control",
        }
    }

    /// O WebView roda com a rede bloqueada?
    pub fn network_blocked(self) -> bool {
        self == SelfTestMode::Isolation
    }

    /// O documento recebe sandbox e CSP?
    pub fn sandboxed(self) -> bool {
        self != SelfTestMode::IsolationControl
    }
}

pub struct SelfTest {
    pub mode: SelfTestMode,
    port: u16,
    connections: Arc<AtomicU32>,
    /// Caminhos pedidos ao espião (só o nome do teste, nunca conteúdo real).
    hits: Arc<Mutex<Vec<String>>>,
    pub canary: AtomicU32,
}

#[derive(Debug, Serialize)]
pub struct SelfTestResult {
    pub mode: SelfTestMode,
    pub passed: bool,
    pub connections: u32,
    pub canary_calls: u32,
    /// Conexões com requisição HTTP.
    pub requests: u32,
    /// Conexões abertas sem nenhuma requisição (pré-conexão especulativa).
    pub preconnects: u32,
    pub hits: Vec<String>,
    pub frame_loaded: bool,
}

impl SelfTest {
    pub fn from_env() -> Option<SelfTest> {
        let mode = match std::env::var("MAILFLOW_SELFTEST").ok()?.as_str() {
            "isolation" => SelfTestMode::Isolation,
            "isolation-layers" => SelfTestMode::IsolationLayers,
            "isolation-control" => SelfTestMode::IsolationControl,
            _ => return None,
        };
        let listener = TcpListener::bind("127.0.0.1:0").ok()?;
        let port = listener.local_addr().ok()?.port();
        let connections = Arc::new(AtomicU32::new(0));
        let hits = Arc::new(Mutex::new(Vec::new()));
        let (c, h) = (Arc::clone(&connections), Arc::clone(&hits));
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                c.fetch_add(1, Ordering::SeqCst);
                let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
                let mut line = String::new();
                let got = BufReader::new(&stream).read_line(&mut line).unwrap_or(0);
                if got == 0 {
                    // Conexão aberta sem pedido (pré-conexão especulativa).
                    if let Ok(mut g) = h.lock() {
                        g.push(PRECONNECT.into());
                    }
                } else {
                    // "GET /nome HTTP/1.1" → "nome"
                    let path = line.split_whitespace().nth(1).unwrap_or("?");
                    let name: String = path
                        .trim_start_matches('/')
                        .chars()
                        .take(40)
                        .filter(|ch| ch.is_ascii_alphanumeric() || *ch == '-')
                        .collect();
                    if let Ok(mut g) = h.lock() {
                        g.push(name);
                    }
                }
            }
        });
        Some(SelfTest {
            mode,
            port,
            connections,
            hits,
            canary: AtomicU32::new(0),
        })
    }

    pub fn fixture(&self) -> String {
        // Diagnóstico: MAILFLOW_SELFTEST_FIXTURE troca a fixture sem recompilar.
        let html = std::env::var_os("MAILFLOW_SELFTEST_FIXTURE")
            .and_then(|p| std::fs::read_to_string(p).ok())
            .unwrap_or_else(|| include_str!("../selftest/isolation.html").to_string());
        html.replace("__PORT__", &self.port.to_string())
    }

    pub fn result(&self, frame_loaded: bool) -> SelfTestResult {
        let connections = self.connections.load(Ordering::SeqCst);
        let canary_calls = self.canary.load(Ordering::SeqCst);
        let mut hits = self.hits.lock().map(|g| g.clone()).unwrap_or_default();
        let preconnects = hits.iter().filter(|h| *h == PRECONNECT).count() as u32;
        let requests = hits.len() as u32 - preconnects;
        hits.sort();
        hits.dedup();
        let passed = frame_loaded
            && match self.mode {
                SelfTestMode::Isolation => connections == 0 && canary_calls == 0,
                SelfTestMode::IsolationLayers => requests == 0 && canary_calls == 0,
                SelfTestMode::IsolationControl => requests > 0,
            };
        SelfTestResult {
            mode: self.mode,
            passed,
            connections,
            canary_calls,
            requests,
            preconnects,
            hits,
            frame_loaded,
        }
    }
}
