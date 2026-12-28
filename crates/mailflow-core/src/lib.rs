//! Contratos compartilhados entre o core, o armazenamento e a camada de UI.
//!
//! Nada aqui depende de Tauri, de banco ou de rede: os tipos são DTOs
//! serializáveis e pequenos, pensados para atravessar o IPC sem carregar
//! corpos completos de e-mail nem anexos.

use serde::{Deserialize, Serialize};

pub mod account;
pub mod lang;

pub use lang::Lang;

/// Maior página aceita em listagens (conversas, mensagens).
pub const MAX_PAGE: u32 = 100;
/// Conversas numa ação em lote ("Selecionar todas").
pub const MAX_BULK: usize = 5000;
/// Maior página aceita na busca.
pub const MAX_SEARCH_PAGE: u32 = 50;
/// Tamanho máximo do texto de busca, em caracteres.
pub const MAX_SEARCH_LEN: usize = 200;
/// Tamanho máximo do nome de uma pasta, em caracteres.
pub const MAX_FOLDER_NAME: usize = 80;
/// Maior intervalo aceito numa consulta de agenda, em segundos (120 dias).
pub const MAX_AGENDA_RANGE_SECS: i64 = 120 * 86_400;

/// Erro estável exposto à UI: código fixo + mensagem sem conteúdo sensível.
#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    #[error("entrada inválida: {0}")]
    InvalidInput(String),
    #[error("item não encontrado")]
    NotFound,
    #[error("falha no armazenamento local")]
    Storage(String),
}

impl CoreError {
    pub fn code(&self) -> &'static str {
        match self {
            CoreError::InvalidInput(_) => "invalid_input",
            CoreError::NotFound => "not_found",
            CoreError::Storage(_) => "storage",
        }
    }
}

/// Ação do usuário sobre uma conversa no servidor (ADR 0019).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConversationAction {
    Read,
    Unread,
    Archive,
    Trash,
    Restore,
    /// Estrela na mensagem mais nova; `Unstar` tira de todas.
    Star,
    Unstar,
    /// Para uma pasta ou marcador do servidor escolhido pelo usuário.
    Move,
}

/// Página de resultados com cursor opaco para a próxima página.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub next_cursor: Option<String>,
}

/// Cursor de paginação por chave (keyset): (timestamp, id) do último item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cursor {
    pub ts: i64,
    pub id: i64,
}

impl Cursor {
    const PREFIX: &'static str = "c1.";

    pub fn encode(&self) -> String {
        format!("{}{}.{}", Self::PREFIX, self.ts, self.id)
    }

    pub fn decode(raw: &str) -> Result<Self, CoreError> {
        let bad = || CoreError::InvalidInput("cursor".into());
        if raw.len() > 48 {
            return Err(bad());
        }
        let rest = raw.strip_prefix(Self::PREFIX).ok_or_else(bad)?;
        let (ts, id) = rest.split_once('.').ok_or_else(bad)?;
        Ok(Cursor {
            ts: ts.parse().map_err(|_| bad())?,
            id: id.parse().map_err(|_| bad())?,
        })
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ConversationFilter {
    #[default]
    All,
    Unread,
    Pinned,
    FollowUp,
    Attachment,
    /// Tiradas da lista com "Arquivar"; nos outros filtros não aparecem.
    Archived,
    /// Alguma mensagem com estrela no servidor.
    Starred,
}

impl ConversationFilter {
    pub fn as_str(self) -> &'static str {
        match self {
            ConversationFilter::All => "all",
            ConversationFilter::Unread => "unread",
            ConversationFilter::Pinned => "pinned",
            ConversationFilter::FollowUp => "follow_up",
            ConversationFilter::Attachment => "attachment",
            ConversationFilter::Archived => "archived",
            ConversationFilter::Starred => "starred",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        [
            ConversationFilter::All,
            ConversationFilter::Unread,
            ConversationFilter::Pinned,
            ConversationFilter::FollowUp,
            ConversationFilter::Attachment,
            ConversationFilter::Archived,
            ConversationFilter::Starred,
        ]
        .into_iter()
        .find(|f| f.as_str() == s)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ConversationQuery {
    pub cursor: Option<String>,
    #[serde(default)]
    pub filter: ConversationFilter,
    pub folder_id: Option<i64>,
    pub account_id: Option<i64>,
    /// Pasta/marcador do servidor (`mailboxes.id`). Sem ela, conversas só de
    /// Spam/Lixeira ficam de fora.
    #[serde(default)]
    pub mailbox_id: Option<i64>,
    pub limit: u32,
}

/// Mudanças numa conversa; campo ausente fica como está.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ConversationPatch {
    #[serde(default)]
    pub pinned: Option<bool>,
    #[serde(default)]
    pub follow_up: Option<bool>,
    /// `Some(None)` tira da pasta.
    #[serde(default, deserialize_with = "some_option")]
    pub folder_id: Option<Option<i64>>,
}

/// Distingue `null` (tirar) de ausente (não mexer).
fn some_option<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Option<i64>>, D::Error> {
    Option::<i64>::deserialize(d).map(Some)
}

/// Pasta ou marcador do servidor, para os filtros da lista (Fase 3).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ServerFolder {
    pub id: i64,
    /// Conta da interface (`accounts.id`).
    pub account_id: i64,
    /// Nome para exibir (pastas de sistema em português; marcadores decodificados).
    pub label: String,
    pub role: Option<String>,
    pub conversations: u32,
    pub unread: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Account {
    pub id: i64,
    pub name: String,
    pub address: String,
    pub color: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ConversationSummary {
    pub id: i64,
    pub account_id: i64,
    pub title: String,
    pub participants: String,
    pub last_preview: String,
    pub last_at: i64,
    pub unread: u32,
    pub pinned: bool,
    pub follow_up: bool,
    pub has_attachment: bool,
    pub folder_id: Option<i64>,
    pub msg_count: u32,
    #[serde(default)]
    pub starred: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Attachment {
    pub name: String,
    pub size: u64,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum InviteResponse {
    Accepted,
    Tentative,
    Declined,
}

impl InviteResponse {
    pub fn as_str(&self) -> &'static str {
        match self {
            InviteResponse::Accepted => "accepted",
            InviteResponse::Tentative => "tentative",
            InviteResponse::Declined => "declined",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "accepted" => Some(InviteResponse::Accepted),
            "tentative" => Some(InviteResponse::Tentative),
            "declined" => Some(InviteResponse::Declined),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Attendee {
    pub name: String,
    pub response: Option<InviteResponse>,
}

/// Convite de reunião recebido por e-mail (ADR 0004).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Invite {
    pub id: i64,
    pub conversation_id: i64,
    pub message_id: i64,
    pub title: String,
    pub starts_at: i64,
    pub ends_at: i64,
    pub location: String,
    pub organizer: String,
    pub attendees: Vec<Attendee>,
    pub my_response: Option<InviteResponse>,
    /// Falso: há uma versão mais nova deste convite em outra mensagem.
    pub is_current: bool,
    pub cancelled: bool,
    pub all_day: bool,
    /// Texto da regra de repetição; as datas são as da próxima ocorrência.
    pub recurrence: Option<String>,
    /// O convite não definiu o fuso: o horário supõe o deste computador.
    pub zone_assumed: bool,
    /// Para onde vai a resposta; `None` se não há o que responder.
    pub reply_to: Option<String>,
    /// Dados de demonstração: nada é enviado.
    pub synthetic: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MessageItem {
    pub id: i64,
    pub conversation_id: i64,
    pub account_id: i64,
    pub sender: String,
    pub is_sent: bool,
    pub sent_at: i64,
    pub body: String,
    /// O corpo exibido é só o texto conversacional (sem histórico citado nem
    /// assinatura); o texto completo pode ser pedido à parte.
    #[serde(default)]
    pub trimmed: bool,
    /// Há `.eml` guardado: a conversa oferece "Ver original".
    #[serde(default)]
    pub has_original: bool,
    /// E-mail montado (aviso, boletim, oferta): o domínio de quem enviou. A
    /// conversa o mostra como foi desenhado, no visualizador isolado.
    #[serde(default)]
    pub designed: Option<String>,
    /// Na ordem do `.eml`; a posição identifica o anexo ao salvar.
    pub attachments: Vec<Attachment>,
    pub invite: Option<Invite>,
    /// A mensagem é a resposta de alguém a um convite.
    #[serde(default)]
    pub invite_reply: Option<Attendee>,
    /// A mensagem propõe outro horário para uma reunião.
    #[serde(default)]
    pub invite_counter: Option<InviteCounter>,
}

/// Contraproposta de horário (iTIP COUNTER). Só mostrada: quem organiza
/// decide no próprio calendário.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct InviteCounter {
    pub name: String,
    pub starts_at: i64,
    pub all_day: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FolderKind {
    Local,
    Imap,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Folder {
    pub id: i64,
    pub parent_id: Option<i64>,
    pub name: String,
    pub kind: FolderKind,
    pub conversation_count: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SearchQuery {
    pub text: String,
    #[serde(default)]
    pub cursor: Option<String>,
    #[serde(default)]
    pub account_id: Option<i64>,
    #[serde(default)]
    pub folder_id: Option<i64>,
    #[serde(default)]
    pub mailbox_id: Option<i64>,
    /// Só mensagens de conversas que passam neste filtro.
    #[serde(default)]
    pub filter: ConversationFilter,
    /// Minutos a leste de UTC, para `antes:`/`depois:` valerem no dia local.
    #[serde(default)]
    pub tz_offset_min: i32,
    pub limit: u32,
}

/// Pedaço de texto; `hit` = termo encontrado. A interface marca sem HTML.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TextPart {
    pub text: String,
    pub hit: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SearchHit {
    pub message_id: i64,
    pub conversation_id: i64,
    pub title: String,
    pub sender: String,
    pub sent_at: i64,
    pub snippet: Vec<TextPart>,
    /// A prévia não mostra o termo: o trecho deve vir do `.eml`.
    #[serde(skip)]
    pub needs_text: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct SearchPage {
    pub items: Vec<SearchHit>,
    pub next_cursor: Option<String>,
    /// Mensagens ainda fora do índice (resultado pode estar incompleto).
    pub pending: u32,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

/// Cores da interface; valem no claro e no escuro.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Palette {
    #[default]
    Cobalt,
    Graphite,
    Pine,
}

/// Idioma da interface escolhido em Configurações (ADR 0029).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    #[default]
    System,
    Pt,
    En,
    Es,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Density {
    Compact,
    #[default]
    Normal,
    Comfortable,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct Settings {
    pub theme: Theme,
    #[serde(default)]
    pub palette: Palette,
    #[serde(default)]
    pub language: Language,
    /// Idioma em uso, informado pela interface (que conhece o do sistema).
    #[serde(default)]
    pub lang: Lang,
    pub density: Density,
    pub rail_collapsed: bool,
    pub context_open: bool,
    /// Largura da lista de conversas em pixels; 0 = padrão.
    #[serde(default)]
    pub list_width: u32,
    /// O que a lista mostra. Guardado para reabrir como estava.
    #[serde(default)]
    pub list: ListView,
    /// Procurar versão nova no GitHub uma vez por dia (ADR 0028).
    #[serde(default)]
    pub check_updates: bool,
}

/// Filtro, conta, pasta e pasta do servidor escolhidos na lista de conversas.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(default)]
pub struct ListView {
    pub filter: ConversationFilter,
    pub account_id: Option<i64>,
    pub folder_id: Option<i64>,
    pub mailbox_id: Option<i64>,
}

/// Conversas em cada filtro, dentro da conta e da pasta escolhidas.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct FilterCounts {
    pub unread: u32,
    pub pinned: u32,
    pub follow_up: u32,
    pub attachment: u32,
    pub archived: u32,
    pub starred: u32,
}

/// Limites da largura da lista escolhida pelo usuário.
pub const LIST_WIDTH_RANGE: std::ops::RangeInclusive<u32> = 260..=720;

/// Lista encolhida: só iniciais, horário e não lidas. Entre ela e o mínimo
/// de `LIST_WIDTH_RANGE` não há largura útil; o valor encaixa num dos dois.
pub const LIST_WIDTH_COMPACT: u32 = 84;

/// Descrição do conjunto de dados carregado. Na Fase 0 sempre sintético.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DatasetInfo {
    pub synthetic: bool,
    pub seed: Option<u64>,
    pub accounts: u32,
    pub conversations: u32,
    pub messages: u32,
    pub invites: u32,
    pub db_bytes: u64,
}

/// Valida e normaliza o nome de uma pasta criada pelo usuário.
pub fn validate_folder_name(raw: &str) -> Result<String, CoreError> {
    let name = raw.trim();
    if name.is_empty() {
        return Err(CoreError::InvalidInput("nome da pasta vazio".into()));
    }
    if name.chars().count() > MAX_FOLDER_NAME {
        return Err(CoreError::InvalidInput("nome da pasta muito longo".into()));
    }
    if name.chars().any(char::is_control) {
        return Err(CoreError::InvalidInput(
            "nome da pasta com caractere inválido".into(),
        ));
    }
    Ok(name.to_string())
}

/// Limita o tamanho pedido de página ao intervalo aceito.
pub fn clamp_limit(limit: u32, max: u32) -> u32 {
    limit.clamp(1, max)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_roundtrip() {
        let c = Cursor {
            ts: 1_797_600_000,
            id: 42,
        };
        assert_eq!(Cursor::decode(&c.encode()).unwrap(), c);
    }

    #[test]
    fn cursor_rejects_garbage() {
        for raw in [
            "",
            "c1.",
            "c1.x.1",
            "c2.1.1",
            "c1.1",
            "c1.1.2.3",
            &"9".repeat(60),
        ] {
            assert!(Cursor::decode(raw).is_err(), "{raw}");
        }
    }

    #[test]
    fn folder_name_rules() {
        assert_eq!(validate_folder_name("  Clientes ").unwrap(), "Clientes");
        assert!(validate_folder_name("   ").is_err());
        assert!(validate_folder_name(&"a".repeat(81)).is_err());
        assert!(validate_folder_name("a\u{0007}b").is_err());
        assert!(validate_folder_name(&"ç".repeat(80)).is_ok());
    }

    #[test]
    fn enums_serialize_snake_case() {
        let s = serde_json::to_string(&ConversationFilter::FollowUp).unwrap();
        assert_eq!(s, "\"follow_up\"");
        let r: InviteResponse = serde_json::from_str("\"tentative\"").unwrap();
        assert_eq!(r, InviteResponse::Tentative);
    }

    #[test]
    fn patch_tells_null_from_absent() {
        let p: ConversationPatch = serde_json::from_str(r#"{"pinned":true}"#).unwrap();
        assert_eq!(
            (p.pinned, p.follow_up, p.folder_id),
            (Some(true), None, None)
        );
        let p: ConversationPatch = serde_json::from_str(r#"{"folder_id":null}"#).unwrap();
        assert_eq!(p.folder_id, Some(None));
        let p: ConversationPatch = serde_json::from_str(r#"{"folder_id":4}"#).unwrap();
        assert_eq!(p.folder_id, Some(Some(4)));
    }

    #[test]
    fn limits_are_clamped() {
        assert_eq!(clamp_limit(0, MAX_PAGE), 1);
        assert_eq!(clamp_limit(5000, MAX_PAGE), MAX_PAGE);
    }
}
