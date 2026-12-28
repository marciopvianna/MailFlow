<script lang="ts">
  import { t, type Key } from '../lib/i18n.svelte';
  // Protocolo, servidores e certificado de uma conta.
  import { errorMessage, mailCertificateProbe, type AccountSettings } from '../lib/api';
  import { ask } from '../lib/ask';
  import { defaultPort } from '../lib/providers';

  let { form = $bindable(), id }: { form: AccountSettings; id: string } = $props();
  let error = $state<string | null>(null);
  const KINDS: ['incoming' | 'smtp', Key][] = [['incoming', 'Entrada'], ['smtp', 'Envio (SMTP)']];

  function resetPort(kind: 'incoming' | 'smtp') {
    form[kind].port = defaultPort(kind, form.incoming_protocol, form[kind].security);
  }

  /** Mostra o SHA-256 do certificado e só fixa com confirmação explícita. */
  async function pin(kind: 'incoming' | 'smtp') {
    const s = form[kind];
    error = null;
    try {
      const sha = await mailCertificateProbe(s.host.trim(), s.port);
      const pretty = sha.match(/.{2}/g)?.join(':').toUpperCase() ?? sha;
      const ok = await ask(
        `${t('Certificado apresentado por {host}:{port}', { host: s.host, port: s.port })}\n\nSHA-256:\n${pretty}\n\n${t('Confira esta impressão digital com o administrador do servidor. Se confiar, o MailFlow passa a aceitar somente este certificado exato para este servidor. Confiar?')}`,
        'Confiar',
        true,
      );
      if (ok) form[kind].trust = { kind: 'pinned', sha256: sha };
    } catch (e) {
      error = errorMessage(e);
    }
  }
</script>

<div class="fld">
  <span class="fl" id="{id}-proto">{t('Recebimento')}</span>
  <span class="seg2" role="group" aria-labelledby="{id}-proto">
    {#each [['imap', 'IMAP'], ['pop3', 'POP3']] as const as [v, label] (v)}
      <button type="button" aria-pressed={form.incoming_protocol === v} onclick={() => { form.incoming_protocol = v; resetPort('incoming'); }}>{label}</button>
    {/each}
  </span>
</div>
{#each KINDS as [kind, label] (kind)}
  {@const s = form[kind]}
  <fieldset class="srv">
    <legend>{t(label)}</legend>
    <div class="fld wide"><label class="fl" for="{id}-{kind}-host">{t('Servidor')}</label>
      <input id="{id}-{kind}-host" class="fi" bind:value={form[kind].host} required autocomplete="off" spellcheck="false" /></div>
    <div class="fld"><label class="fl" for="{id}-{kind}-sec">{t('Segurança')}</label>
      <select id="{id}-{kind}-sec" class="fi" bind:value={form[kind].security} onchange={() => resetPort(kind)}>
        <option value="tls">TLS</option><option value="start_tls">STARTTLS</option>
      </select></div>
    <div class="fld"><label class="fl" for="{id}-{kind}-port">{t('Porta')}</label>
      <input id="{id}-{kind}-port" class="fi" type="number" min="1" max="65535" bind:value={form[kind].port} required /></div>
    <div class="fld wide"><label class="fl" for="{id}-{kind}-user">{t('Usuário')}</label>
      <input id="{id}-{kind}-user" class="fi" bind:value={form[kind].username} placeholder={t('O próprio endereço')} autocomplete="off" spellcheck="false" /></div>
    <p class="wide cert">
      {#if s.trust.kind === 'pinned'} {t('Aceita somente o certificado {x}…', { x: s.trust.sha256.slice(0, 16) })} <button type="button" class="tb" onclick={() => (form[kind].trust = { kind: 'platform' })}>{t('Usar os do sistema')}</button>
      {:else} {t('Certificados confiáveis do sistema.')} {#if s.security === 'tls' && s.host.trim()}
          <button type="button" class="tb" onclick={() => pin(kind)}>{t('Confiar em um específico')}</button>
        {/if}
      {/if}
    </p>
  </fieldset>
{/each}
{#if error}<p class="bad" role="alert">{error}</p>{/if}
