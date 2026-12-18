//! Visualizador isolado de conteúdo de e-mail (spec §12, ADR 0009).
//!
//! O HTML de uma mensagem nunca passa pelo IPC nem é injetado na página
//! principal. Ele é servido por um protocolo próprio (`mfview`), num iframe
//! com `sandbox=""` (sem scripts, formulários, pop-ups nem navegação; origem
//! opaca) e com uma CSP de resposta que bloqueia qualquer recurso externo.
//!
//! Fase 1: só existem as fixtures do autoteste. A Fase 3 servirá aqui o HTML
//! sanitizado das mensagens, pelo mesmo caminho e com os mesmos cabeçalhos.

use tauri::http::{Request, Response, StatusCode, header};

use crate::selftest::SelfTest;

pub const SCHEME: &str = "mfview";

/// CSP aplicada a todo documento servido pelo visualizador. `sandbox` repete,
/// no próprio documento, as restrições do atributo do iframe.
pub const VIEW_CSP: &str = "default-src 'none'; style-src 'unsafe-inline'; img-src data:; \
     font-src 'none'; media-src 'none'; frame-src 'none'; form-action 'none'; \
     base-uri 'none'; sandbox";

fn not_found() -> Response<Vec<u8>> {
    Response::builder()
        .status(StatusCode::NOT_FOUND)
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .header(header::CACHE_CONTROL, "no-store")
        .body(b"not found".to_vec())
        .expect("resposta estática")
}

pub fn handle(selftest: Option<&SelfTest>, req: &Request<Vec<u8>>) -> Response<Vec<u8>> {
    let path = req.uri().path();
    let Some(st) = selftest else {
        return not_found();
    };
    if path != "/selftest/isolation" {
        return not_found();
    }
    let body = st.fixture().into_bytes();
    let mut b = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
        .header(header::CACHE_CONTROL, "no-store")
        .header("X-Content-Type-Options", "nosniff")
        .header("Referrer-Policy", "no-referrer");
    if st.mode.sandboxed() {
        b = b.header("Content-Security-Policy", VIEW_CSP);
    }
    b.body(body).expect("resposta do visualizador")
}
