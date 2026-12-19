//! Base sintética determinística para a Fase 0.
//!
//! Mesma configuração (semente, contagens, `now`, fuso) gera exatamente os
//! mesmos dados. Todos os nomes, assuntos e textos são fictícios.

use mailflow_core::{Attendee, CoreError, InviteResponse};
use rusqlite::params;

use crate::{Store, db_err};

#[derive(Debug, Clone)]
pub struct SeedConfig {
    pub seed: u64,
    /// 1 a 3 contas.
    pub accounts: u32,
    /// Total de mensagens a gerar.
    pub messages: u32,
    /// Instante de referência (Unix, segundos). Mensagens ficam no passado dele.
    pub now: i64,
    /// Deslocamento do fuso local em minutos (ex.: -180 para UTC-3),
    /// usado para colocar reuniões em horário comercial local.
    pub tz_offset_min: i32,
}

impl Default for SeedConfig {
    fn default() -> Self {
        SeedConfig {
            seed: 20_261_218,
            accounts: 3,
            messages: 50_000,
            now: 1_797_600_000,
            tz_offset_min: -180,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeedReport {
    pub accounts: u32,
    pub conversations: u32,
    pub messages: u32,
    pub invites: u32,
}

/// Gerador SplitMix64: pequeno, rápido e estável entre plataformas.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: u64) -> u64 {
        if n == 0 { 0 } else { self.next() % n }
    }
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    fn chance(&mut self, p: f64) -> bool {
        self.unit() < p
    }
    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len() as u64) as usize]
    }
}

const ACCOUNTS: [(&str, &str, &str); 3] = [
    ("Trabalho", "voce@trabalho.exemplo", "#1E3A8A"),
    ("Pessoal", "voce@pessoal.exemplo", "#6B8500"),
    ("Projetos", "voce@projetos.exemplo", "#8A2E22"),
];

const NAMES: [&str; 30] = [
    "Ana Ribeiro",
    "Carlos Mota",
    "Juliana Prado",
    "Rafael Lima",
    "Beatriz Nunes",
    "Marina Costa",
    "Pedro Alves",
    "Lucas Ferreira",
    "Camila Rocha",
    "Gabriel Souza",
    "Fernanda Dias",
    "Thiago Martins",
    "Larissa Gomes",
    "Bruno Carvalho",
    "Patrícia Mendes",
    "Diego Barros",
    "Renata Lopes",
    "Felipe Araújo",
    "Aline Teixeira",
    "Rodrigo Pires",
    "Vanessa Moreira",
    "Eduardo Cunha",
    "Simone Batista",
    "André Freitas",
    "Letícia Ramos",
    "Marcelo Duarte",
    "Priscila Viana",
    "Gustavo Reis",
    "Tatiane Melo",
    "Fábio Correia",
];

const TOPICS: [&str; 20] = [
    "Proposta comercial",
    "Fechamento do mês",
    "Reunião de alinhamento",
    "Contrato de manutenção",
    "Orçamento",
    "Cronograma do projeto",
    "Relatório semanal",
    "Nota fiscal",
    "Treinamento da equipe",
    "Migração do servidor",
    "Revisão de requisitos",
    "Pedido de compra",
    "Viagem",
    "Renovação de licença",
    "Integração da API",
    "Suporte técnico",
    "Plano de marketing",
    "Recrutamento",
    "Auditoria interna",
    "Entrega do módulo",
];

const QUALIFIERS: [&str; 10] = [
    "2027",
    "de dezembro",
    "do cliente Norte",
    "da filial Sul",
    "versão 2",
    "pendências",
    "próximos passos",
    "ajustes finais",
    "dúvidas",
    "primeira etapa",
];

const SENTENCES: [&str; 20] = [
    "Segue em anexo o documento revisado.",
    "Podemos conversar amanhã às 10h?",
    "Revisei os valores e está tudo certo.",
    "Preciso da sua confirmação até sexta.",
    "Obrigado pelo retorno rápido.",
    "Encaminho abaixo as observações da equipe.",
    "A proposta foi aprovada pela diretoria.",
    "Ainda faltam dois itens para fechar.",
    "Consegue verificar o acesso ao sistema?",
    "Vou atualizar a planilha e te aviso.",
    "O prazo foi estendido para o fim do mês.",
    "Combinado, seguimos com essa versão.",
    "Tive um problema com o login, pode ajudar?",
    "O relatório está disponível na pasta compartilhada.",
    "Agendei a reunião para a próxima semana.",
    "Os testes passaram, podemos publicar.",
    "Envio a nota fiscal referente ao serviço.",
    "Gostaria de rever o cronograma com você.",
    "A integração está funcionando no ambiente de homologação.",
    "Precisamos alinhar o escopo antes de começar.",
];

const ATTACHMENTS: [(&str, u64); 8] = [
    ("Proposta_v2.pdf", 348_000),
    ("Planilha_custos.xlsx", 92_000),
    ("Contrato_assinado.pdf", 1_240_000),
    ("Relatorio_semanal.pdf", 530_000),
    ("Apresentacao.pptx", 4_800_000),
    ("Foto_evento.jpg", 2_100_000),
    ("Nota_fiscal.xml", 18_000),
    ("Cronograma.pdf", 210_000),
];

const LOCATIONS: [&str; 5] = [
    "Sala 3",
    "Videochamada",
    "Escritório do cliente",
    "Sala 1 e videochamada",
    "Telefone",
];

/// Dias, relativos a hoje, das reuniões sintéticas.
const INVITE_DAYS: [i64; 10] = [-6, -2, 0, 0, 1, 3, 4, 5, 8, 13];

/// Pastas fixas: (id, parent, nome, tipo).
pub(crate) const FOLDERS: [(i64, Option<i64>, &str, &str); 5] = [
    (1, None, "Projetos", "local"),
    (2, Some(1), "Aurora", "imap"),
    (3, None, "Clientes", "local"),
    (4, None, "Financeiro", "local"),
    (5, None, "Pessoal", "local"),
];

const DAY: i64 = 86_400;
pub const ME: &str = "Você";

struct GenMessage {
    sender: String,
    is_sent: bool,
    sent_at: i64,
    body: String,
    attachment: Option<(&'static str, u64)>,
}

fn preview(m: &GenMessage) -> String {
    let mut text: String = m.body.chars().take(120).collect();
    if m.is_sent {
        text = format!("{ME}: {text}");
    }
    text
}

/// Gera a base sintética. Exige banco vazio.
pub fn seed(store: &mut Store, cfg: &SeedConfig) -> Result<SeedReport, CoreError> {
    if !(1..=3).contains(&cfg.accounts) {
        return Err(CoreError::InvalidInput("accounts deve ser 1 a 3".into()));
    }
    if !store.is_empty()? {
        return Err(CoreError::InvalidInput("o banco já tem dados".into()));
    }
    let mut rng = Rng(cfg.seed);
    let tx = store.conn.transaction().map_err(db_err)?;
    let report;
    {
        for (k, v) in [
            ("synthetic", "1".to_string()),
            ("seed", cfg.seed.to_string()),
            ("seed_messages", cfg.messages.to_string()),
        ] {
            tx.execute(
                "INSERT INTO meta(key, value) VALUES (?1, ?2)",
                params![k, v],
            )
            .map_err(db_err)?;
        }
        for (i, (name, address, color)) in ACCOUNTS.iter().take(cfg.accounts as usize).enumerate() {
            tx.execute(
                "INSERT INTO accounts(id, name, address, color) VALUES (?1, ?2, ?3, ?4)",
                params![i as i64 + 1, name, address, color],
            )
            .map_err(db_err)?;
        }
        for (pos, (id, parent, name, kind)) in FOLDERS.iter().enumerate() {
            tx.execute(
                "INSERT INTO folders(id, parent_id, name, kind, position) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![id, parent, name, kind, pos as i64],
            )
            .map_err(db_err)?;
        }

        let mut ins_conv = tx
            .prepare(
                "INSERT INTO conversations(id, account_id, title, participants, last_at, last_preview,
                     unread, pinned, follow_up, has_attachment, folder_id, msg_count)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            )
            .map_err(db_err)?;
        let mut ins_msg = tx
            .prepare(
                "INSERT INTO messages(conversation_id, account_id, sender, is_sent, sent_at, body_text,
                     attachment_name, attachment_size)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            )
            .map_err(db_err)?;
        let mut ins_fts = tx
            .prepare("INSERT INTO messages_fts(rowid, title, sender, recipients, files, body) VALUES (?1, ?2, ?3, '', '', ?4)")
            .map_err(db_err)?;

        let mut remaining = cfg.messages;
        let mut conv_id: i64 = 0;
        while remaining > 0 {
            conv_id += 1;
            let first = conv_id == 1 && remaining >= 1_000;
            let count = if first {
                500
            } else {
                let roll = rng.below(100);
                let n = if roll < 60 {
                    1 + rng.below(4)
                } else if roll < 90 {
                    5 + rng.below(11)
                } else {
                    16 + rng.below(45)
                };
                (n as u32).min(remaining)
            };
            remaining -= count;

            let account_id = if first {
                1
            } else {
                1 + rng.below(cfg.accounts as u64) as i64
            };
            let mut people: Vec<&str> = Vec::new();
            for _ in 0..(1 + rng.below(3)) {
                let n = *rng.pick(&NAMES);
                if !people.contains(&n) {
                    people.push(n);
                }
            }
            let title = if first {
                "Projeto Aurora".to_string()
            } else if rng.chance(0.3) {
                rng.pick(&TOPICS).to_string()
            } else {
                format!("{} {}", rng.pick(&TOPICS), rng.pick(&QUALIFIERS))
            };
            let folder_id: Option<i64> = if first {
                Some(2)
            } else if rng.chance(0.35) {
                Some(1 + rng.below(FOLDERS.len() as u64) as i64)
            } else {
                None
            };
            let age = if first {
                600
            } else {
                (rng.unit().powi(3) * 730.0 * DAY as f64) as i64 + rng.below(3_600) as i64
            };
            let last_at = cfg.now - age;

            let mut times = Vec::with_capacity(count as usize);
            let mut t = last_at;
            for _ in 0..count {
                times.push(t);
                t -= 600 + rng.below(3 * DAY as u64) as i64;
            }
            times.reverse();

            let msgs: Vec<GenMessage> = times
                .into_iter()
                .map(|sent_at| {
                    let is_sent = rng.chance(0.35);
                    let sender = if is_sent {
                        ME.to_string()
                    } else {
                        rng.pick(&people).to_string()
                    };
                    let n = 1 + rng.below(4) as usize;
                    let body = (0..n)
                        .map(|_| *rng.pick(&SENTENCES))
                        .collect::<Vec<_>>()
                        .join(" ");
                    let attachment = if rng.chance(0.08) {
                        Some(*rng.pick(&ATTACHMENTS))
                    } else {
                        None
                    };
                    GenMessage {
                        sender,
                        is_sent,
                        sent_at,
                        body,
                        attachment,
                    }
                })
                .collect();

            let last = msgs.last().expect("count >= 1");
            let unread: u32 = if first {
                2
            } else if !last.is_sent && age < 3 * DAY && rng.chance(0.6) {
                (1 + rng.below(3) as u32).min(count)
            } else {
                0
            };
            let pinned = first || rng.chance(0.01);
            let follow_up = rng.chance(0.02);
            let has_attachment = msgs.iter().any(|m| m.attachment.is_some());
            let participants = people.join(", ");

            ins_conv
                .execute(params![
                    conv_id,
                    account_id,
                    title,
                    participants,
                    last_at,
                    preview(last),
                    unread,
                    pinned,
                    follow_up,
                    has_attachment,
                    folder_id,
                    count
                ])
                .map_err(db_err)?;
            for m in &msgs {
                ins_msg
                    .execute(params![
                        conv_id,
                        account_id,
                        m.sender,
                        m.is_sent,
                        m.sent_at,
                        m.body,
                        m.attachment.map(|a| a.0),
                        m.attachment.map(|a| a.1 as i64)
                    ])
                    .map_err(db_err)?;
                let rowid = tx.last_insert_rowid();
                ins_fts
                    .execute(params![rowid, title, m.sender, m.body])
                    .map_err(db_err)?;
            }
        }

        let invites = seed_invites(&tx, &mut rng, cfg)?;
        report = SeedReport {
            accounts: cfg.accounts,
            conversations: conv_id as u32,
            messages: cfg.messages,
            invites,
        };
    }
    tx.commit().map_err(db_err)?;
    Ok(report)
}

fn seed_invites(
    tx: &rusqlite::Transaction<'_>,
    rng: &mut Rng,
    cfg: &SeedConfig,
) -> Result<u32, CoreError> {
    // Conversas recentes cuja última mensagem foi recebida: o convite vira essa mensagem.
    let mut stmt = tx
        .prepare(
            "SELECT c.id, c.title, m.id, m.sender
               FROM conversations c
               JOIN messages m ON m.id = (SELECT id FROM messages WHERE conversation_id = c.id
                                           ORDER BY sent_at DESC, id DESC LIMIT 1)
              WHERE m.is_sent = 0 AND c.last_at >= ?1
              ORDER BY c.id
              LIMIT ?2",
        )
        .map_err(db_err)?;
    let rows: Vec<(i64, String, i64, String)> = stmt
        .query_map(params![cfg.now - 60 * DAY, INVITE_DAYS.len() as i64], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })
        .map_err(db_err)?
        .collect::<Result<_, _>>()
        .map_err(db_err)?;

    let offset = cfg.tz_offset_min as i64 * 60;
    let local_now = cfg.now + offset;
    let local_midnight = local_now - local_now.rem_euclid(DAY);
    let responses = [
        Some(InviteResponse::Accepted),
        Some(InviteResponse::Accepted),
        Some(InviteResponse::Tentative),
        Some(InviteResponse::Declined),
        None,
    ];

    for (i, (conv_id, title, msg_id, organizer)) in rows.iter().enumerate() {
        let day = INVITE_DAYS[i];
        let hour = 9 + rng.below(8) as i64;
        let minutes = [30, 45, 60][rng.below(3) as usize];
        let starts_at = local_midnight + day * DAY + hour * 3_600 - offset;
        let ends_at = starts_at + minutes * 60;
        let mut attendees: Vec<Attendee> = Vec::new();
        for _ in 0..(2 + rng.below(3)) {
            let name = rng.pick(&NAMES).to_string();
            if name != *organizer && !attendees.iter().any(|a| a.name == name) {
                attendees.push(Attendee {
                    name,
                    response: *rng.pick(&responses),
                });
            }
        }
        let my_response = if starts_at < cfg.now {
            Some(InviteResponse::Accepted)
        } else if rng.chance(0.5) {
            None
        } else {
            *rng.pick(&responses)
        };
        let invite_title = format!("Reunião: {title}");
        tx.execute(
            "INSERT INTO invites(conversation_id, message_id, title, starts_at, ends_at, location,
                 organizer, attendees_json, my_response)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                conv_id,
                msg_id,
                invite_title,
                starts_at,
                ends_at,
                *rng.pick(&LOCATIONS),
                organizer,
                serde_json::to_string(&attendees).expect("attendees serializam"),
                my_response.map(|r| r.as_str())
            ],
        )
        .map_err(db_err)?;
        tx.execute(
            "UPDATE messages SET attachment_name = 'convite.ics', attachment_size = ?2 WHERE id = ?1",
            params![msg_id, 1_200 + rng.below(800) as i64],
        )
        .map_err(db_err)?;
        tx.execute(
            "UPDATE conversations SET has_attachment = 1 WHERE id = ?1",
            [conv_id],
        )
        .map_err(db_err)?;
    }
    Ok(rows.len() as u32)
}
