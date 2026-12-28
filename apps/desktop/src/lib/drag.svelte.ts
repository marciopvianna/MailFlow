// Arrastar uma conversa: para o lado (excluir ou marcar como lida) ou até uma
// pasta da barra lateral. Por eventos de
// ponteiro: o arraste nativo do HTML exigiria desligar a proteção do Tauri
// contra arquivos soltos na janela.
import type { ConversationSummary } from './api';

export const drag = $state<{ title: string; x: number; y: number; over: number | null } & { active: boolean }>({
  active: false,
  title: '',
  x: 0,
  y: 0,
  over: null,
});

/** Linha sendo arrastada para o lado. `armed`: soltar agora faz a ação. */
export const swipe = $state<{ id: number | null; dx: number; armed: boolean; held: boolean }>({ id: null, dx: 0, armed: false, held: false });

const START = 6;
/** O dedo treme mais que o mouse. */
const START_TOUCH = 10;

/** Quanto arrastar para valer: um terço da linha, no máximo 120 px. */
export const swipeEnough = (dx: number, width: number): boolean => Math.abs(dx) >= Math.min(120, width / 3);

/** O mouse saiu da linha: o arraste passa a ser até uma pasta. */
export function leftRow(x: number, y: number, r: { left: number; right: number; top: number; bottom: number }): boolean {
  return x < r.left || x > r.right || y < r.top - 10 || y > r.bottom + 10;
}

export interface SwipeOptions {
  /** Falso: a ação não se aplica (já lida, já na Lixeira) e a linha volta. */
  can: (side: 'left' | 'right') => boolean;
  run: (side: 'left' | 'right') => Promise<void>;
}

function resetSwipe(): void {
  swipe.id = null;
  swipe.dx = 0;
  swipe.armed = false;
  swipe.held = false;
}

export function startDrag(c: ConversationSummary, e: PointerEvent, ondrop: (folderId: number) => void, side?: SwipeOptions): void {
  const touch = e.pointerType === 'touch';
  if (e.button !== 0 || !e.isPrimary || (touch && !side) || swipe.id !== null) return;
  const { clientX, clientY, pointerId } = e;
  const row = (e.currentTarget as HTMLElement).getBoundingClientRect();
  let swiping = false;

  const move = (m: PointerEvent) => {
    if (m.pointerId !== pointerId) return;
    const [dx, dy] = [m.clientX - clientX, m.clientY - clientY];
    if (!drag.active && !swiping) {
      if (Math.hypot(dx, dy) < (touch ? START_TOUCH : START)) return;
      if (side && Math.abs(dx) > Math.abs(dy)) {
        swiping = true;
        swipe.id = c.id;
        swipe.held = true;
      } else if (touch) return end();
    }
    if (swiping) {
      if (touch || !leftRow(m.clientX, m.clientY, row)) {
        m.preventDefault();
        swipe.dx = dx;
        swipe.armed = swipeEnough(dx, row.width) && side!.can(dx < 0 ? 'left' : 'right');
        return;
      }
      swiping = false;
      resetSwipe();
    }
    if (!drag.active) {
      drag.active = true;
      drag.title = c.title;
    }
    m.preventDefault();
    drag.x = m.clientX;
    drag.y = m.clientY;
    const el = document.elementFromPoint(m.clientX, m.clientY)?.closest<HTMLElement>('[data-folder]');
    drag.over = el ? Number(el.dataset.folder) : null;
  };
  const cancel = (p: PointerEvent) => p.pointerId === pointerId && end();
  const end = () => {
    if (swiping) resetSwipe();
    swiping = false;
    window.removeEventListener('pointermove', move);
    window.removeEventListener('pointerup', up);
    window.removeEventListener('pointercancel', cancel);
    window.removeEventListener('blur', end);
    window.removeEventListener('keydown', key, true);
    drag.active = false;
    drag.over = null;
  };
  const up = (p: PointerEvent) => {
    if (p.pointerId !== pointerId) return;
    const was = drag.active || swiping;
    const go = swiping && swipe.armed ? (swipe.dx < 0 ? 'left' : 'right') : null;
    const target = drag.over;
    if (go === 'left') {
      // A linha sai da tela e só volta se a exclusão falhar.
      swiping = false;
      swipe.held = false;
      swipe.dx = -row.width;
      void side!.run('left').finally(resetSwipe);
    }
    end();
    if (go === 'right') void side!.run('right');
    if (!was) return;
    // O clique que vem depois de soltar não abre nada.
    const stop = (ev: MouseEvent) => {
      ev.stopPropagation();
      ev.preventDefault();
    };
    window.addEventListener('click', stop, { capture: true, once: true });
    setTimeout(() => window.removeEventListener('click', stop, true), 0);
    if (target !== null) ondrop(target);
  };
  const key = (k: KeyboardEvent) => {
    if (k.key !== 'Escape') return;
    k.stopPropagation();
    end();
  };
  window.addEventListener('pointermove', move);
  window.addEventListener('pointerup', up);
  window.addEventListener('pointercancel', cancel);
  window.addEventListener('blur', end);
  window.addEventListener('keydown', key, true);
}
