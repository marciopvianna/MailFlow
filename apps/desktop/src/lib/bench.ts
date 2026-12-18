// Roteiro de intera????o do benchmark (s?? roda com MAILFLOW_BENCH=1).
// Cada etapa grava uma marca em <dados>/bench-marks.log; o script externo mede mem??ria e CPU entre as marcas.
import { benchMark } from './api';

export interface BenchHooks {
  hasData: boolean;
  scrollList: (rows: number) => Promise<void>;
  openBigConversation: () => Promise<boolean>;
  loadWholeConversation: () => Promise<number>;
  search: (text: string) => Promise<number>;
  agendaWide: () => Promise<void>;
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
    // Marca perdida n??o deve derrubar a UI.
  }
}

/** Marca e segura o estado por 1,5 s para o amostrador externo (500 ms) registrar a fase. */
async function markHold(label: string): Promise<void> {
  await mark(label);
  await sleep(1500);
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
  await mark('done');
}
