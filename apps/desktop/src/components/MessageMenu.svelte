<script lang="ts" module>
  export interface MenuItem {
    label: string;
    title?: string;
    /** Observação curta à direita, ex.: "padrão". */
    hint?: string;
    /** Opção em uso; quando definido, o menu é de escolha única. */
    checked?: boolean;
    /** Título antes deste item (começa um grupo). */
    group?: string;
    run: () => void;
  }
</script>

<script lang="ts">
  import { onMount } from 'svelte';
  import { prefersReducedMotion } from 'svelte/motion';

  // Um menu só para toda a conversa, em posição fixa: a linha do tempo é
  // virtualizada e cortaria (ou cobriria) um menu preso à mensagem.
  let {
    anchor,
    at = null,
    items,
    label = 'Opções da mensagem',
    onclose,
  }: {
    anchor: HTMLElement;
    /** Abre neste ponto da tela (clique direito). */
    at?: { x: number; y: number } | null;
    items: MenuItem[];
    label?: string;
    onclose: () => void;
  } = $props();

  let menu = $state<HTMLDivElement>();
  let pos = $state({ left: 0, top: 0, origin: 'top left' });
  const GAP = 6;

  onMount(() => {
    const a = at ? new DOMRect(at.x, at.y - GAP, 0, 0) : anchor.getBoundingClientRect();
    const w = menu!.offsetWidth;
    const h = menu!.offsetHeight;
    const up = a.bottom + GAP + h > window.innerHeight - GAP;
    const toLeft = a.left + w > window.innerWidth - GAP;
    pos = {
      left: Math.max(GAP, toLeft ? a.right - w : a.left),
      top: Math.max(GAP, up ? a.top - GAP - h : a.bottom + GAP),
      origin: `${up ? 'bottom' : 'top'} ${toLeft ? 'right' : 'left'}`,
    };
    menu!.querySelector('button')?.focus({ preventScroll: true });
  });

  function pop(_: Element) {
    return {
      duration: prefersReducedMotion.current ? 0 : 150,
      easing: (t: number) => 1 - (1 - t) ** 3,
      css: (t: number) => `opacity:${t};transform:scale(${0.9 + 0.1 * t}, ${0.7 + 0.3 * t})`,
    };
  }

  function pick(it: MenuItem) {
    const run = it.run;
    onclose();
    run();
  }

  function onkeydown(e: KeyboardEvent) {
    const all = [...menu!.querySelectorAll('button')];
    const i = all.indexOf(document.activeElement as HTMLButtonElement);
    const go: Record<string, number> = {
      ArrowDown: (i + 1) % all.length,
      ArrowUp: (i - 1 + all.length) % all.length,
      Home: 0,
      End: all.length - 1,
    };
    if (e.key in go) {
      e.preventDefault();
      all[go[e.key]].focus();
    } else if (e.key === 'Escape' || e.key === 'Tab') {
      e.preventDefault();
      const back = anchor; // depois de fechar, a prop já não existe
      onclose();
      back.focus({ preventScroll: true });
    }
  }

  function outside(e: PointerEvent) {
    const t = e.target as Node;
    if (!menu?.contains(t) && (at || !anchor.contains(t))) onclose();
  }
</script>

<svelte:window onpointerdown={outside} onresize={onclose} onblur={onclose} />

<div
  class="menu msgmenu"
  role="menu"
  tabindex="-1"
  aria-label={label}
  bind:this={menu}
  style:left="{pos.left}px"
  style:top="{pos.top}px"
  style:transform-origin={pos.origin}
  {onkeydown}
  transition:pop|global
>
  {#each items as it, i (i)}
    {#if it.group}<hr /><p>{it.group}</p>{/if}
    <button
      role={it.checked === undefined ? 'menuitem' : 'menuitemradio'}
      aria-checked={it.checked}
      tabindex="-1"
      title={it.title}
      onclick={() => pick(it)}
    >
      <span>{it.label}</span>{#if it.hint}<small>{it.hint}</small>{/if}
    </button>
  {/each}
</div>
