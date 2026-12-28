// Contratos IPC tipados. Espelham os DTOs de crates/mailflow-core.
import { known, t, type Lang, type Language } from './i18n.svelte';
import { invoke } from '@tauri-apps/api/core';

export interface Page<T> {
  items: T[];
  next_cursor: string | null;
}

export type ConversationFilter = 'all' | 'unread' | 'pinned' | 'follow_up' | 'attachment' | 'archived' | 'starred';
export type InviteResponse = 'accepted' | 'tentative' | 'declined';
export type Theme = 'system' | 'light' | 'dark';
export type Palette = 'cobalt' | 'graphite' | 'pine';
export type Density = 'compact' | 'normal' | 'comfortable';

export interface Account {
  id: number;
  name: string;
  address: string;
  color: string;
}

export interface ConversationSummary {
  id: number;
  account_id: number;
  title: string;
  participants: string;
  last_preview: string;
  last_at: number;
  unread: number;
  pinned: boolean;
  follow_up: boolean;
  has_attachment: boolean;
  folder_id: number | null;
  msg_count: number;
  /** Alguma mensagem com estrela no servidor. */
  starred: boolean;
}

export interface Attendee {
  name: string;
  response: InviteResponse | null;
}

export interface Invite {
  id: number;
  conversation_id: number;
  message_id: number;
  title: string;
  starts_at: number;
  ends_at: number;
  location: string;
  organizer: string;
  attendees: Attendee[];
  my_response: InviteResponse | null;
  /** Falso: outra mensagem traz uma versão mais nova deste convite. */
  is_current: boolean;
  cancelled: boolean;
  all_day: boolean;
  /** Regra de repetição em texto; as datas são as da próxima ocorrência. */
  recurrence: string | null;
  /** O convite não definiu o fuso: o horário supõe o deste computador. */
  zone_assumed: boolean;
  /** Para onde vai a resposta; nulo se não há o que responder. */
  reply_to: string | null;
  /** Dados de demonstração: nada é enviado. */
  synthetic: boolean;
}

/** Resultado de responder a um convite; `state` nulo = convite sintético. */
export interface InviteAnswer {
  invite: Invite;
  state: 'queued' | 'sending' | 'accepted' | 'uncertain' | null;
}

export interface MessageItem {
  id: number;
  conversation_id: number;
  account_id: number;
  sender: string;
  is_sent: boolean;
  sent_at: number;
  body: string;
  /** O corpo é só o texto conversacional; o completo vem de messageFullText. */
  trimmed: boolean;
  has_original: boolean;
  /** E-mail montado (aviso, boletim, oferta): domínio de quem enviou. */
  designed: string | null;
  /** Na ordem do e-mail; a posição identifica o anexo ao salvar. */
  attachments: { name: string; size: number }[];
  invite: Invite | null;
  /** A mensagem é a resposta de alguém a um convite. */
  invite_reply: Attendee | null;
  /** A mensagem propõe outro horário para uma reunião. */
  invite_counter: { name: string; starts_at: number; all_day: boolean } | null;
}

export interface Folder {
  id: number;
  parent_id: number | null;
  name: string;
  kind: 'local' | 'imap';
  conversation_count: number;
}

export interface SearchHit {
  message_id: number;
  conversation_id: number;
  title: string;
  sender: string;
  sent_at: number;
  snippet: TextPart[];
}
/** Pedaço do trecho; `hit` = termo encontrado (marcado sem HTML). */
export interface TextPart {
  text: string;
  hit: boolean;
}
export interface SearchPage extends Page<SearchHit> {
  /** Mensagens ainda fora do índice de busca. */
  pending: number;
}

export interface Settings {
  theme: Theme;
  palette: Palette;
  language: Language;
  /** Idioma em uso (o do sistema, em "Igual ao sistema"); o backend o usa no que nasce fora da janela. */
  lang: Lang;
  density: Density;
  rail_collapsed: boolean;
  context_open: boolean;
  /** Largura da lista em pixels; 0 = padrão. */
  list_width: number;
  list: ListView;
  /** Procurar versão nova uma vez por dia. */
  check_updates: boolean;
}

/** O que a lista mostra; guardado para reabrir como estava. */
export interface ListView {
  filter: ConversationFilter;
  account_id: number | null;
  folder_id: number | null;
  mailbox_id: number | null;
}
export const ALL_CONVERSATIONS: ListView = { filter: 'all', account_id: null, folder_id: null, mailbox_id: null };

export interface DatasetInfo {
  synthetic: boolean;
  seed: number | null;
  accounts: number;
  conversations: number;
  messages: number;
  invites: number;
  db_bytes: number;
}

export interface CmdError {
  code: string;
  message: string;
}

export function errorMessage(e: unknown): string {
  if (e && typeof e === 'object' && 'message' in e) return known(String((e as CmdError).message));
  return t('Algo deu errado. Tente de novo.');
}

export const datasetEnsure = (tzOffsetMin: number) => invoke<DatasetInfo>('dataset_ensure', { tzOffsetMin });
export const accountsList = () => invoke<Account[]>('accounts_list');
export const conversationsList = (query: {
  cursor: string | null;
  filter: ConversationFilter;
  folder_id: number | null;
  account_id: number | null;
  mailbox_id?: number | null;
  limit: number;
}) => invoke<Page<ConversationSummary>>('conversations_list', { query });
export type FilterCounts = Record<Exclude<ConversationFilter, 'all'>, number>;
export const filterCounts = (view: ListView) => invoke<FilterCounts>('filter_counts', { query: { ...view, limit: 1 } });
/** Pasta ou marcador do servidor (filtro da lista; não é pasta da barra lateral). */
export interface ServerFolder {
  id: number;
  account_id: number;
  label: string;
  role: string | null;
  conversations: number;
  unread: number;
}
export const serverFolders = () => invoke<ServerFolder[]>('server_folders');
export const conversationFolders = (id: number) => invoke<ServerFolder[]>('conversation_folders', { id });
/** Dados lidos da assinatura; `other` é o que não foi reconhecido. */
export interface PersonSignature {
  message_id: number;
  sent_at: number;
  role: string | null;
  company: string | null;
  phones: string[];
  emails: string[];
  sites: string[];
  other: string[];
}
export interface Person {
  name: string;
  address: string;
  signature: PersonSignature | null;
}
/** Quem escreveu na conversa, do mais recente ao mais antigo. */
export const conversationPeople = (id: number) => invoke<Person[]>('conversation_people', { id });
/** A assinatura como foi enviada, para o visualizador isolado. */
export const senderSignatureView = (id: number, images: boolean) =>
  invoke<{ src: string; remote_blocked: number }>('sender_signature_view', { id, images });
export const conversationGet = (id: number) => invoke<ConversationSummary>('conversation_get', { id });
export interface ConversationPatch {
  pinned?: boolean;
  follow_up?: boolean;
  /** Nulo tira da pasta. */
  folder_id?: number | null;
}
export const conversationUpdate = (id: number, patch: ConversationPatch) =>
  invoke<ConversationSummary>('conversation_update', { id, patch });
/** Ações no servidor (ADR 0019): entram numa fila; mover espera `wait` segundos. */
export type ConversationAction = 'read' | 'unread' | 'archive' | 'trash' | 'restore' | 'star' | 'unstar' | 'move';
export interface QueuedAction {
  /** Nulo: só a lista daqui mudou. */
  batch: number | null;
  account_id: string | null;
  messages: number;
  wait: number;
}
export interface ActionsDone {
  account_id: string;
  error: string | null;
  report: { done: number; moved: number; failed: number };
}
/** `mailboxId`: pasta do servidor de destino, só em `move`. */
export const conversationAction = (id: number, action: ConversationAction, mailboxId: number | null = null) =>
  invoke<QueuedAction>('conversation_action', { id, action, mailboxId });
export interface FolderChoice {
  id: number;
  label: string;
}
/** Limite de conversas numa ação em lote, igual ao do backend. */
export const MAX_BULK = 5000;
/** Todas as conversas da lista em uso, não só as já carregadas. */
export const conversationIds = (view: ListView) => invoke<number[]>('conversation_ids', { query: { ...view, limit: 1 } });
export interface QueuedMany {
  batches: number[];
  archived: number[];
  accounts: string[];
  done: number;
  skipped: number;
  error: string | null;
  wait: number;
}
export const conversationsAction = (ids: number[], action: ConversationAction) =>
  invoke<QueuedMany>('conversations_action', { ids, action });
/** Devolve quantos lotes já tinham ido ao servidor. */
export const conversationsActionUndo = (batches: number[], archived: number[]) =>
  invoke<number>('conversations_action_undo', { batches, archived });
export const conversationsUpdate = (ids: number[], patch: ConversationPatch) =>
  invoke<void>('conversations_update', { ids, patch });
/** Pastas do servidor para onde a conversa pode ir. */
export const moveTargets = (id: number) => invoke<FolderChoice[]>('conversation_move_targets', { id });
export const messageTrash = (id: number) => invoke<QueuedAction>('message_trash', { id });
/** `archived`: conversa a devolver à lista, ao desfazer "Arquivar". */
export const conversationActionUndo = (batch: number | null, archived: number | null) =>
  invoke<boolean>('conversation_action_undo', { batch, archived });
export const messagesPage = (conversationId: number, cursor: string | null, limit: number) =>
  invoke<Page<MessageItem>>('messages_page', { conversationId, cursor, limit });
export const messageFullText = (id: number) => invoke<string>('message_full_text', { id });
export interface MailAddr {
  name: string | null;
  email: string;
}
export interface OriginalMeta {
  subject: string | null;
  from: MailAddr | null;
  to: MailAddr[];
  cc: MailAddr[];
  date: number | null;
  attachments: { name: string; size: number }[];
  remote_blocked: number;
  html: boolean;
  images_trusted: boolean;
  /** A empresa informou uma página de cancelamento da inscrição. */
  unsubscribe: boolean;
}
export const messageOriginalMeta = (id: number) => invoke<OriginalMeta>('message_original_meta', { id });
export const openOriginalWindow = (id: number) => invoke<void>('open_original_window', { id });
export type ComposeMode = 'reply' | 'reply_all' | 'forward';
export interface ComposeInit {
  account_id: string;
  from: string;
  to: string[];
  cc: string[];
  subject: string;
  original_attachments: { name: string; size: number }[];
}
export interface PickedAttachment {
  token: string;
  name: string;
  size: number;
}
export interface ComposeRequest {
  /** Nulos em mensagem nova, que leva `account_id`. */
  message_id: number | null;
  mode: ComposeMode | null;
  account_id?: string;
  /** Rascunho apagado quando a mensagem entra na fila. */
  draft_id?: string | null;
  bcc: string[];
  to: string[];
  cc: string[];
  subject: string;
  text: string;
  attachments: string[];
  include_original_attachments: boolean;
}
export const composePrepare = (messageId: number, mode: ComposeMode) =>
  invoke<ComposeInit>('compose_prepare', { messageId, mode });
export const composeSend = (req: ComposeRequest) =>
  invoke<{ queue_id: string; report: QueueReport }>('compose_send', { req });
export const attachmentsPick = () => invoke<PickedAttachment[]>('attachments_pick');
export const attachmentDiscard = (token: string) => invoke<void>('attachment_discard', { token });
/** Salva um anexo recebido (ou todos, com `index` nulo). Devolve quantos; 0 = cancelado. */
export const attachmentSave = (messageId: number, index: number | null) =>
  invoke<number>('attachment_save', { messageId, index });

export interface DraftInput {
  id: string;
  account_id: string | null;
  message_id: number | null;
  mode: ComposeMode | 'new';
  to: string;
  cc: string;
  bcc: string;
  subject: string;
  text: string;
  include_original: boolean;
  /** Identificadores dos anexos escolhidos. */
  attachments: string[];
}
export interface Draft extends Omit<DraftInput, 'attachments' | 'account_id'> {
  account_id: string;
  attachments: PickedAttachment[];
  /** Anexos cujo arquivo sumiu. */
  missing: string[];
}
export interface DraftSummary {
  id: string;
  mode: ComposeMode | 'new';
  conversation_id: number | null;
  title: string;
  to: string;
  preview: string;
  updated_at: number;
}
export const draftSave = (draft: DraftInput) => invoke<void>('draft_save', { draft });
export const draftGet = (id: string) => invoke<Draft | null>('draft_get', { id });
export const draftForConversation = (id: number) => invoke<Draft | null>('draft_for_conversation', { id });
export const draftsList = () => invoke<DraftSummary[]>('drafts_list');
export const draftDelete = (id: string) => invoke<void>('draft_delete', { id });

export interface Contact {
  address: string;
  name: string;
  sent_to: number;
  received: number;
  last_at: number;
}
export const contactsList = (text: string, known: boolean, cursor: string | null, limit: number) =>
  invoke<Page<Contact>>('contacts_list', { text, known, cursor, limit });
export const contactsSuggest = (text: string) => invoke<Contact[]>('contacts_suggest', { text });
export const contactConversations = (address: string) =>
  invoke<ConversationSummary[]>('contact_conversations', { address });

export const signaturePreview = (html: string, images = false) =>
  invoke<{ src: string; remote_blocked: number }>('signature_preview', { html, images });
/** `view` identifica o quadro nos avisos `mail_view` (clique num link e altura). */
export const originalViewUrl = (id: number, images: boolean, view: number, height: boolean) =>
  invoke<string>('original_view_url', { id, images, view, height });
/** Destino de um link do e-mail; com `open`, abre no navegador. `link` nulo: cancelar inscrição. */
export const messageLink = (id: number, link: number | null, open: boolean) => invoke<string>('message_link', { id, link, open });
export const imageSenderSet = (address: string, trusted: boolean) => invoke<void>('image_sender_set', { address, trusted });
export const foldersList = () => invoke<Folder[]>('folders_list');
export const folderCreate = (name: string, parentId: number | null) =>
  invoke<Folder>('folder_create', { name, parentId });
export const folderRename = (id: number, name: string) => invoke<Folder>('folder_rename', { id, name });
/** Leva as subpastas junto; as conversas ficam, sem pasta. */
export const folderDelete = (id: number) =>
  invoke<{ folders: number; conversations: number }>('folder_delete', { id });
export const search = (query: {
  text: string;
  cursor: string | null;
  account_id: number | null;
  folder_id: number | null;
  mailbox_id: number | null;
  filter: ConversationFilter;
  tz_offset_min: number;
  limit: number;
}) => invoke<SearchPage>('search', { query });
export const unreadConversations = () => invoke<number>('unread_conversations');
export const invitesRange = (from: number, to: number) => invoke<Invite[]>('invites_range', { from, to });
export const inviteRespond = (inviteId: number, response: InviteResponse) =>
  invoke<InviteAnswer>('invite_respond', { inviteId, response });
export const settingsGet = () => invoke<Settings>('settings_get');
export const settingsUpdate = (settings: Settings) => invoke<Settings>('settings_update', { settings });
/** `null` fora do benchmark; 0 no roteiro único; segundos de repouso no teste de longa duração. */
export const benchMode = () => invoke<number | null>('bench_mode');
export const benchMark = (label: string) => invoke<void>('bench_mark', { label });

// Fase 1: perfil, armazenamento e cofre.
export type DataMode = 'standard' | 'portable' | 'custom' | 'environment';
export type LocationIssue = { kind: 'network' } | { kind: 'removable' } | { kind: 'synced'; provider: string };

export interface EmlStats {
  complete: number;
  missing: number;
  bytes: number;
  pending_writes: number;
}

export interface RecoveryReport {
  full_scan: boolean;
  completed: number;
  discarded: number;
  stray_temps: number;
  adopted: number;
  duplicates_removed: number;
  missing: number;
  restored: number;
  hash_mismatch: number;
}

export interface StorageStatus {
  root: string;
  mode: DataMode;
  next_root: string | null;
  free_bytes: number | null;
  database_bytes: number;
  eml: EmlStats;
  issues: LocationIssue[];
  last_recovery: RecoveryReport | null;
}

export type VaultBackend = 'windows_credential_manager' | 'secret_service' | 'android_keystore' | 'memory';
export type VaultError = 'unavailable' | 'locked' | 'platform' | 'invalid';

export interface VaultStatus {
  backend: VaultBackend | null;
  available: boolean;
  error: VaultError | null;
}

export interface AppInfo {
  version: string;
  schema_version: number;
  synthetic_data: boolean;
}

export const appInfo = () => invoke<AppInfo>('app_info');
export const storageStatus = () => invoke<StorageStatus>('storage_status');
export const storageSetLocation = (path: string) => invoke<StorageStatus>('storage_set_location', { path });
export const storageResetLocation = () => invoke<StorageStatus>('storage_reset_location');
export const vaultStatus = () => invoke<VaultStatus>('vault_status');

/** Eventos emitidos pelo backend (resumos, nunca conteúdo). */
export const EVENTS = {
  storageRecovered: 'storage_recovered',
  storageWarning: 'storage_warning',
} as const;

// Autoteste de isolamento (MAILFLOW_SELFTEST; scripts/selftest-isolation.ps1).
export interface SelfTestInfo {
  mode: 'isolation' | 'isolation_layers' | 'isolation_control';
  src: string;
  sandboxed: boolean;
}
export const selftestInfo = () => invoke<SelfTestInfo | null>('selftest_info');
export const selftestFinish = (frameLoaded: boolean) => invoke<void>('selftest_finish', { frameLoaded });

// ---------- Contas reais (Fase 2) ----------
export type IncomingProtocol = 'imap' | 'pop3';
export type Security = 'tls' | 'start_tls';
export type TlsTrust = { kind: 'platform' } | { kind: 'pinned'; sha256: string };
export type SentCopy = 'server_saves' | 'append' | 'none';

export interface ServerConfig {
  host: string;
  port: number;
  security: Security;
  username: string;
  trust: TlsTrust;
}

export interface AccountSettings {
  display_name: string;
  email: string;
  incoming_protocol: IncomingProtocol;
  incoming: ServerConfig;
  smtp: ServerConfig;
  sent_copy: SentCopy;
  /** Texto simples acrescentado a todo e-mail enviado pela conta. */
  signature: string;
  /** Assinatura em HTML; quando preenchida, o envio vai em texto + HTML. */
  signature_html: string;
}

export interface AccountCounts {
  messages: number;
  mailboxes: number;
  queued: number;
  uncertain: number;
  failed: number;
}

export interface MailAccountView {
  id: string;
  settings: AccountSettings;
  enabled: boolean;
  created_at: number;
  last_sync_at: number | null;
  last_error: string | null;
  pop3_uidl_reliable: boolean;
  counts: AccountCounts;
  syncing: boolean;
}

export interface ConnectionCheck {
  incoming: { Ok: null } | { Err: string };
  smtp: { Ok: null } | { Err: string };
}

export interface SyncReport {
  mailboxes_synced: number;
  mailboxes_skipped: number;
  /** Sem mudança no servidor: nem foram abertas. */
  mailboxes_unchanged: number;
  downloaded: number;
  deduplicated: number;
  new_locations: number;
  /** Gmail: ligadas a uma cópia já guardada, sem baixar de novo. */
  linked: number;
  gone: number;
  uidvalidity_resets: number;
  mailbox_errors: [string, string][];
  pop3_uidl_unreliable: boolean;
}

export interface SyncProgress {
  account_id: string;
  mailbox_index: number;
  mailbox_count: number;
  downloaded: number;
  pending: number;
}

export interface QueueReport {
  accepted: number;
  failed: number;
  uncertain: number;
  retry_later: number;
  sent_copy_failed: number;
}

export type OutgoingState = 'queued' | 'sending' | 'accepted' | 'failed' | 'uncertain' | 'cancelled';
export interface OutgoingRow {
  id: string;
  account_id: string;
  eml_id: string;
  recipients: number;
  state: OutgoingState;
  attempts: number;
  next_attempt_at: number | null;
  last_error: string | null;
  last_code: number | null;
  sent_copy: 'pending' | 'done' | 'skipped' | 'failed' | null;
  created_at: number;
  updated_at: number;
}

export interface OutgoingDraft {
  to: string[];
  subject: string;
  text: string;
}

export const mailAccounts = () => invoke<MailAccountView[]>('mail_accounts');
export const mailAccountCheck = (settings: AccountSettings, password: string) =>
  invoke<ConnectionCheck>('mail_account_check', { settings, password });
export const mailCertificateProbe = (host: string, port: number) =>
  invoke<string>('mail_certificate_probe', { host, port });
export const mailAccountAdd = (settings: AccountSettings, password: string) =>
  invoke<{ id: string }>('mail_account_add', { settings, password });
export const mailAccountUpdate = (id: string, settings: AccountSettings, password: string | null) =>
  invoke<void>('mail_account_update', { id, settings, password });
export const mailAccountRemove = (id: string) => invoke<void>('mail_account_remove', { id });
export interface FolderRole {
  id: number;
  label: string;
  /** Indicada pelo usuário; senão, informada pelo servidor. */
  chosen: boolean;
}
/** Lixeira e Arquivo da conta, e as pastas que podem ser indicadas. */
export interface AccountFolders {
  trash: FolderRole | null;
  archive: FolderRole | null;
  options: { id: number; label: string }[];
}
export const mailAccountFolders = (id: string) => invoke<AccountFolders>('mail_account_folders', { id });
export const mailFolderRoleSet = (id: string, role: 'trash' | 'archive', mailboxId: number | null) =>
  invoke<void>('mail_folder_role_set', { id, role, mailboxId });
/** Conta desconectada ou arquivo de importados, com mensagens guardadas aqui. */
export interface StoredAccount {
  id: string;
  name: string;
  email: string;
  local: boolean;
  messages: number;
  on_list: boolean;
}
export const storedAccounts = () => invoke<StoredAccount[]>('stored_accounts');
export const storedAccountSet = (id: string, onList: boolean) => invoke<void>('stored_account_set', { id, onList });
export const mailSync = (id: string) => invoke<SyncReport>('mail_sync', { id });
export const mailSend = (id: string, draft: OutgoingDraft) =>
  invoke<{ queue_id: string; report: QueueReport }>('mail_send', { id, draft });
export const mailOutgoing = (id: string) => invoke<OutgoingRow[]>('mail_outgoing', { id });
export const mailOutgoingDecide = (accountId: string, queueId: string, resend: boolean) =>
  invoke<QueueReport>('mail_outgoing_decide', { accountId, queueId, resend });

export const MAIL_EVENTS = {
  syncProgress: 'mail_sync_progress',
  syncDone: 'mail_sync_done',
  queueDone: 'mail_queue_done',
  outgoingRecovered: 'mail_outgoing_recovered',
  accountsChanged: 'mail_accounts_changed',
  actionsDone: 'mail_actions_done',
  indexProgress: 'mail_index_progress',
  conversationsChanged: 'conversations_changed',
} as const;

/** Montagem das conversas a partir das mensagens guardadas (Fase 3). */
export interface IndexProgress {
  account_id: string;
  stage: 'extract' | 'group' | 'search';
  done: number;
  total: number;
}

export interface ConversationsChanged {
  account_id: string;
  error: string | null;
  conversations: number;
  messages: number;
  unreadable: number;
}

/** Eventos depois dos quais contagens de contas/armazenamento mudam. */
export const MAIL_CHANGE_EVENTS = [
  MAIL_EVENTS.syncDone,
  MAIL_EVENTS.queueDone,
  MAIL_EVENTS.outgoingRecovered,
  MAIL_EVENTS.accountsChanged,
] as const;

/** Texto em português para os códigos estáveis de erro do backend. */
export function mailErrorText(code: string | null | undefined): string {
  switch (code) {
    case null:
    case undefined:
      return '';
    case 'auth':
      return t('Usuário ou senha recusados. No Gmail, use uma senha de app.');
    case 'certificate':
      return t('O certificado do servidor não é confiável.');
    case 'tls':
      return t('Falha na conexão segura (TLS).');
    case 'starttls_unavailable':
      return t('O servidor não oferece STARTTLS nesta porta; o MailFlow não conecta sem criptografia.');
    case 'connect':
      return t('Não foi possível conectar ao servidor.');
    case 'timeout':
      return t('O servidor demorou demais para responder.');
    case 'connection_lost':
      return t('A conexão caiu.');
    case 'missing_secret':
      return t('A senha não está no cofre do sistema. Edite a conta e informe a senha.');
    case 'vault':
    case 'vault_unavailable':
    case 'vault_locked':
    case 'vault_failure':
      return t('O cofre de credenciais do sistema não está disponível.');
    case 'mailbox_not_found':
      return t('Pasta não encontrada no servidor.');
    case 'move_unsupported':
      return t('O servidor não permite mover mensagens com segurança.');
    case 'disconnected':
      return t('A conta foi desconectada antes do envio.');
    case 'stale_target':
      return t('A pasta mudou no servidor. Sincronize e tente de novo.');
    case 'interrupted':
      return t('O MailFlow foi fechado durante o envio.');
    case 'invalid_config':
    case 'invalid_input':
      return t('Configuração inválida.');
    case 'busy':
      return t('Já está sincronizando.');
    default:
      return t('Erro ({code}).', { code });
  }
}

// Backup e restauração (ADR 0017). Pastas são escolhidas em diálogos do backend.
export type BackupFrequency = 'off' | 'daily' | 'weekly';

export interface BackupTarget {
  id: string;
  kind: 'local' | 'google_drive';
  /** Pasta local ou endereço da conta do Google. */
  path: string;
  frequency: BackupFrequency;
  created_at: number;
  key_confirmed_at: number | null;
  last_ok_at: number | null;
  last_attempt_at: number | null;
  last_error: string | null;
  last_problems: number;
  last_verified_at: number | null;
}

export interface BackupRunning {
  kind: 'backup' | 'verify' | 'restore' | 'login' | 'recover' | 'retention';
  done: number;
  total: number;
}

export interface BackupStatus {
  target: BackupTarget | null;
  reachable: boolean;
  same_disk: boolean;
  has_key: boolean;
  running: BackupRunning | null;
  restored: string | null;
  previous: string | null;
  can_restore: boolean;
}

export interface BackupDone {
  kind: BackupRunning['kind'];
  error: string | null;
  message: string | null;
  messages: number;
  added: number;
  problems: number;
}

export type ImportOrigin = 'thunderbird' | 'files' | 'folder';
export interface ImportRunning {
  stage: 'scan' | 'import';
  done: number;
  total: number;
}
/** Pasta de origem com mensagens. */
export interface ImportGroup {
  name: string;
  messages: number;
  bytes: number;
  skip: boolean;
}
export interface ImportStatus {
  running: ImportRunning | null;
  groups: ImportGroup[];
  thunderbird: boolean;
}
export interface ImportReport {
  added: number;
  existing: number;
  deleted: number;
  invalid: number;
  unreadable_files: number;
  cancelled: boolean;
}
export interface ImportDone {
  stage: ImportRunning['stage'];
  error: string | null;
  message: string | null;
  report: ImportReport | null;
}
export const importStatus = () => invoke<ImportStatus>('import_status');
export const importPick = (origin: ImportOrigin) => invoke<boolean>('import_pick', { origin });
export const importRun = (chosen: number[], accountId: string | null, email: string, folderId: number | null) =>
  invoke<void>('import_run', { chosen, accountId, email, folderId });
export const importCancel = () => invoke<void>('import_cancel');
export const importClear = () => invoke<void>('import_clear');

export interface RestorePoint {
  backup: number;
  snapshot: string;
  has_key: boolean;
}

export interface RestorePreview {
  snapshot: string;
  created_at: number;
  messages: number;
  bytes: number;
  problems: number;
  target: string;
  free_bytes: number | null;
}

export const backupStatus = () => invoke<BackupStatus>('backup_status');
export const backupSetup = () => invoke<boolean>('backup_setup');
/** Escolhe a credencial e entra no Google; o primeiro backup começa em seguida. */
export const backupDriveSetup = () => invoke<boolean>('backup_drive_setup');
export const backupDriveReconnect = () => invoke<boolean>('backup_drive_reconnect');
/** Abre no navegador a página de criar a credencial ou a de ativar a API. */
/** Abre no navegador a página do Google para criar a senha de app. */
export const mailAccountHelp = (page: 'security' | 'app_passwords') => invoke<void>('mail_account_help', { page });
export const backupDriveHelp = (page: 'credential' | 'api') => invoke<void>('backup_drive_help', { page });
export const backupRun = () => invoke<void>('backup_run');
export const backupVerify = () => invoke<void>('backup_verify');
export const backupCancel = () => invoke<void>('backup_cancel');
export const backupSetFrequency = (frequency: BackupFrequency) => invoke<void>('backup_set_frequency', { frequency });
export const backupForget = () => invoke<void>('backup_forget');
export const backupKeyShow = () => invoke<string>('backup_key_show');
export const backupKeySave = () => invoke<boolean>('backup_key_save');
export const backupKeyConfirm = (text: string) => invoke<void>('backup_key_confirm', { text });
export type RestoreFrom = 'current' | 'folder' | 'drive';
export const backupRestorePoints = (from: RestoreFrom) => invoke<RestorePoint[] | null>('backup_restore_points', { from });
export const backupRestorePreview = (backup: number, snapshot: string, key: string | null) =>
  invoke<RestorePreview>('backup_restore_preview', { backup, snapshot, key });
export const backupRestoreRun = (backup: number, snapshot: string) => invoke<void>('backup_restore_run', { backup, snapshot });
export const backupRestoreAdopt = () => invoke<void>('backup_restore_adopt');
export const backupRestoreUndo = () => invoke<void>('backup_restore_undo');

// Trazer de volta só uma conta ou conversa, e exportar (ADR 0023).
export interface SavedAccount {
  id: number;
  name: string;
  address: string;
  messages: number;
}
export interface SavedConversation {
  id: number;
  title: string;
  participants: string;
  last_at: number;
  messages: number;
}
export const backupPickOpen = (backup: number, snapshot: string, key: string | null) =>
  invoke<SavedAccount[]>('backup_pick_open', { backup, snapshot, key });
export const backupPickSearch = (account: number, text: string) => invoke<SavedConversation[]>('backup_pick_search', { account, text });
export const backupPickClose = () => invoke<void>('backup_pick_close');
/** Sem conversa, traz a conta inteira. O fim vem em `backup_done`. */
export const backupPickRun = (account: number, conversation: number | null) => invoke<void>('backup_pick_run', { account, conversation });

export type ExportScope = { kind: 'message' | 'conversation' | 'folder' | 'account'; id: number } | { kind: 'all' };
export interface ExportReport {
  messages: number;
  problems: number;
  cancelled: boolean;
}
/** `null` = diálogo fechado. */
export const exportRun = (scope: ExportScope) => invoke<ExportReport | null>('export_run', { scope });
export const exportCancel = () => invoke<void>('export_cancel');

// Remoção no servidor (ADR 0022).
export interface RetentionView {
  /** null = manter tudo no servidor; 0 = só neste computador. */
  days: number | null;
  since: number | null;
  checked_at: number | null;
  error: string | null;
  removed: number;
  /** O que falta para ligar. */
  block: string | null;
  /** [prazo, mensagens que ele alcança hoje]. */
  reach: [number, number][];
}
export const retentionGet = (id: string) => invoke<RetentionView>('retention_get', { id });
export const retentionSet = (id: string, days: number | null, accepted: boolean) =>
  invoke<void>('retention_set', { id, days, accepted });

// Sincronização entre dispositivos (ADR 0026).
export interface SyncState {
  sync_id: string;
  kind: 'local' | 'google_drive';
  /** Pasta, ou a conta do Google. */
  path: string;
  device_id: string;
  content: boolean;
  /** Falso até ler tudo dos outros pela primeira vez. */
  joined: boolean;
  /** Rascunhos editados em dois lugares, guardados em dobro. */
  conflicts: number;
  last_ok_at: number | null;
  last_error: string | null;
}

export interface SyncDevice {
  id: string;
  name: string;
  platform: string;
  this: boolean;
  revoked: boolean;
  last_seen: number | null;
}

export interface SyncStatus {
  state: SyncState | null;
  has_key: boolean;
  running: boolean;
  devices: SyncDevice[];
  /** Contas POP3 daqui e o dispositivo que recebe cada uma. */
  receivers: { account_id: string; email: string; device_id: string | null }[];
  waiting: number;
  drive_ready: boolean;
}

export interface SyncDone {
  error: string | null;
  message: string | null;
  changed: boolean;
  messages_in: number;
  messages_out: number;
}

export type SyncPlace = 'folder' | 'drive';

export const syncStatus = () => invoke<SyncStatus>('sync_status');
/** Falso = diálogo fechado. */
export const syncCreate = (place: SyncPlace, content: boolean) => invoke<boolean>('sync_create', { place, content });
export const syncJoin = (place: SyncPlace, key: string, content: boolean) => invoke<boolean>('sync_join', { place, key, content });
export const syncReconnect = () => invoke<boolean>('sync_reconnect');
export const syncRun = () => invoke<void>('sync_run');
export const syncCancel = () => invoke<void>('sync_cancel');
export const syncForget = () => invoke<void>('sync_forget');
export const syncKeyShow = () => invoke<string>('sync_key_show');
export const syncSetContent = (on: boolean) => invoke<void>('sync_set_content', { on });
export const syncClearConflicts = () => invoke<void>('sync_clear_conflicts');
export const syncRevoke = (device: string) => invoke<void>('sync_revoke', { device });
export const syncReceiveHere = (account: string) => invoke<void>('sync_receive_here', { account });

// Sincronização com o app fechado e avisos, só no Android (ADR 0027).
export interface BackgroundState {
  available: boolean;
  enabled: boolean;
  /** O Android deixa o MailFlow mostrar avisos. */
  allowed: boolean;
}
export const backgroundGet = () => invoke<BackgroundState>('background_get');
export const backgroundSet = (on: boolean) => invoke<void>('background_set', { on });

// Versão nova (ADR 0028). Só avisa; nada é baixado.
/** Número da versão nova, ou `null` se esta é a última. */
export const updateCheck = () => invoke<string | null>('update_check');
export const updatePage = () => invoke<void>('update_page');
