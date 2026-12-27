// Rascunhos guardados enquanto se digita (ADR 0015). As gravações seguem uma
// fila: uma gravação atrasada nunca ressuscita um rascunho enviado ou apagado.
import { t } from './i18n.svelte';
import { draftDelete, draftSave, errorMessage, type DraftInput } from './api';

const DELAY = 500;

/** Muda quando algum rascunho é gravado ou apagado: a lista se atualiza. */
export const draftsChanged = $state({ n: 0 });

const live = new Set<DraftSaver>();

/** Grava o que estiver pendente (antes de fechar a janela). */
export async function flushDrafts(): Promise<void> {
  await Promise.all([...live].map((s) => s.flush()));
}

export class DraftSaver {
  #timer: ReturnType<typeof setTimeout> | undefined;
  #pending: DraftInput | null = null;
  #last = '';
  #chain: Promise<void> = Promise.resolve();
  #onerror: (text: string) => void;

  constructor(onerror: (text: string) => void) {
    this.#onerror = onerror;
    live.add(this);
  }

  /** Conteúdo igual ao já gravado não gera gravação nova. */
  known(d: DraftInput): void {
    this.#last = JSON.stringify(d);
  }

  queue(d: DraftInput): void {
    if (JSON.stringify(d) === this.#last) {
      // Voltou ao que já está gravado.
      this.#cancel();
      return;
    }
    this.#pending = d;
    clearTimeout(this.#timer);
    this.#timer = setTimeout(() => void this.flush(), DELAY);
  }

  flush(): Promise<void> {
    const d = this.#pending;
    this.#cancel();
    if (d) {
      this.#last = JSON.stringify(d);
      this.#run(async () => {
        await draftSave(d);
        draftsChanged.n++;
      }, t('O rascunho não foi guardado.'));
    }
    return this.#chain;
  }

  drop(id: string): Promise<void> {
    this.#cancel();
    this.#last = '';
    this.#run(async () => {
      await draftDelete(id);
      draftsChanged.n++;
    }, t('O rascunho não foi apagado.'));
    return this.#chain;
  }

  /** O componente saiu da tela: grava o resto e sai da lista. */
  close(): void {
    void this.flush().finally(() => live.delete(this));
  }

  #cancel() {
    clearTimeout(this.#timer);
    this.#pending = null;
  }

  #run(job: () => Promise<void>, what: string) {
    this.#chain = this.#chain.then(job).catch((e) => {
      this.#last = '';
      this.#onerror(`${what} ${errorMessage(e)}`);
    });
  }
}
