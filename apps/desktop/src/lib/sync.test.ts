import { describe, expect, it } from 'vitest';
import { retentionReason } from './retention';
import { platformName, syncErrorText } from './sync';

describe('dispositivos', () => {
  it('cada parada tem um texto próprio', () => {
    const codes = ['revoked', 'destination', 'not_found', 'missing_key', 'damaged', 'newer_format', 'no_space', 'api_disabled', 'offline'];
    expect(new Set(codes.map(syncErrorText)).size).toBe(codes.length);
    expect(syncErrorText('x')).toContain('tenta de novo');
  });
  it('a retenção explica a espera pela sincronização', () => {
    const codes = ['sync_imap', 'sync_content', 'sync_receiver', 'sync_pending'];
    expect(new Set(codes.map(retentionReason)).size).toBe(codes.length);
  });
  it('sistema desconhecido não aparece cru', () => {
    expect(platformName('windows')).toBe('Windows');
    expect(platformName('beos')).toBe('Aparelho');
  });
});
