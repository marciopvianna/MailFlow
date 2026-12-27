<script lang="ts">
  import { t } from '../lib/i18n.svelte';
  // Campo de destinatários com sugestões dos contatos (só deste computador).
  import type { Snippet } from 'svelte';
  import { contactsSuggest, type Contact } from '../lib/api';
  import { bareAddress, completeLast, formatAddress, lastPart, splitAddresses } from '../lib/compose';

  let {
    id,
    label,
    value = $bindable(),
    readonly = false,
    children,
  }: { id: string; label: string; value: string; readonly?: boolean; children?: Snippet } = $props();

  let input = $state<HTMLInputElement>();
  let items = $state<Contact[]>([]);
  let active = $state(0);
  let pos = $state({ left: 0, top: 0, bottom: 0, up: false });
  let timer: ReturnType<typeof setTimeout> | undefined;
  let gen = 0;

  export function focus() {
    input?.focus();
  }

  function close() {
    clearTimeout(timer);
    gen++;
    items = [];
  }

  function oninput() {
    clearTimeout(timer);
    const term = lastPart(value);
    if (!term) return close();
    timer = setTimeout(async () => {
      const g = ++gen;
      try {
        const found = await contactsSuggest(term);
        if (g !== gen || !input) return;
        const used = new Set(splitAddresses(value).map(bareAddress));
        items = found.filter((c) => !used.has(c.address));
        active = 0;
        const r = input.getBoundingClientRect();
        const up = window.innerHeight - r.bottom < 240 && r.top > window.innerHeight - r.bottom;
        pos = { left: r.left, top: r.bottom + 4, bottom: window.innerHeight - r.top + 4, up };
      } catch {
        close(); // sugestão é só ajuda: digitar o endereço continua valendo
      }
    }, 120);
  }

  function pick(c: Contact) {
    value = completeLast(value, formatAddress(c.name, c.address));
    close();
    input?.focus();
  }

  function onkeydown(e: KeyboardEvent) {
    if (!items.length) return;
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      active = (active + (e.key === 'ArrowDown' ? 1 : -1) + items.length) % items.length;
    } else if ((e.key === 'Enter' && !e.ctrlKey && !e.metaKey) || e.key === 'Tab') {
      e.preventDefault();
      pick(items[active]);
    } else if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      close();
    }
  }
</script>

<svelte:window onresize={close} />

<div class="cmp-row">
  <label for={id}>{label}</label>
  <input
    {id}
    bind:this={input}
    bind:value
    {readonly}
    {oninput}
    {onkeydown}
    onblur={close}
    autocomplete="off"
    spellcheck="false"
    placeholder={id.endsWith('-to') ? t('Nome ou endereço') : undefined}
    role="combobox"
    aria-autocomplete="list"
    aria-expanded={items.length > 0}
    aria-controls="{id}-list"
    aria-activedescendant={items.length ? `${id}-o${active}` : undefined}
  />
  {@render children?.()}
</div>
{#if items.length}
  <div
    class="menu sugg"
    id="{id}-list"
    role="listbox"
    aria-label={t('Contatos')}
    style:left="{pos.left}px"
    style:top={pos.up ? 'auto' : `${pos.top}px`}
    style:bottom={pos.up ? `${pos.bottom}px` : 'auto'}
  >
    {#each items as c, i (c.address)}
      <!-- O foco fica no campo; as setas e o Enter escolhem por lá. -->
      <div
        id="{id}-o{i}"
        role="option"
        tabindex="-1"
        aria-selected={i === active}
        onpointerdown={(e) => { e.preventDefault(); pick(c); }}
      >
        <b>{c.name || c.address}</b>{#if c.name}<small>{c.address}</small>{/if}
      </div>
    {/each}
  </div>
{/if}
