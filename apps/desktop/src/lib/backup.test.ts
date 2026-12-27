import { describe, expect, it } from 'vitest';
import { backupErrorText, folderName, pointDate, when } from './backup';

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

  it('mostra a pasta sem o endereço do Android nem o identificador', () => {
    const id = '5f0c4a52-9d3e-4a57-9b1f-0d6a3c2b1e00';
    const doc = (d: string) => `content://com.android.externalstorage.documents/tree/x/document/${encodeURIComponent(`${d}/MailFlow-backup/${id}`)}`;
    expect(folderName(`E:\\copias\\MailFlow-backup\\${id}`)).toBe('E:\\copias\\MailFlow-backup');
    expect(folderName(doc('primary:Documentos'))).toBe('Memória do celular / Documentos / MailFlow-backup');
    expect(folderName(doc('1A2B-3C4D:Cópias'))).toBe('Cartão ou pendrive / Cópias / MailFlow-backup');
  });
});
