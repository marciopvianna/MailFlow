// Modelos de conta: servidores preenchidos a partir do provedor escolhido.
import { t } from './i18n.svelte';
import type { AccountSettings, ServerConfig } from './api';

export type Provider = 'gmail' | 'gmx' | 'other';

function server(host: string, port: number, security: 'tls' | 'start_tls'): ServerConfig {
  return { host, port, security, username: '', trust: { kind: 'platform' } };
}

export function blankAccount(): AccountSettings {
  return {
    display_name: '',
    email: '',
    incoming_protocol: 'imap',
    incoming: server('', 993, 'tls'),
    smtp: server('', 465, 'tls'),
    sent_copy: 'append',
    signature: '',
    signature_html: '',
  };
}

/** Servidores do provedor para o protocolo atual. `other` limpa os campos. */
export function applyProvider(s: AccountSettings, p: Provider): AccountSettings {
  const imap = s.incoming_protocol === 'imap';
  if (p === 'gmail')
    return {
      ...s,
      incoming: imap ? server('imap.gmail.com', 993, 'tls') : server('pop.gmail.com', 995, 'tls'),
      smtp: server('smtp.gmail.com', 465, 'tls'),
      sent_copy: 'server_saves',
    };
  if (p === 'gmx')
    return {
      ...s,
      incoming: imap ? server('imap.gmx.com', 993, 'tls') : server('pop.gmx.com', 995, 'tls'),
      smtp: server('mail.gmx.com', 587, 'start_tls'),
      sent_copy: 'append',
    };
  return { ...s, incoming: server('', imap ? 993 : 995, 'tls'), smtp: server('', 465, 'tls'), sent_copy: 'append' };
}

/** Usuário vazio = o próprio endereço, que é o que quase todo provedor usa. */
export function withUsernames(s: AccountSettings): AccountSettings {
  const user = s.email.trim();
  return {
    ...s,
    incoming: { ...s.incoming, username: s.incoming.username.trim() || user },
    smtp: { ...s.smtp, username: s.smtp.username.trim() || user },
  };
}

/** Conta no Google, que só aceita senha de app. */
export const usesGoogle = (s: AccountSettings): boolean => /^(imap|pop)\.gmail\.com$/i.test(s.incoming.host.trim());

/**
 * Senha de app sem os espaços com que o Google a mostra ("abcd efgh ijkl mnop").
 * `null` = não tem 16 caracteres, então não é uma.
 */
export function appPassword(typed: string): string | null {
  const p = typed.replace(/\s+/g, '');
  return p.length === 16 ? p : null;
}

export function defaultPort(kind: 'incoming' | 'smtp', protocol: 'imap' | 'pop3', security: 'tls' | 'start_tls'): number {
  if (kind === 'smtp') return security === 'tls' ? 465 : 587;
  if (protocol === 'imap') return security === 'tls' ? 993 : 143;
  return security === 'tls' ? 995 : 110;
}

/** Resumo de uma linha da assinatura. */
export function signatureSummary(s: AccountSettings): string {
  if (s.signature_html.trim()) return t('Em HTML, com pré-visualização ao editar');
  const lines = s.signature.split('\n').map((l) => l.trim()).filter(Boolean);
  return lines.length ? lines.slice(0, 2).join(', ') : t('Sem assinatura');
}
