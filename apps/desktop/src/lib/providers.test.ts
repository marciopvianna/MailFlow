import { describe, expect, it } from 'vitest';
import { appPassword, applyProvider, blankAccount, usesGoogle } from './providers';

describe('senha de app', () => {
  it('tira os espaços com que o Google a mostra', () => {
    expect(appPassword('abcd efgh ijkl mnop')).toBe('abcdefghijklmnop');
    expect(appPassword(' abcd\u00a0efgh ijkl mnop\n')).toBe('abcdefghijklmnop');
  });

  it('recusa o que não tem 16 caracteres', () => {
    for (const p of ['', 'minhasenha1', 'abcd efgh ijkl mno', 'abcdefghijklmnopq']) expect(appPassword(p)).toBeNull();
  });

  it('só vale para servidores do Google', () => {
    expect(usesGoogle(applyProvider(blankAccount(), 'gmail'))).toBe(true);
    expect(usesGoogle(applyProvider({ ...blankAccount(), incoming_protocol: 'pop3' }, 'gmail'))).toBe(true);
    expect(usesGoogle(applyProvider(blankAccount(), 'gmx'))).toBe(false);
    expect(usesGoogle({ ...blankAccount(), incoming: { ...blankAccount().incoming, host: 'imap.gmail.com.exemplo.test' } })).toBe(false);
  });
});
