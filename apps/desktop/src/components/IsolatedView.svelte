<script lang="ts">
  // Visualizador isolado de conteúdo de e-mail (ADR 0009).
  // sandbox="" = sem scripts, formulários, pop-ups, navegação do topo e com
  // origem opaca. O documento vem do protocolo mfview com CSP própria; nada
  // do conteúdo passa pelo IPC nem é inserido como HTML nesta página.
  let {
    src,
    title,
    sandboxed = true,
    onload,
  }: {
    src: string;
    title: string;
    /** Só o controle positivo do autoteste usa false. */
    sandboxed?: boolean;
    onload?: () => void;
  } = $props();
</script>

{#if sandboxed}
  <iframe class="isolated" {src} {title} sandbox="" referrerpolicy="no-referrer" loading="lazy" {onload}></iframe>
{:else}
  <iframe class="isolated" {src} {title} referrerpolicy="no-referrer" {onload}></iframe>
{/if}
