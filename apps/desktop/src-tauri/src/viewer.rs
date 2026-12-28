//! Visualizador isolado de conteúdo de e-mail (spec §12, ADR 0009).
//!
//! O HTML de uma mensagem nunca passa pelo IPC nem é injetado na página
//! principal. Ele é servido por um protocolo próprio (`mfview`), num iframe
//! com `sandbox=""` (sem scripts, formulários, pop-ups nem navegação; origem
//! opaca) e com uma CSP de resposta que bloqueia qualquer recurso externo.
//!
//! Serve as fixtures do autoteste (`/selftest/isolation`) e, na Fase 3, o
//! original de cada mensagem (`/message/<id>`): o `.eml` é lido do disco,
//! conferido pelo SHA-256 e o HTML sanitizado (`mailflow_mail::html`). O
//! recorte da assinatura (`/signature/<id>`) segue o mesmo caminho.
//!
//! Dois pedidos vêm de dentro do documento, sem script e sem sair do app
//! (ADR 0031): `/link/<vista>/<n>`, o clique num link, e `/height/<vista>/<px>`,
//! a altura do conteúdo. `<vista>` é um número sorteado por quem montou o
//! iframe. A resposta é vazia (204: o iframe não navega) e a janela recebe só
//! esses números.

use serde::Serialize;
use tauri::http::{Request, Response, StatusCode, header};
use tauri::{AppHandle, Emitter};

use mailflow_mail::html::ViewOptions;

use crate::AppState;
use crate::selftest::SelfTest;

pub const SCHEME: &str = "mfview";

/// CSP aplicada a todo documento servido pelo visualizador. `sandbox` repete,
/// no próprio documento, as restrições do atributo do iframe. Além de `data:`,
/// as imagens só alcançam o caminho que recebe a altura.
fn view_csp() -> String {
    format!(
        "default-src 'none'; style-src 'unsafe-inline'; img-src data: {}; \
         font-src 'none'; media-src 'none'; frame-src 'none'; form-action 'none'; \
         base-uri 'none'; sandbox",
        crate::commands::viewer_url("/height/")
    )
}

/// O que o documento informou, por números: nada do e-mail vai no evento.
#[derive(Clone, Serialize)]
struct ViewEvent {
    view: u32,
    link: Option<u32>,
    height: Option<u32>,
}

/// `Some`: era um pedido de dentro do documento, já repassado à janela.
fn signal(app: &AppHandle, path: &str) -> Option<Response<Vec<u8>>> {
    let event = parse_signal(path)?;
    let _ = app.emit("mail_view", event);
    Some(
        Response::builder()
            .status(StatusCode::NO_CONTENT)
            .header(header::CACHE_CONTROL, "no-store")
            .body(Vec::new())
            .expect("resposta vazia"),
    )
}

fn parse_signal(path: &str) -> Option<ViewEvent> {
    let mut parts = path.strip_prefix('/')?.split('/');
    let kind = parts.next()?;
    let view = parts.next()?.parse().ok()?;
    let n = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    let (link, height) = match kind {
        "link" => (Some(n), None),
        "height" => (None, Some(n)),
        _ => return None,
    };
    Some(ViewEvent { view, link, height })
}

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
        b = b.header("Content-Security-Policy", view_csp());
    }
    b.body(body).expect("resposta do visualizador")
}

/// Chamado fora da thread da janela (protocolo assíncrono): lê e sanitiza.
pub fn handle(app: &AppHandle, st: &AppState, req: &Request<Vec<u8>>) -> Response<Vec<u8>> {
    let path = req.uri().path();
    if let Some(r) = signal(app, path) {
        return r;
    }
    if let Some(id) = path.strip_prefix("/message/") {
        // `?images=1`: o usuário confirmou carregar as imagens externas.
        // `view=<n>`: quem mostra quer os cliques; `height=1`: e a altura.
        let has = |k: &str| {
            req.uri()
                .query()
                .is_some_and(|q| q.split('&').any(|p| p == k))
        };
        let view = req
            .uri()
            .query()
            .and_then(|q| q.split('&').find_map(|p| p.strip_prefix("view=")))
            .and_then(|v| v.parse::<u32>().ok());
        let opts = ViewOptions {
            load_remote: has("images=1"),
            link_prefix: view.map(|v| format!("/link/{v}/")),
            height_prefix: view
                .filter(|_| has("height=1"))
                .map(|v| format!("/height/{v}/")),
        };
        return message(st, id, &opts);
    }
    if let Some(id) = path.strip_prefix("/signature/") {
        let load = req
            .uri()
            .query()
            .is_some_and(|q| q.split('&').any(|p| p == "images=1"));
        return signature(st, id, load);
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

/// O `.eml` da mensagem. Só o caminho é buscado com a trava do banco; a
/// leitura vem depois. `None`: a mensagem não existe aqui.
fn read_message(st: &AppState, id: &str) -> Option<Option<Vec<u8>>> {
    let id = id.parse::<i64>().ok()?;
    let eml = st.store.lock().ok().and_then(|s| {
        let eml = s.messages_eml(&[id]).ok()?.remove(&id)?;
        s.eml_ref(&eml).ok()
    })?;
    Some(eml.read(&st.profile.location.root).ok())
}

/// A assinatura de quem enviou, como está no e-mail.
pub fn sender_signature(
    raw: &[u8],
    load_remote: bool,
) -> Option<mailflow_mail::signature::SignatureView> {
    let from = mailflow_mail::mime::summarize(raw).from?;
    let name = from.name.unwrap_or_else(|| from.email.clone());
    mailflow_mail::signature::view(raw, &name, load_remote)
}

fn signature(st: &AppState, id: &str, load_remote: bool) -> Response<Vec<u8>> {
    match read_message(st, id)
        .flatten()
        .and_then(|raw| sender_signature(&raw, load_remote))
    {
        Some(v) => html_response(v.document.into_bytes(), true),
        None => not_found(),
    }
}

fn message(st: &AppState, id: &str, opts: &ViewOptions) -> Response<Vec<u8>> {
    let doc = match read_message(st, id) {
        None => return not_found(),
        Some(Some(raw)) => mailflow_mail::html::original_with(&raw, opts).document,
        Some(None) => mailflow_mail::html::unreadable_document(),
    };
    html_response(doc.into_bytes(), true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signals_carry_only_numbers() {
        let e = parse_signal("/link/7/3").unwrap();
        assert_eq!((e.view, e.link, e.height), (7, Some(3), None));
        let e = parse_signal("/height/7/480").unwrap();
        assert_eq!((e.view, e.link, e.height), (7, None, Some(480)));
        for bad in [
            "/message/7",
            "/link/7",
            "/link/7/3/1",
            "/link/x/3",
            "/link/7/-1",
            "/height/7/https:",
            "",
        ] {
            assert!(parse_signal(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn images_reach_only_the_height_path() {
        let csp = view_csp();
        assert!(csp.contains("localhost/height/;"));
        assert!(csp.contains("default-src 'none'") && csp.ends_with("sandbox"));
        assert!(!csp.contains("script-src"));
    }
}
