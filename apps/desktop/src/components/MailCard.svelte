<script module lang="ts">
  /** Alturas já medidas: a linha volta do tamanho certo ao rolar. */
  const heights = new Map<number, number>();
  const expanded = new Set<number>();
</script>

<script lang="ts">
  // E-mail montado (aviso, boletim, oferta) dentro da conversa (ADR 0031).
  import { onMount } from 'svelte';
  import { count, t } from '../lib/i18n.svelte';
  import MailFrame from './MailFrame.svelte';
  import { errorMessage, imageSenderSet, messageOriginalMeta, type OriginalMeta } from '../lib/api';

  let { id, onmeta, onnotice }: { id: number; onmeta?: (m: OriginalMeta) => void; onnotice: (text: string) => void } = $props();

  /** Acima disso o e-mail abre cortado, com o botão para mostrar o resto. */
  const CUT = 480;
  /** Sem a medida, o e-mail rola dentro do próprio quadro. */
  const UNKNOWN = 420;

  // svelte-ignore state_referenced_locally
  const key = id;
  let meta = $state.raw<OriginalMeta | null>(null);
  let images = $state(false);
  let height = $state(heights.get(key) ?? null);
  let all = $state(expanded.has(key));
  /** Um e-mail com altura presa à do quadro cresceria sem fim. */
  let measures = 0;

  const cut = $derived(height !== null && height > CUT * 1.25);

  function measured(px: number) {
    if (++measures > 12) return;
    height = px;
    heights.set(key, px);
  }

  function toggle() {
    all = !all;
    if (all) expanded.add(key);
    else expanded.delete(key);
  }

  function load(always: boolean) {
    measures = 0;
    images = true;
    const from = meta?.from?.email;
    if (always && from) imageSenderSet(from, true).catch((e) => onnotice(errorMessage(e)));
  }

  onMount(async () => {
    try {
      const m = await messageOriginalMeta(id);
      images = m.images_trusted && m.remote_blocked > 0;
      meta = m;
      onmeta?.(m);
    } catch (e) {
      onnotice(errorMessage(e));
    }
  });
</script>

<div class="mc">
  <div class="mcf" class:cut={cut && !all} style:height="{cut && !all ? CUT : (height ?? UNKNOWN)}px">
    {#if meta}
      <div style:height="{height ?? UNKNOWN}px">
        <MailFrame {id} {images} title={t('E-mail como foi montado')} onheight={measured} onerror={onnotice} />
      </div>
    {/if}
  </div>
  {#if cut}
    <button type="button" class="mca" aria-expanded={all} onclick={toggle}>{all ? t('Mostrar menos') : t('Mostrar o e-mail inteiro')}</button>
  {/if}
</div>
{#if meta && meta.remote_blocked > 0 && !images}
  <div class="mci">
    <span>{count(meta.remote_blocked, '1 imagem externa bloqueada.', '{n} imagens externas bloqueadas.')}</span>
    <button type="button" class="rb" title={t('Carregar avisa a empresa que você abriu o e-mail')} onclick={() => load(false)}>{t('Carregar imagens')}</button>
    {#if meta.from}<button type="button" class="rb" onclick={() => load(true)}>{t('Sempre deste remetente')}</button>{/if}
  </div>
{/if}
