// Arrastar uma conversa até uma pasta da barra lateral. Por eventos de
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

const START = 6;

export function startDrag(c: ConversationSummary, e: PointerEvent, ondrop: (folderId: number) => void): void {
  if (e.button !== 0 || e.pointerType === 'touch') return;
  const { clientX, clientY } = e;

  const move = (m: PointerEvent) => {
    if (!drag.active) {
      if (Math.hypot(m.clientX - clientX, m.clientY - clientY) < START) return;
      drag.active = true;
      drag.title = c.title;
    }
    m.preventDefault();
    drag.x = m.clientX;
    drag.y = m.clientY;
    const el = document.elementFromPoint(m.clientX, m.clientY)?.closest<HTMLElement>('[data-folder]');
    drag.over = el ? Number(el.dataset.folder) : null;
  };
  const end = () => {
    window.removeEventListener('pointermove', move);
    window.removeEventListener('pointerup', up);
    window.removeEventListener('pointercancel', end);
    window.removeEventListener('blur', end);
    window.removeEventListener('keydown', key, true);
    drag.active = false;
    drag.over = null;
  };
  const up = () => {
    const was = drag.active;
    const target = drag.over;
    end();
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
  window.addEventListener('pointercancel', end);
  window.addEventListener('blur', end);
  window.addEventListener('keydown', key, true);
}
