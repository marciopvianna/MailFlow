//! Leitura de MBOX em fluxo: uma mensagem por vez na memória.
//!
//! Cada mensagem começa numa linha `From …` depois de linha vazia (ou no
//! início). Como o corpo também pode ter uma linha assim, a seguinte precisa
//! ser um cabeçalho. `>From ` perde um `>` (mboxrd, e o que o Thunderbird
//! grava). Fora isso os bytes são os do arquivo.

use std::io::{self, BufRead, Read};

/// Linha lida em pedaços: um arquivo sem quebras não ocupa a memória toda.
const CHUNK: u64 = 64 * 1024;

pub enum Item<'a> {
    Message(&'a [u8]),
    TooBig,
}

/// `From `, `From -` ou `From alguém … 10:20:30 …`.
pub fn is_from_line(line: &[u8]) -> bool {
    let Some(rest) = line.strip_prefix(b"From") else {
        return false;
    };
    if !rest.first().is_some_and(u8::is_ascii_whitespace) {
        return false;
    }
    let rest = rest.trim_ascii();
    rest.is_empty()
        || rest == b"-"
        || rest
            .windows(5)
            .any(|w| w[2] == b':' && [w[0], w[1], w[3], w[4]].iter().all(u8::is_ascii_digit))
}

/// `Nome: valor`.
pub fn is_header(line: &[u8]) -> bool {
    line.iter()
        .position(|b| !(33..=126).contains(b) || *b == b':')
        .is_some_and(|i| i > 0 && line[i] == b':')
}

fn is_blank(line: &[u8]) -> bool {
    line == b"\n" || line == b"\r\n"
}

fn unescape(line: &[u8]) -> &[u8] {
    let n = line.iter().take_while(|b| **b == b'>').count();
    if n > 0 && line[n..].starts_with(b"From ") {
        &line[1..]
    } else {
        line
    }
}

/// Mensagem em montagem; a que passa do limite é descartada e contada.
#[derive(Default)]
struct Current {
    bytes: Vec<u8>,
    too_big: bool,
}

impl Current {
    fn push(&mut self, max: u64, b: &[u8]) {
        if self.too_big || (self.bytes.len() + b.len()) as u64 > max {
            self.too_big = true;
            self.bytes = Vec::new();
        } else {
            self.bytes.extend_from_slice(b);
        }
    }

    fn finish(&mut self, f: &mut impl FnMut(Item<'_>, u64) -> bool, pos: u64) -> bool {
        if std::mem::take(&mut self.too_big) {
            return f(Item::TooBig, pos);
        }
        // A linha vazia antes do próximo separador não é da mensagem.
        let b = &self.bytes;
        let end = if b.ends_with(b"\n\r\n") {
            b.len() - 2
        } else if b.ends_with(b"\n\n") {
            b.len() - 1
        } else {
            b.len()
        };
        let go = end == 0 || f(Item::Message(&b[..end]), pos);
        self.bytes.clear();
        go
    }
}

/// Chama `f` com cada mensagem e a posição no arquivo; `false` interrompe.
pub fn read(
    mut r: impl BufRead,
    max: u64,
    mut f: impl FnMut(Item<'_>, u64) -> bool,
) -> io::Result<()> {
    let mut msg = Current::default();
    let mut line: Vec<u8> = Vec::new();
    // Linha "From " à espera da próxima, que diz se é separador ou texto.
    let mut held: Option<Vec<u8>> = None;
    let mut inside = false;
    let (mut at_start, mut after_blank) = (true, true);
    let mut pos = 0u64;
    loop {
        line.clear();
        let n = r.by_ref().take(CHUNK).read_until(b'\n', &mut line)? as u64;
        if n == 0 {
            break;
        }
        let begins = at_start;
        at_start = line.ends_with(b"\n");
        if let Some(h) = held.take() {
            if is_header(&line) {
                if inside && !msg.finish(&mut f, pos) {
                    return Ok(());
                }
                inside = true;
            } else if inside {
                msg.push(max, &h);
            }
        }
        pos += n;
        if begins && after_blank && is_from_line(&line) {
            held = Some(line.clone());
            after_blank = false;
            continue;
        }
        after_blank = begins && is_blank(&line);
        if inside {
            msg.push(max, if begins { unescape(&line) } else { &line });
        }
    }
    if inside {
        if let Some(h) = held {
            msg.push(max, &h);
        }
        msg.finish(&mut f, pos);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(raw: &[u8], max: u64) -> Vec<Option<String>> {
        let mut out = Vec::new();
        // Buffer mínimo: as decisões não podem depender de onde ele corta.
        let r = io::BufReader::with_capacity(3, raw);
        read(r, max, |i, _| {
            out.push(match i {
                Item::Message(m) => Some(String::from_utf8_lossy(m).into_owned()),
                Item::TooBig => None,
            });
            true
        })
        .unwrap();
        out
    }

    #[test]
    fn splits_only_at_real_separators() {
        let raw = b"From - Tue Oct 10 10:00:00 2023\r\nSubject: a\r\n\r\num\r\n\r\nFrom onde estou 10:20 nada\r\nse perde\r\n>From aqui\r\n>>From ali\r\n\r\nFrom \r\nSubject: b\r\n\r\ndois\r\n";
        let first = "Subject: a\r\n\r\num\r\n\r\nFrom onde estou 10:20 nada\r\nse perde\r\nFrom aqui\r\n>From ali\r\n";
        assert_eq!(
            all(raw, 9_999),
            [first, "Subject: b\r\n\r\ndois\r\n"].map(|s| Some(s.to_string()))
        );
    }

    #[test]
    fn message_without_body_and_garbage_before_the_first() {
        assert_eq!(
            all(
                b"lixo\n\nFrom x 10:00\nA: 1\n\n\nFrom y 11:00\nB: 2\n\n",
                99
            ),
            ["A: 1\n\n", "B: 2\n"].map(|s| Some(s.to_string()))
        );
        assert!(all(b"", 99).is_empty());
        assert!(all(b"nada disso", 99).is_empty());
    }

    #[test]
    fn big_message_is_reported_and_the_next_survives() {
        let mut raw = b"From x 10:00\nA: 1\n\n".to_vec();
        raw.extend(vec![b'x'; 200_000]);
        raw.extend(b"\n\nFrom y 11:00\nB: 2\n\nok\n");
        assert_eq!(all(&raw, 1_000), vec![None, Some("B: 2\n\nok\n".into())]);
    }
}
