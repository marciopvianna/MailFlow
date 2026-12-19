import { describe, expect, it } from 'vitest';
import { importSummary } from './import';

const none = { added: 0, existing: 0, deleted: 0, invalid: 0, unreadable_files: 0, cancelled: false };

describe('resumo da importação', () => {
  it('conta o que entrou e o que já havia', () => {
    expect(importSummary({ ...none, added: 1234, existing: 1 })).toEqual({ ok: true, text: '1.234 mensagens importadas. 1 já estava aqui.' });
    expect(importSummary({ ...none, existing: 3 }).text).toBe('Nenhuma mensagem nova. 3 já estavam aqui.');
  });

  it('não esconde o que ficou de fora', () => {
    const r = importSummary({ ...none, added: 1, deleted: 2, invalid: 1, unreadable_files: 2 });
    expect(r.ok).toBe(false);
    expect(r.text).toBe(
      '1 mensagem importada. 2 estavam apagadas no Thunderbird e não vieram. 1 item não é um e-mail válido ou é grande demais. 2 arquivos não puderam ser lidos até o fim.',
    );
  });

  it('cancelar não perde o que entrou', () => {
    expect(importSummary({ ...none, added: 5, cancelled: true })).toEqual({ ok: true, text: 'Cancelado. O que já entrou fica. 5 mensagens importadas.' });
  });
});
