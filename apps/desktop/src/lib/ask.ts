import { t, type Key } from './i18n.svelte';

/**
 * Pergunta de sim ou não. O `confirm` do navegador não serve: o plugin de
 * diálogos do Tauri o troca por uma função assíncrona e sem permissão, e
 * `if (confirm(…))` passa a valer sempre "sim".
 *
 * `danger`: o que se perde não volta; o foco começa em "Cancelar".
 */
export function ask(text: string, action: Key, danger = false): Promise<boolean> {
  return new Promise((resolve) => {
    const before = document.activeElement as HTMLElement | null;
    const box = document.createElement('dialog');
    box.className = 'ask';
    const p = document.createElement('p');
    p.id = `ask-${crypto.randomUUID()}`;
    p.textContent = text;
    box.setAttribute('aria-labelledby', p.id);
    const foot = document.createElement('div');
    const button = (label: Key, value: string, cls: string) => {
      const b = document.createElement('button');
      b.type = 'button';
      b.className = cls;
      b.textContent = t(label);
      b.onclick = () => box.close(value);
      return b;
    };
    const no = button('Cancelar', '', 'rb');
    const yes = button(action, 'yes', danger ? 'rb del' : 'rb pri');
    foot.append(no, yes);
    box.append(p, foot);
    // No Android, o botão Voltar com a pergunta aberta vale "Cancelar".
    const back = () => box.close('');
    window.addEventListener('popstate', back);
    box.onclose = () => {
      window.removeEventListener('popstate', back);
      box.remove();
      before?.focus?.();
      resolve(box.returnValue === 'yes');
    };
    document.body.append(box);
    box.showModal();
    (danger ? no : yes).focus();
  });
}
