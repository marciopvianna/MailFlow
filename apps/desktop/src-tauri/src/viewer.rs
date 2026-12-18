//! Visualizador isolado de conteúdo de e-mail (spec §12, ADR 0009).
//!
//! O HTML de uma mensagem nunca passa pelo IPC nem é injetado na página
//! principal. Ele é servido por um protocolo próprio (`mfview`), num iframe
//! com `sandbox=""` (sem scripts, formulários, pop-ups nem navegação; origem
//! opaca) e com uma CSP de resposta que bloqueia qualquer recurso externo.
//!
//! Serve as fixtures do autoteste (`/selftest/isolation`) e, na Fase 3, o
//! original de cada mensagem (`/message/<id>`): o `.eml` é lido do disco,
//! conferido pelo SHA-256 e o HTML sanitizado (`mailflow_mail::html`).

use tauri::http::{Request, Response, StatusCode, header};

use crate::AppState;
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

fn html_response(body: Vec<u8>, csp: bool) -> Response<Vec<u8>> {
    let mut b = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
        .header(header::CACHE_CONTROL, "no-store")
        .header("X-Content-Type-Options", "nosniff")
        .header("Referrer-Policy", "no-referrer");
    if csp {
        b = b.header("Content-Security-Policy", VIEW_CSP);
    }
    b.body(body).expect("resposta do visualizador")
}

/// Chamado fora da thread da janela (protocolo assíncrono): lê e sanitiza.
pub fn handle(st: &AppState, req: &Request<Vec<u8>>) -> Response<Vec<u8>> {
    let path = req.uri().path();
    if let Some(id) = path.strip_prefix("/message/") {
        // `?images=1`: o usuário confirmou carregar as imagens externas.
        let load = req
            .uri()
            .query()
            .is_some_and(|q| q.split('&').any(|p| p == "images=1"));
        return message(st, id, load);
    }
    if path.starts_with("/signature-preview/") {
        let doc = st
            .signature_preview
            .lock()
            .map(|d| d.clone())
            .unwrap_or_default();
        return if doc.is_empty() {
            not_found()
        } else {
            html_response(doc.into_bytes(), true)
        };
    }
    selftest(st.selftest.as_deref(), path)
}

fn selftest(selftest: Option<&SelfTest>, path: &str) -> Response<Vec<u8>> {
    let Some(st) = selftest else {
        return not_found();
    };
    if path != "/selftest/isolation" {
        return not_found();
    }
    html_response(st.fixture().into_bytes(), st.mode.sandboxed())
}

fn message(st: &AppState, id: &str, load_remote: bool) -> Response<Vec<u8>> {
    let Ok(id) = id.parse::<i64>() else {
        return not_found();
    };
    // Só o caminho é buscado com a trava do banco; a leitura vem depois.
    let eml = st.store.lock().ok().and_then(|s| {
        let eml = s.messages_eml(&[id]).ok()?.remove(&id)?;
        s.eml_ref(&eml).ok()
    });
    let Some(eml) = eml else {
        return not_found();
    };
    let doc = match eml.read(&st.profile.location.root) {
        Ok(raw) => mailflow_mail::html::original_with(&raw, load_remote).document,
        Err(_) => mailflow_mail::html::unreadable_document(),
    };
    html_response(doc.into_bytes(), true)
}
