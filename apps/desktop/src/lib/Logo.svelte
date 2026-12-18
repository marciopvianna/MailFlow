<script lang="ts">
  // Marca do MailFlow: avião de papel com rastro de fluxo (ADR 0002).
  let { size = 28, fg = '#FFFFFF', accent = 'var(--mf-accent)' }: { size?: number; fg?: string; accent?: string } =
    $props();
</script>

<svg
  viewBox="0 0 48 48"
  width={size}
  height={size}
  fill="none"
  stroke-width="3.4"
  stroke-linecap="round"
  stroke-linejoin="round"
  aria-hidden="true"
>
  <path d="M43 6L7 20l13 5.5L25.5 39z" stroke={fg} />
  <path d="M43 6L20 25.5" stroke={fg} />
  <path d="M17 31c-3.5 3-7.5 4-12 3.5" stroke={accent} />
  <path d="M14 39.5c-3 1.2-6 1.2-9.5.2" stroke={accent} opacity=".55" />
</svg>
