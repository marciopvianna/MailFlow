// Roteiro de interação do benchmark (só roda com MAILFLOW_BENCH=1).
// Cada etapa grava uma marca em <dados>/bench-marks.log; o script externo mede memória e CPU entre as marcas.
import { benchMark } from './api';

export interface BenchHooks {
  hasData: boolean;
  scrollList: (rows: number) => Promise<void>;
  /** Move a lista um passo; volta ao topo quando chega ao fim. */
  scrollStep: (px: number) => void;
  openBigConversation: () => Promise<boolean>;
  loadWholeConversation: () => Promise<number>;
  search: (text: string) => Promise<number>;
  agendaWide: () => Promise<void>;
  setAgendaWide: (wide: boolean) => void;
  backToConversations: () => Promise<void>;
}

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
const frames = (n: number) =>
  new Promise<void>((resolve) => {
    let k = 0;
    const step = () => (++k >= n ? resolve() : requestAnimationFrame(step));
    requestAnimationFrame(step);
  });

export async function mark(label: string): Promise<void> {
  try {
    await benchMark(label);
  } catch {
    // Marca perdida não deve derrubar a UI.
  }
}

/** Marca e segura o estado por 1,5 s para o amostrador externo (500 ms) registrar a fase. */
async function markHold(label: string): Promise<void> {
  await mark(label);
  await sleep(1500);
}

/**
 * Mede o intervalo entre quadros enquanto `step` roda. A marca leva quadros,
 * mediana, p95 (décimos de ms) e quantos passaram de 25 ms (quadro perdido a 60 Hz).
 */
async function markFrames(name: string, ms: number, step: (i: number) => void): Promise<void> {
  const gaps: number[] = [];
  await mark(`${name}_start`);
  await new Promise<void>((resolve) => {
    const t0 = performance.now();
    let last = 0;
    const tick = (now: number) => {
      if (last) gaps.push(now - last);
      last = now;
      if (now - t0 >= ms) return resolve();
      step(gaps.length);
      requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
  });
  await mark(`${name}_end`);
  if (gaps.length === 0) return;
  const slow = gaps.filter((g) => g > 25).length;
  gaps.sort((a, b) => a - b);
  const at = (q: number) => Math.round(gaps[Math.min(gaps.length - 1, Math.floor(gaps.length * q))] * 10);
  await mark(`${name}_f_${gaps.length}_${at(0.5)}_${at(0.95)}_${slow}`);
}

export async function runBench(h: BenchHooks): Promise<void> {
  await sleep(3000);
  if (h.hasData) {
    await h.scrollList(2000);
    await frames(10);
    await markHold('list_scrolled');

    if (await h.openBigConversation()) {
      await frames(10);
      await markHold('conv_opened');
      await h.loadWholeConversation();
      await frames(10);
      await markHold('conv_fully_loaded');
    }

    await h.search('proposta');
    await frames(5);
    await markHold('search_done');
    await h.search('');

    await h.agendaWide();
    await sleep(800);
    await markHold('agenda_wide');
    await h.backToConversations();
    await frames(10);
  }
  await mark('idle_start');
  await sleep(30_000);
  // Fluidez, depois do repouso para não mudar a medição de memória.
  await mark('idle_end');
  if (h.hasData) {
    await markFrames('fluid_list', 5000, () => h.scrollStep(40));
    await h.agendaWide();
    await sleep(800);
    await markFrames('fluid_agenda', 5000, (i) => {
      if (i % 60 === 0) h.setAgendaWide(i % 120 !== 0);
    });
    await h.backToConversations();
  }
  await mark('done');
}
