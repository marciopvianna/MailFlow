import { beforeEach, describe, expect, it, vi } from 'vitest';
import { bareAddress, completeLast, formatAddress, lastPart, mentionsAttachment, sendStatus, splitAddresses } from './compose';
import { firstPerson, personInitials, personTint } from './format';

const calls: string[] = [];
let gate: Promise<void> = Promise.resolve();
vi.mock('./api', () => ({
  errorMessage: () => 'erro',
  draftSave: async (d: { text: string }) => {
    await gate;
    if (d.text === 'falha') throw new Error();
    calls.push(`salva ${d.text}`);
  },
  draftDelete: async (id: string) => void calls.push(`apaga ${id}`),
}));
const { DraftSaver, flushDrafts } = await import('./drafts.svelte');

const draft = (text: string) => ({
  id: 'd1', account_id: null, message_id: 1, mode: 'reply' as const, to: 'a@x.org', cc: '', bcc: '', subject: '', text,
  include_original: false, attachments: [],
});

describe('destinatários', () => {
  it('separa, completa e formata', () => {
    expect(splitAddresses(' a@x.org; Bia <b@x.org>, ,')).toEqual(['a@x.org', 'Bia <b@x.org>']);
    expect(bareAddress('Bia <B@x.org>')).toBe('b@x.org');
    expect(lastPart('a@x.org, bi')).toBe('bi');
    expect(lastPart('a@x.org, ')).toBe('');
    expect(completeLast('a@x.org, bi', 'Bia <b@x.org>')).toBe('a@x.org, Bia <b@x.org>, ');
    expect(completeLast('bi', 'b@x.org')).toBe('b@x.org, ');
    expect(formatAddress('Reis, Bia', 'b@x.org')).toBe('b@x.org');
    expect(formatAddress('', 'b@x.org')).toBe('b@x.org');
  });
  it('percebe o anexo esquecido', () => {
    for (const t of ['Segue anexo', 'Anexei a nota.', 'os ANEXOS', 'nota anexada']) expect(mentionsAttachment(t)).toBe(true);
    for (const t of ['Tudo certo', 'conexo', 'anexar depois']) expect(mentionsAttachment(t)).toBe(false);
  });
  it('não chama de entregue o que é incerto', () => {
    const q = { accepted: 0, failed: 0, uncertain: 1, retry_later: 0, sent_copy_failed: 0 };
    expect(sendStatus(q).ok).toBe(false);
    expect(sendStatus({ ...q, uncertain: 0, retry_later: 1 }).ok).toBe(true);
  });
});

describe('pessoas', () => {
  it('abrevia nomes e endereços', () => {
    expect(personInitials('Ana Maria de Souza')).toBe('AS');
    expect(personInitials('érica')).toBe('É');
    expect(personInitials('suporte.tecnico@x.org')).toBe('S');
    expect(personInitials('(sem remetente)')).toBe('SR');
    expect(personInitials('')).toBe('?');
    expect(firstPerson('Ana Lima, Bia Reis +2')).toBe('Ana Lima');
    expect(firstPerson('Ana +2')).toBe('Ana');
  });
  it('a mesma pessoa tem a mesma cor', () => expect(personTint('Ana')).toEqual(personTint('ANA')));
});

describe('rascunhos', () => {
  beforeEach(() => {
    calls.length = 0;
    gate = Promise.resolve();
    vi.useFakeTimers();
  });
  it('junta a digitação numa gravação só e não repete o que já está guardado', async () => {
    const s = new DraftSaver(() => {});
    s.queue(draft('a'));
    s.queue(draft('ab'));
    await vi.advanceTimersByTimeAsync(600);
    s.queue(draft('ab'));
    await vi.advanceTimersByTimeAsync(600);
    expect(calls).toEqual(['salva ab']);
  });
  it('o envio espera a última gravação e nada é gravado depois dele', async () => {
    let open!: () => void;
    gate = new Promise((r) => (open = r));
    const s = new DraftSaver(() => {});
    s.queue(draft('a'));
    void s.flush();
    s.queue(draft('ab'));
    const sent = s.flush().then(() => calls.push('envia'));
    open();
    await sent;
    await vi.advanceTimersByTimeAsync(2000);
    expect(calls).toEqual(['salva a', 'salva ab', 'envia']);
  });
  it('apagar vem depois do que estava em andamento', async () => {
    const s = new DraftSaver(() => {});
    s.queue(draft('a'));
    void s.flush();
    await s.drop('d1');
    expect(calls).toEqual(['salva a', 'apaga d1']);
  });
  it('falha avisa e a próxima tentativa grava', async () => {
    const errors: string[] = [];
    const s = new DraftSaver((t) => errors.push(t));
    s.queue(draft('falha'));
    await s.flush();
    s.queue(draft('c'));
    await flushDrafts();
    expect(errors).toHaveLength(1);
    expect(calls).toEqual(['salva c']);
  });
});
