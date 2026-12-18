// Contratos IPC tipados. Espelham os DTOs de crates/mailflow-core.
import { invoke } from '@tauri-apps/api/core';

export interface Page<T> {
  items: T[];
  next_cursor: string | null;
}

export type ConversationFilter = 'all' | 'unread' | 'pinned' | 'follow_up' | 'attachment';
export type InviteResponse = 'accepted' | 'tentative' | 'declined';
export type Theme = 'system' | 'light' | 'dark';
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
}

export interface MessageItem {
  id: number;
  conversation_id: number;
  account_id: number;
  sender: string;
  is_sent: boolean;
  sent_at: number;
  body: string;
  attachment: { name: string; size: number } | null;
  invite: Invite | null;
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
  snippet: string;
}

export interface Settings {
  theme: Theme;
  density: Density;
  rail_collapsed: boolean;
  context_open: boolean;
}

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
  if (e && typeof e === 'object' && 'message' in e) return String((e as CmdError).message);
  return 'Algo deu errado. Tente de novo.';
}

export const datasetEnsure = (tzOffsetMin: number) => invoke<DatasetInfo>('dataset_ensure', { tzOffsetMin });
export const accountsList = () => invoke<Account[]>('accounts_list');
export const conversationsList = (query: {
  cursor: string | null;
  filter: ConversationFilter;
  folder_id: number | null;
  account_id: number | null;
  limit: number;
}) => invoke<Page<ConversationSummary>>('conversations_list', { query });
export const conversationGet = (id: number) => invoke<ConversationSummary>('conversation_get', { id });
export const messagesPage = (conversationId: number, cursor: string | null, limit: number) =>
  invoke<Page<MessageItem>>('messages_page', { conversationId, cursor, limit });
export const foldersList = () => invoke<Folder[]>('folders_list');
export const folderCreate = (name: string, parentId: number | null) =>
  invoke<Folder>('folder_create', { name, parentId });
export const folderRename = (id: number, name: string) => invoke<Folder>('folder_rename', { id, name });
export const search = (query: string, cursor: string | null, limit: number) =>
  invoke<Page<SearchHit>>('search', { query, cursor, limit });
export const invitesRange = (from: number, to: number) => invoke<Invite[]>('invites_range', { from, to });
export const inviteRespond = (inviteId: number, response: InviteResponse | null) =>
  invoke<Invite>('invite_respond', { inviteId, response });
export const settingsGet = () => invoke<Settings>('settings_get');
export const settingsUpdate = (settings: Settings) => invoke<Settings>('settings_update', { settings });
export const benchEnabled = () => invoke<boolean>('bench_enabled');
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

export type VaultBackend = 'windows_credential_manager' | 'secret_service' | 'memory';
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
