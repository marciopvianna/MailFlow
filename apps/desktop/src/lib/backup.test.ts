import { describe, expect, it } from 'vitest';
import { backupErrorText, pointDate, when } from './backup';

const now = new Date(2026, 11, 19, 15, 0);
const at = (d: number, h: number) => new Date(2026, 11, d, h, 5).getTime() / 1000;

describe('datas do backup', () => {
  it('usa hoje, ontem ou a data', () => {
    expect(when(at(19, 9), now)).toBe('Hoje, 09:05');
    expect(when(at(18, 23), now)).toBe('Ontem, 23:05');
    expect(when(at(1, 9), now)).toBe('01/12/2026, 09:05');
  });

  it('lê o ponto de restauração em UTC e mostra no fuso local', () => {
    const iso = new Date(at(19, 9) * 1000).toISOString().replace(/[-:]/g, '').replace(/\.\d+/, '');
    expect(pointDate(`${iso}-abcd1234`, now)).toBe('Hoje, 09:05');
    expect(pointDate('estranho', now)).toBe('estranho');
  });

  it('sempre explica o erro', () => {
    for (const c of ['destination', 'no_space', 'missing_key', 'damaged', 'local_io', 'sign_in', 'api_disabled', 'offline', 'outro']) expect(backupErrorText(c)).not.toBe('');
    expect(backupErrorText('destination', true)).not.toBe(backupErrorText('destination'));
  });
});
