//! Texto conversacional: só o que a pessoa escreveu nesta mensagem.
//!
//! Remove, nesta ordem: anotações de link (`[https://…]`), o histórico citado
//! (cabeçalhos de resposta e encaminhamento e linhas `>`), a assinatura
//! (`-- `, despedida, "Enviado do meu…", aviso de confidencialidade, linhas
//! finais de contato). O texto completo continua no `.eml` e a interface
//! sempre oferece "Mostrar texto completo" quando algo foi cortado.
//!
//! Heurístico por natureza: na dúvida, mantém. Se a limpeza deixar a
//! mensagem vazia, devolve o texto original.

/// Resultado da limpeza.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Clean {
    pub text: String,
    /// Algo foi removido (a interface mostra "Mostrar texto completo").
    pub trimmed: bool,
}

/// Linha sem marcadores de ênfase do texto gerado a partir de HTML (`*De:*`).
fn bare(line: &str) -> String {
    line.trim()
        .trim_matches(|c| c == '*' || c == '_')
        .trim()
        .to_lowercase()
}

fn starts_any(l: &str, prefixes: &[&str]) -> bool {
    prefixes.iter().any(|p| l.starts_with(p))
}

/// Remove `[https://…]`, `<https://…>`, `[mailto:…]` e `<mailto:…>`.
fn strip_link_notes(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(i) = rest.find(['[', '<']) {
        let close = if rest.as_bytes()[i] == b'[' { ']' } else { '>' };
        let inner_start = i + 1;
        let lower = rest[inner_start..].to_ascii_lowercase();
        let is_link = ["http://", "https://", "mailto:"]
            .iter()
            .any(|p| lower.starts_with(p));
        match (is_link, rest[inner_start..].find(close)) {
            (true, Some(j)) => {
                out.push_str(rest[..i].trim_end());
                rest = &rest[inner_start + j + 1..];
            }
            _ => {
                out.push_str(&rest[..inner_start]);
                rest = &rest[inner_start..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Linha feita só de marcadores entre colchetes (`[linkedin] [image: logo]`).
fn only_bracket_tokens(line: &str) -> bool {
    let t = line.trim();
    if !t.starts_with('[') {
        return false;
    }
    let mut depth = 0i32;
    for c in t.chars() {
        match c {
            '[' => depth += 1,
            ']' => depth -= 1,
            c if depth == 0 && !c.is_whitespace() => return false,
            _ => {}
        }
    }
    depth == 0
}

const FORWARD_MARKERS: [&str; 7] = [
    "forwarded message",
    "mensagem encaminhada",
    "begin forwarded message",
    "início da mensagem encaminhada",
    "mensaje reenviado",
    "inicio del mensaje reenviado",
    "message transféré",
];
const ORIGINAL_MARKERS: [&str; 4] = [
    "original message",
    "mensagem original",
    "mensaje original",
    "message d'origine",
];
const HEADER_FROM: [&str; 3] = ["de:", "from:", "von:"];
const HEADER_REST: [&str; 16] = [
    "enviada em:",
    "enviado em:",
    "enviada:",
    "enviado:",
    "sent:",
    "date:",
    "data:",
    "para:",
    "to:",
    "assunto:",
    "subject:",
    "cc:",
    "enviado el:",
    "enviada el:",
    "fecha:",
    "asunto:",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cut {
    Reply,
    Forward,
}

/// Bloco de cabeçalho "De: / Enviada em: / Para:" começando na linha `i`.
fn header_block_at(lines: &[&str], i: usize) -> bool {
    if !starts_any(&bare(lines[i]), &HEADER_FROM) {
        return false;
    }
    lines
        .iter()
        .skip(i + 1)
        .take(6)
        .filter(|l| starts_any(&bare(l), &HEADER_REST))
        .count()
        >= 2
}

/// "Em … escreveu:" / "On … wrote:", inclusive quebrado em duas linhas.
fn attribution_at(lines: &[&str], i: usize) -> bool {
    let one = bare(lines[i]);
    let ends = |s: &str| {
        ["escreveu:", "wrote:", "escribió:", "a écrit :"]
            .iter()
            .any(|e| s.ends_with(e))
    };
    let begins =
        |s: &str| starts_any(s, &["em ", "on ", "no dia ", "le ", "el "]) || s.contains('@');
    if ends(&one) && begins(&one) {
        return true;
    }
    if let Some(next) = lines.get(i + 1) {
        let two = format!("{one} {}", bare(next));
        return begins(&one) && ends(&two) && one.len() < 200;
    }
    false
}

/// Primeiro ponto onde começa o histórico citado.
fn find_history(lines: &[&str]) -> Option<(usize, Cut)> {
    for i in 0..lines.len() {
        let l = bare(lines[i]);
        let dashed = l.contains("---") || l.contains("___");
        if FORWARD_MARKERS.iter().any(|m| l.contains(m)) && (dashed || l.ends_with(':')) {
            return Some((i, Cut::Forward));
        }
        if dashed && ORIGINAL_MARKERS.iter().any(|m| l.contains(m)) {
            return Some((i, Cut::Reply));
        }
        if attribution_at(lines, i) {
            return Some((i, Cut::Reply));
        }
        if header_block_at(lines, i) {
            // Linha de sublinhados logo acima (Outlook) vai junto.
            let start = if i > 0
                && lines[i - 1].trim().chars().all(|c| c == '_')
                && !lines[i - 1].trim().is_empty()
            {
                i - 1
            } else {
                i
            };
            return Some((start, Cut::Reply));
        }
    }
    None
}

/// Corpo do encaminhamento: depois do bloco de cabeçalho que segue o marcador.
fn forwarded_body<'a>(lines: &[&'a str], marker: usize) -> Vec<&'a str> {
    let mut i = marker + 1;
    // Pula linhas de cabeçalho (De:, Date:, Subject:, To:…) e a linha vazia seguinte.
    while i < lines.len() {
        let b = bare(lines[i]);
        if b.is_empty() {
            i += 1;
            if i < lines.len()
                && !bare(lines[i]).is_empty()
                && !starts_any(&bare(lines[i]), &HEADER_REST)
            {
                break;
            }
            continue;
        }
        if starts_any(&b, &HEADER_FROM) || starts_any(&b, &HEADER_REST) {
            i += 1;
            continue;
        }
        break;
    }
    lines[i.min(lines.len())..].to_vec()
}

const CLOSINGS: [&str; 45] = [
    "att",
    "att.",
    "atte",
    "at.te",
    "atenciosamente",
    "abraços",
    "abraço",
    "abs",
    "um abraço",
    "grande abraço",
    "obrigado",
    "obrigada",
    "muito obrigado",
    "muito obrigada",
    "cordialmente",
    "grato",
    "grata",
    "saudações",
    "sds",
    "regards",
    "best regards",
    "kind regards",
    "best",
    "thanks",
    "thank you",
    "cheers",
    "sinceramente",
    "saludos",
    "un saludo",
    "saludos cordiales",
    "un cordial saludo",
    "cordial saludo",
    "cordiales saludos",
    "atentamente",
    "un abrazo",
    "abrazos",
    "gracias",
    "muchas gracias",
    "gracias y saludos",
    "quedo atento",
    "quedo atenta",
    "warm regards",
    "many thanks",
    "sincerely",
    "yours sincerely",
];
const MOBILE: [&str; 10] = [
    "enviado do meu",
    "enviado de meu",
    "sent from my",
    "enviado do outlook",
    "get outlook for",
    "obter o outlook",
    "enviado pelo",
    "enviado desde mi",
    "enviado desde outlook",
    "obtener outlook",
];
const DISCLAIMERS: [&str; 14] = [
    "esta mensagem",
    "este e-mail",
    "este email",
    "this e-mail",
    "this email",
    "this message",
    "aviso legal",
    "aviso de confidencialidade",
    "confidencialidade",
    "antes de imprimir",
    "disclaimer",
    "este mensaje",
    "este correo",
    "aviso de confidencialidad",
];

fn is_closing(line: &str) -> bool {
    let l = bare(line);
    let core = l.trim_end_matches([',', '.', '!', ':', ';', ' ']);
    if CLOSINGS.contains(&core) {
        return true;
    }
    // "Att, Fulano" / "Atenciosamente, Fulano" numa linha só.
    [
        "att,",
        "att.",
        "att ",
        "atenciosamente,",
        "abs,",
        "abraços,",
        "regards,",
        "atentamente,",
        "saludos,",
    ]
    .iter()
    .any(|p| l.starts_with(p))
        && l.chars().count() <= 60
}

/// Linha típica de bloco de contato no fim da assinatura.
fn is_contact_line(line: &str) -> bool {
    let l = bare(line);
    if l.is_empty() || only_bracket_tokens(line) {
        return true;
    }
    let digits = l.chars().filter(|c| c.is_ascii_digit()).count();
    let letters = l.chars().filter(|c| c.is_alphabetic()).count();
    l.contains("http")
        || l.contains("www.")
        || (l.contains('@') && !l.contains(' '))
        || (digits >= 8 && letters <= 12)
        || starts_any(
            &l,
            &[
                "tel", "fone", "cel", "whatsapp", "phone", "mobile", "ramal", "móvil", "movil",
            ],
        )
        || l.contains("whatsapp")
}

/// Textos alternativos dos ícones de campo de um gerador de assinaturas
/// comum. Sozinhos numa linha, com esta grafia, não são texto de pessoa.
const TEMPLATE_FIELDS: [&str; 2] = ["mobilePhone", "emailAddress"];
const SOCIAL: [&str; 9] = [
    "linkedin",
    "facebook",
    "instagram",
    "whatsapp",
    "twitter",
    "youtube",
    "telegram",
    "tiktok",
    "pinterest",
];

/// Linha feita só de nomes de rede social, mesmo colados (`linkedinfacebook`).
fn is_social_line(line: &str) -> bool {
    let l = bare(line);
    let mut rest = l.as_str();
    while let Some(next) = SOCIAL.iter().find_map(|s| rest.strip_prefix(s)) {
        rest = next.trim_start();
    }
    !l.is_empty() && rest.is_empty()
}

/// Ícones colados numa palavra só (`linkedinfacebook`): ninguém escreve assim.
fn is_glued_social(line: &str) -> bool {
    let l = bare(line);
    is_social_line(line) && !l.contains(' ') && !SOCIAL.contains(&l.as_str())
}

/// Início da assinatura de gerador: o primeiro campo (`mobilePhone`…) ou os
/// ícones de rede social logo acima, com só linhas curtas (nome, cargo) entre
/// eles. Nome e cargo sem ícones acima ficam: não há como separá-los do texto.
fn template_signature_at(lines: &[&str]) -> Option<usize> {
    const NEAR: usize = 16;
    let field = lines
        .iter()
        .position(|l| TEMPLATE_FIELDS.contains(&l.trim()))?;
    let mut start = field;
    for i in (field.saturating_sub(NEAR)..field).rev() {
        let t = lines[i].trim();
        if is_social_line(t) {
            start = i;
        } else if t.chars().count() > 60 || t.ends_with(['.', '!', '?', ':', ',', ';']) {
            break;
        }
    }
    Some(start)
}

/// Corta a assinatura. Só corta se sobrar algum texto antes.
fn cut_signature(lines: &mut Vec<&str>) -> bool {
    let has_text_before =
        |lines: &[&str], i: usize| lines[..i].iter().any(|l| !l.trim().is_empty());
    let mut cut = None;
    for (i, line) in lines.iter().enumerate() {
        let t = line.trim_end();
        let b = bare(line);
        let hit = t == "--"
            || t == "-- "
            || line.trim_end_matches('\r') == "-- "
            || starts_any(&b, &MOBILE)
            || is_closing(line)
            || (starts_any(&b, &DISCLAIMERS) && i * 3 >= lines.len());
        if hit && has_text_before(lines, i) {
            cut = Some(i);
            break;
        }
    }
    if let Some(i) = template_signature_at(lines).filter(|&i| has_text_before(lines, i)) {
        cut = Some(cut.map_or(i, |c: usize| c.min(i)));
    }
    let mut trimmed = false;
    if let Some(i) = cut {
        lines.truncate(i);
        trimmed = true;
    }
    // Linhas finais de contato (telefone, site, e-mail, ícones de rede social).
    while lines.len() > 1 && is_contact_line(lines[lines.len() - 1]) {
        let last_non_empty = !lines[lines.len() - 1].trim().is_empty();
        lines.pop();
        trimmed |= last_non_empty;
    }
    // Último parágrafo curto com uma linha de contato no meio ("Nome /
    // (48) 9… / Empresa"): é assinatura, se houver texto antes dele.
    if let Some(blank) = lines.iter().rposition(|l| l.trim().is_empty()) {
        let block = &lines[blank + 1..];
        let short = !block.is_empty()
            && block.len() <= 6
            && block.iter().all(|l| l.trim().chars().count() <= 60);
        let contact = block
            .iter()
            .any(|l| !l.trim().is_empty() && is_contact_line(l));
        if short && contact && has_text_before(lines, blank) {
            lines.truncate(blank);
            trimmed = true;
        }
    }
    // Depois de tirar os contatos, o texto termina nos ícones colados.
    if let Some(i) = lines.iter().position(|l| is_glued_social(l))
        && lines[i..]
            .iter()
            .all(|l| l.trim().is_empty() || is_social_line(l))
        && has_text_before(lines, i)
    {
        lines.truncate(i);
        trimmed = true;
    }
    trimmed
}

fn tidy(lines: &[&str]) -> String {
    let mut out: Vec<&str> = Vec::new();
    for l in lines {
        let blank = l.trim().is_empty();
        if blank && out.last().is_none_or(|p| p.trim().is_empty()) {
            continue;
        }
        out.push(l.trim_end());
    }
    while out.last().is_some_and(|l| l.trim().is_empty()) {
        out.pop();
    }
    out.join("\n")
}

/// Texto que a pessoa escreveu nesta mensagem.
pub fn conversational(full: &str) -> Clean {
    let normalized = full.replace("\r\n", "\n");
    let delinked: Vec<String> = normalized
        .lines()
        .map(strip_link_notes)
        .filter(|l| !only_bracket_tokens(l))
        .collect();
    let link_noise = delinked.len() != normalized.lines().count();
    let lines: Vec<&str> = delinked.iter().map(String::as_str).collect();

    let (mut body, mut trimmed): (Vec<&str>, bool) = match find_history(&lines) {
        Some((i, kind)) => {
            let before: Vec<&str> = lines[..i].to_vec();
            // Antes do histórico só há assinatura (despedida, contato, rodapé)?
            let empty_before = before.iter().all(|l| {
                let b = bare(l);
                b.is_empty() || is_closing(l) || is_contact_line(l) || starts_any(&b, &MOBILE)
            });
            if empty_before && kind == Cut::Forward {
                // Só encaminhou: o conteúdo é a mensagem encaminhada, já limpa.
                let inner = forwarded_body(&lines, i).join("\n");
                let c = conversational(&inner);
                if !c.text.trim().is_empty() {
                    return Clean {
                        text: c.text,
                        trimmed: true,
                    };
                }
                // Encaminhamento sem texto (só anexo): mostra tudo.
                return Clean {
                    text: tidy(&normalized.lines().collect::<Vec<_>>()),
                    trimmed: false,
                };
            }
            if empty_before {
                (lines.clone(), false)
            } else {
                (before, true)
            }
        }
        None => (lines.clone(), false),
    };
    let before_quotes = body.len();
    body.retain(|l| !l.trim_start().starts_with('>'));
    trimmed |= body.len() != before_quotes;
    trimmed |= cut_signature(&mut body);

    let text = tidy(&body);
    if text.trim().is_empty() {
        return Clean {
            text: tidy(&normalized.lines().collect::<Vec<_>>()),
            trimmed: false,
        };
    }
    Clean {
        text,
        trimmed: trimmed || link_noise,
    }
}

/// Linhas escritas nesta mensagem (sem histórico nem citação) e onde começa o
/// que [`conversational`] corta como assinatura (o total, se nada é cortado).
pub(crate) fn signature_parts(full: &str) -> (Vec<String>, usize) {
    let normalized = full.replace("\r\n", "\n");
    let mut lines: Vec<String> = normalized
        .lines()
        .map(strip_link_notes)
        .filter(|l| !only_bracket_tokens(l))
        .collect();
    let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    if let Some((i, _)) = find_history(&refs) {
        lines.truncate(i);
    }
    lines.retain(|l| !l.trim_start().starts_with('>'));
    let mut body: Vec<&str> = lines.iter().map(String::as_str).collect();
    cut_signature(&mut body);
    let cut = body.len();
    (lines, cut)
}

/// Linha que não faz parte dos dados da assinatura: despedida, rodapé do
/// celular, separador, ícones e rótulos do gerador.
pub(crate) fn is_signature_noise(line: &str) -> bool {
    let b = bare(line);
    b.chars().all(|c| !c.is_alphanumeric())
        || is_closing(line)
        || starts_any(&b, &MOBILE)
        || is_social_line(line)
        || only_bracket_tokens(line)
        || TEMPLATE_FIELDS.contains(&line.trim())
        || matches!(b.as_str(), "website" | "address")
}

pub(crate) fn is_disclaimer(line: &str) -> bool {
    starts_any(&bare(line), &DISCLAIMERS)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clean(s: &str) -> String {
        conversational(s).text
    }

    #[test]
    fn outlook_reply_header_and_signature_are_removed() {
        let s = "Boa tarde pessoal!\n\nEstamos de acordo, conforme falamos.\n\nAtenciosamente,\n\n\
                 *FULANA DE TAL*\nGestora\nAvenida Exemplo, 100 – Centro\nwww.exemplo.com.br\n\n\
                 ________________________________\n*De:* Beltrano <b@exemplo.com.br>\n\
                 *Enviada em:* quarta-feira, 9 de abril de 2025 17:21\n*Para:* c@exemplo.com.br\n\
                 *Assunto:* RES: Projeto\n\nTexto antigo\n";
        let c = conversational(s);
        assert_eq!(
            c.text,
            "Boa tarde pessoal!\n\nEstamos de acordo, conforme falamos."
        );
        assert!(c.trimmed);
    }

    #[test]
    fn gmail_attribution_and_quotes_are_removed() {
        let s = "Pode ser amanhã.\n\nEm seg., 1 de dez. de 2025 às 10:00, Ana <ana@x.org>\nescreveu:\n\n> Que tal hoje?\n> Ana\n";
        assert_eq!(clean(s), "Pode ser amanhã.");
        let en = "Sure.\n\nOn Mon, Dec 1, 2025 at 10:00 AM Ana <ana@x.org> wrote:\n> ok?\n";
        assert_eq!(clean(en), "Sure.");
    }

    #[test]
    fn forward_only_shows_forwarded_content() {
        let s = "Att, Fulano (48) 99999 0000 Whatsapp\n\n---------- Forwarded message ---------\n\
                 De: Ana <ana@x.org>\nDate: sex., 26 de dez. de 2025\nSubject: Proposta\nTo: <b@x.org>\n\n\
                 Segue a proposta revisada.\n\nAbraços,\nAna\n";
        let c = conversational(s);
        assert_eq!(c.text, "Segue a proposta revisada.");
        assert!(c.trimmed);
    }

    #[test]
    fn forward_without_text_shows_everything() {
        let s = "---------- Forwarded message ---------\nDe: Ana <ana@x.org>\nSubject: Arquivo\nTo: <b@x.org>\n\n";
        let c = conversational(s);
        assert!(c.text.contains("Forwarded message"));
        assert!(!c.trimmed);
    }

    #[test]
    fn forward_with_comment_keeps_only_comment() {
        let s = "Veja isso.\n\n-------- Mensagem encaminhada --------\nDe: x@x.org\nAssunto: y\n\ncorpo\n";
        assert_eq!(clean(s), "Veja isso.");
    }

    #[test]
    fn link_notes_and_social_icons_are_removed() {
        let s = "Olá, segue o link do site [https://exemplo.com] combinado.\n\n[linkedin] [https://www.linkedin.com/x]\n[facebook] [https://facebook.com/x]\n";
        let c = conversational(s);
        assert_eq!(c.text, "Olá, segue o link do site combinado.");
        assert!(c.trimmed);
    }

    #[test]
    fn mobile_footer_and_dash_signature() {
        assert_eq!(clean("Combinado!\n\nEnviado do meu iPhone"), "Combinado!");
        assert_eq!(clean("Combinado!\n-- \nFulano\nCargo"), "Combinado!");
    }

    #[test]
    fn short_thanks_alone_is_kept() {
        // Mensagem que é só "Obrigado!" não pode sumir.
        assert_eq!(clean("Obrigado!"), "Obrigado!");
        assert_eq!(
            clean("Obrigado pela ajuda, vou testar hoje."),
            "Obrigado pela ajuda, vou testar hoje."
        );
    }

    #[test]
    fn plain_message_is_untouched() {
        let s = "Linha 1\n\nLinha 2 com email a@b.com no meio da frase.\nFim.";
        let c = conversational(s);
        assert_eq!(c.text, s);
        assert!(!c.trimmed);
    }

    #[test]
    fn message_that_is_only_a_quote_falls_back_to_full_text() {
        let s = "> só citação\n> nada novo";
        let c = conversational(s);
        assert_eq!(c.text, s);
        assert!(!c.trimmed);
    }

    #[test]
    fn short_contact_block_at_the_end_is_a_signature() {
        let s = "Pode enviar o contrato.\n\nFulano de Tal\n(48) 99999-0000\nEmpresa Exemplo";
        assert_eq!(clean(s), "Pode enviar o contrato.");
        // Parágrafo final sem contato fica.
        let t = "Pode enviar.\n\nDepois conversamos sobre o prazo.";
        assert_eq!(clean(t), t);
    }

    #[test]
    fn disclaimer_at_the_end_is_cut() {
        let s = "Recebido, obrigado.\n\nFulano\n\nEsta mensagem pode conter informação confidencial e é destinada apenas ao destinatário.";
        assert_eq!(clean(s), "Recebido, obrigado.\n\nFulano");
    }

    #[test]
    fn signature_generator_with_icon_names_is_cut() {
        let sig = "linkedinfacebook\ninstagram\nwhatsapp\n\n    FulanoTal\n\nDesenvolvimento\n\n\
                   Empresa Exemplo\n\nmobilePhone\n\n\t(48) 3000-0000 <tel:(48) 3000-0000>\n\
                   emailAddress\n\n\tfulano@exemplo.com.br\nwebsite\n\n\
                   \twww.exemplo.com.br <www.exemplo.com.br>\naddress\n\n\tCidade - SC\n\n\
                   Leia os nossos conteúdos no Blog\n";
        let c = conversational(&format!("Respondendo algo.\n\n{sig}"));
        assert_eq!(c.text, "Respondendo algo.");
        assert!(c.trimmed);
        // Sem ponto final o texto da pessoa também fica.
        assert_eq!(clean(&format!("email 2\n\n{sig}")), "email 2");
        // Só os ícones no fim, sem os campos.
        assert_eq!(
            clean("Pode ser.\n\nlinkedinfacebook\ninstagram\nwhatsapp\n(48) 3000-0000\n"),
            "Pode ser."
        );
        // Só a assinatura: volta inteira.
        assert!(clean(sig).contains("FulanoTal"));
    }

    #[test]
    fn social_names_and_field_words_written_by_a_person_are_kept() {
        let s = "Faltam os links:\n\ninstagram\nwhatsapp\n\nConsegue mandar hoje?";
        assert_eq!(clean(s), s);
        let t = "O campo mobilePhone veio vazio.\n\nPode ver o emailAddress também?";
        assert_eq!(clean(t), t);
    }

    #[test]
    fn spanish_history_and_closings_are_cut() {
        for t in [
            "Perfecto.\n\nEl jue, 18 dic 2026 a las 10:00, Ana <ana@example.test> escribió:\n> Hola",
            "Perfecto.\n\nDe: Ana <ana@example.test>\nEnviado el: jueves, 18 de diciembre\nPara: Luis\nAsunto: Obra\n\nHola",
            "Perfecto.\n\nUn saludo,\nLuis",
            "Perfecto.\n\nSaludos cordiales\nLuis Pérez",
            "Perfecto.\n\nEnviado desde mi iPhone",
        ] {
            assert_eq!(clean(t), "Perfecto.", "{t}");
        }
        // No meio da frase, as mesmas palavras ficam.
        let t = "Muchas gracias por el presupuesto.\n\nEl jefe escribió: está aprobado.";
        assert_eq!(clean(t), t);
    }
}
