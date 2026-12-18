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
