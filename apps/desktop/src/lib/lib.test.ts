import { describe, expect, it } from 'vitest';
import { VarList, fixedRange } from './virtual';
import { agendaDay, dayLabel, fileSize, initials, listTime } from './format';
import { addMonths, attendeeSummary, canRespond, dayInMonth, inviteWhen, isPending, monthCells, monthRange } from './calendar';
import type { Invite } from './api';

const ts = (d: Date) => Math.floor(d.getTime() / 1000);

describe('VarList', () => {
  it('soma alturas estimadas e medidas', () => {
    const l = new VarList(50);
    l.reset(4);
    expect(l.total()).toBe(200);
    expect(l.set(1, 80)).toBe(30);
    expect(l.offsetOf(2)).toBe(130);
    expect(l.total()).toBe(230);
    expect(l.set(1, 80)).toBe(0);
  });

  it('prepend desloca índices e informa a altura acrescentada', () => {
    const l = new VarList(40);
    l.reset(2);
    l.set(0, 100);
    expect(l.prepend(3)).toBe(120);
    expect(l.count).toBe(5);
    expect(l.offsetOf(3)).toBe(120);
    expect(l.total()).toBe(260);
  });

  it('range cobre apenas a janela visível com folga', () => {
    const l = new VarList(100);
    l.reset(1000);
    const r = l.range(50_000, 800, 200);
    expect(r.start).toBe(498);
    expect(r.end).toBe(510); // o item 510 começa exatamente em 51000 e fica fora
    expect(l.range(0, 800, 0)).toEqual({ start: 0, end: 8 });
    expect(new VarList(10).range(0, 100, 0)).toEqual({ start: 0, end: 0 });
  });

  it('fixedRange respeita limites', () => {
    expect(fixedRange(0, 640, 64, 3)).toEqual({ start: 0, end: 3 });
    expect(fixedRange(6400, 640, 64, 50_000, 2)).toEqual({ start: 98, end: 112 });
  });
});

describe('format', () => {
  const now = new Date(2026, 11, 18, 15, 0); // sexta, 18/12/2026

  it('rótulo da lista', () => {
    expect(listTime(ts(new Date(2026, 11, 18, 9, 5)), now)).toBe('09:05');
    expect(listTime(ts(new Date(2026, 11, 17, 9, 5)), now)).toBe('Ontem');
    expect(listTime(ts(new Date(2026, 11, 14, 9, 5)), now)).toBe('Seg');
    expect(listTime(ts(new Date(2026, 10, 3, 9, 5)), now)).toBe('03/11');
    expect(listTime(ts(new Date(2025, 10, 3, 9, 5)), now)).toBe('03/11/25');
  });

  it('separadores de dia', () => {
    expect(dayLabel(ts(new Date(2026, 11, 18, 8)), now)).toBe('Hoje');
    expect(dayLabel(ts(new Date(2026, 11, 17, 8)), now)).toBe('Ontem');
    expect(dayLabel(ts(new Date(2026, 11, 14, 8)), now)).toBe('Segunda, 14 de dezembro');
    expect(agendaDay(new Date(2026, 11, 18), now)).toBe('Hoje, sexta, 18 de dezembro');
    expect(agendaDay(new Date(2026, 11, 19), now)).toBe('Amanhã, sábado, 19 de dezembro');
  });

  it('tamanho e iniciais', () => {
    expect(fileSize(900)).toBe('900 B');
    expect(fileSize(92_000)).toBe('90 KB');
    expect(fileSize(2_500_000)).toBe('2,4 MB');
    expect(fileSize(81_751_000_000)).toBe('76,1 GB');
    expect(initials('Projeto Aurora')).toBe('PA');
    expect(initials('Revisão de requisitos')).toBe('R');
    expect(initials('ana')).toBe('A');
  });
});

describe('calendar', () => {
  it('dezembro de 2026 começa na terça', () => {
    const cells = monthCells({ year: 2026, month: 11 });
    expect(cells.slice(0, 3)).toEqual([null, null, 1]);
    expect(cells.filter((c) => c !== null)).toHaveLength(31);
  });

  it('virada de ano e intervalo', () => {
    expect(addMonths({ year: 2026, month: 11 }, 1)).toEqual({ year: 2027, month: 0 });
    const [from, to] = monthRange({ year: 2026, month: 1 });
    expect((to - from) / 86_400).toBe(28);
    expect(dayInMonth(ts(new Date(2026, 1, 14, 10)), { year: 2026, month: 1 })).toBe(14);
    expect(dayInMonth(ts(new Date(2026, 2, 1, 10)), { year: 2026, month: 1 })).toBeNull();
  });
});

describe('convites', () => {
  const at = (d: number, h: number, m = 0) => ts(new Date(2026, 11, d, h, m));
  const inv = (o: Partial<Invite> = {}): Invite => ({
    id: 1, conversation_id: 1, message_id: 1, title: 'Reunião', location: '', organizer: 'Ana', attendees: [],
    starts_at: at(21, 10), ends_at: at(21, 11), my_response: null, is_current: true, cancelled: false,
    all_day: false, recurrence: null, zone_assumed: false, reply_to: 'ana@x.org', synthetic: false, ...o,
  });

  it('só pede resposta quando há o que responder', () => {
    const now = at(20, 9);
    expect(isPending(inv(), now)).toBe(true);
    expect(isPending(inv({ my_response: 'accepted' }), now)).toBe(false);
    expect(canRespond(inv({ my_response: 'accepted' }), now)).toBe(true);
    for (const o of [{ reply_to: null }, { cancelled: true }, { is_current: false }, { ends_at: now }]) {
      expect(canRespond(inv(o), now)).toBe(false);
    }
    expect(canRespond(inv({ reply_to: null, synthetic: true }), now)).toBe(true);
  });

  it('descreve o horário, inclusive dia inteiro e mais de um dia', () => {
    const y = new Date().getFullYear() === 2026 ? '' : ' de 2026';
    expect(inviteWhen(inv())).toBe(`Segunda, 21 de dezembro${y}, 10:00 às 11:00`);
    expect(inviteWhen(inv({ all_day: true, starts_at: at(21, 0), ends_at: at(22, 0) }))).toBe(
      `Segunda, 21 de dezembro${y}, dia inteiro`,
    );
    expect(inviteWhen(inv({ all_day: true, starts_at: at(21, 0), ends_at: at(24, 0) }))).toBe(
      `Segunda, 21 de dezembro${y} até Quarta, 23 de dezembro${y}`,
    );
    expect(inviteWhen(inv({ ends_at: at(22, 1) }))).toContain('até Terça, 22');
  });

  it('resume as respostas dos convidados', () => {
    const a = (response: 'accepted' | 'tentative' | 'declined' | null) => ({ name: 'x', response });
    expect(attendeeSummary([])).toBe('');
    expect(attendeeSummary([a(null), a(null)])).toBe('');
    expect(attendeeSummary([a('accepted'), a('accepted'), a('tentative'), a('declined'), a(null)])).toBe(
      '2 aceitaram, 1 talvez, 1 recusou, 1 sem resposta',
    );
  });
});
