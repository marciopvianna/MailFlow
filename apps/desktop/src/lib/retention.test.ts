import { describe, expect, it } from 'vitest';
import type { RetentionView } from './api';
import { exportSummary, reachText, retentionReason, retentionText } from './retention';

const view = (p: Partial<RetentionView> = {}): RetentionView => ({
  days: null,
  since: null,
  checked_at: null,
  error: null,
  removed: 0,
  block: null,
  reach: [[30, 1200], [0, 1]],
  ...p,
});

describe('remoção no servidor', () => {
  it('diz o que está valendo', () => {
    expect(retentionText(undefined)).toBe('Guardar tudo no servidor');
    expect(retentionText(view({ days: 30, removed: 1 }))).toBe('Remover depois de 30 dias. 1 já saiu de lá');
    expect(retentionText(view({ days: 0, removed: 1200 }))).toBe('Guardar só neste computador. 1.200 já saíram de lá');
  });

  it('mostra o alcance antes de ligar', () => {
    expect(reachText(view(), 30)).toBe('Hoje, 1.200 mensagens estão nesse prazo.');
    expect(reachText(view(), 0)).toBe('Hoje, 1 mensagem está nesse prazo.');
    expect(reachText(view(), 90)).toBe('Hoje, nenhuma mensagem está nesse prazo.');
  });

  it('explica todo motivo de bloqueio', () => {
    for (const c of ['backup_missing', 'backup_key', 'backup_never', 'backup_failed', 'backup_same_disk', 'uidl_unreliable', 'retention_gmail', 'exact_removal_unsupported', 'missing_key', 'damaged', 'offline', 'timeout']) {
      expect(retentionReason(c)).not.toMatch(/Erro \(|Algo deu errado/);
    }
  });
});

it('resumo da exportação conta o que ficou de fora', () => {
  expect(exportSummary({ messages: 2, problems: 0, cancelled: false })).toEqual({ ok: true, text: '2 mensagens exportadas.' });
  expect(exportSummary({ messages: 1, problems: 1, cancelled: false }).ok).toBe(false);
});
