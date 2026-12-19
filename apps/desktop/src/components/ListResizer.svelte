<script lang="ts">
  // Divisória entre a lista e a conversa: arrastar, setas do teclado ou
  // duplo clique (volta ao padrão).
  let {
    width,
    onresize,
    oncommit,
  }: {
    /** Largura escolhida; 0 = padrão. */
    width: number;
    onresize: (w: number, dragging: boolean) => void;
    oncommit: (w: number) => void;
  } = $props();

  const MIN = 260;
  const MAX = 720;
  const DEFAULT = 340;
  const clamp = (w: number) => Math.round(Math.max(MIN, Math.min(MAX, w)));

  let handle = $state<HTMLDivElement>();
  let drag: { x: number; from: number; now: number } | null = null;

  /** Largura real na tela (a janela estreita pode limitar a escolhida). */
  const current = () => handle!.parentElement!.querySelector('.list')?.getBoundingClientRect().width ?? DEFAULT;

  function down(e: PointerEvent) {
    if (e.button !== 0) return;
    e.preventDefault();
    const from = current();
    drag = { x: e.clientX, from, now: from };
    handle!.setPointerCapture(e.pointerId);
  }

  function move(e: PointerEvent) {
    if (!drag) return;
    drag.now = clamp(drag.from + e.clientX - drag.x);
    onresize(drag.now, true);
  }

  function up() {
    if (!drag) return;
    const { from, now } = drag;
    drag = null;
    if (now !== from) oncommit(now);
    else onresize(width, false);
  }

  function onkeydown(e: KeyboardEvent) {
    const step = e.key === 'ArrowLeft' ? -20 : e.key === 'ArrowRight' ? 20 : 0;
    if (!step) return;
    e.preventDefault();
    oncommit(clamp(current() + step));
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
<div
  class="lsz"
  role="separator"
  aria-orientation="vertical"
  aria-label="Largura da lista de conversas"
  aria-valuemin={MIN}
  aria-valuemax={MAX}
  aria-valuenow={width || DEFAULT}
  title="Arraste para ajustar a largura. Duplo clique volta ao padrão."
  tabindex="0"
  bind:this={handle}
  onpointerdown={down}
  onpointermove={move}
  onpointerup={up}
  onpointercancel={up}
  ondblclick={() => oncommit(0)}
  {onkeydown}
></div>
