<script lang="ts">
  import { t, type Key } from '../lib/i18n.svelte';
  // Conectar uma conta: provedor, quem é você e a senha. Servidores só em "Outro".
  import Icon from '../lib/Icon.svelte';
  import { ANDROID } from '../lib/platform';
  import AppPassword from './AppPassword.svelte';
  import ServerFields from './ServerFields.svelte';
  import { errorMessage, mailAccountAdd, mailAccountCheck, mailErrorText, type AccountSettings } from '../lib/api';
  import { appPassword, applyProvider, blankAccount, withUsernames, type Provider } from '../lib/providers';

  let { onclose, onadded }: { onclose: () => void; onadded: () => void } = $props();

  const PROVIDERS: [Provider, string, Key][] = [
    ['gmail', 'Gmail', 'Gmail e Google Workspace'],
    ['gmx', 'GMX', 'Com a senha da conta'],
    ['other', '', 'IMAP ou POP3'],
  ];

  let provider = $state<Provider>('gmail');
  let form = $state<AccountSettings>(applyProvider(blankAccount(), 'gmail'));
  let password = $state('');
  let busy = $state(false);
  let errors = $state<string[]>([]);
  /** Senha que foi recusada antes de testar; o aviso some quando ela muda. */
  let rejected = $state<string | null>(null);

  function pick(p: Provider) {
    provider = p;
    form = applyProvider($state.snapshot(form), p);
    errors = [];
  }

  async function connect() {
    errors = [];
    const secret = provider === 'gmail' ? appPassword(password) : password;
    rejected = secret === null ? password : null;
    if (secret === null) return;
    busy = true;
    try {
      const settings = withUsernames($state.snapshot(form));
      const c = await mailAccountCheck(settings, secret);
      if (provider === 'gmail' && 'Err' in c.incoming && c.incoming.Err === 'auth') {
        errors = [t('O Google recusou a senha. Confira se o endereço é o mesmo da conta em que você criou a senha de app, ou crie outra.')];
        return;
      }
      if ('Err' in c.incoming) errors.push(`${t('Recebimento')}: ${mailErrorText(c.incoming.Err)}`);
      if ('Err' in c.smtp) errors.push(`${t('Envio')}: ${mailErrorText(c.smtp.Err)}`);
      if (errors.length) return;
      await mailAccountAdd(settings, secret);
      password = '';
      onadded();
    } catch (e) {
      errors = [errorMessage(e)];
    } finally {
      busy = false;
    }
  }
</script>

{#if !ANDROID}<button type="button" class="back" onclick={onclose}><Icon name="left" size={17} />{t('Contas')}</button>{/if}
<header class="sh"><div><h2>{t('Adicionar conta')}</h2><p>{t('Escolha o provedor e o resto vem preenchido.')}</p></div></header>

<form onsubmit={(e) => { e.preventDefault(); void connect(); }}>
  <div class="tiles" role="group" aria-label={t('Provedor')}>
    {#each PROVIDERS as [v, name, hint] (v)}
      <button type="button" class="tile txt" aria-pressed={provider === v} onclick={() => pick(v)}><b>{name || t('Outro')}</b><small>{t(hint)}</small></button>
    {/each}
  </div>
  <div class="pair">
    <div class="fld"><label class="fl" for="na-name">{t('Seu nome')}</label>
      <input id="na-name" class="fi" bind:value={form.display_name} maxlength="80" autocomplete="off" placeholder={t('Como aparece para os outros')} /></div>
    <div class="fld"><label class="fl" for="na-mail">{t('Endereço')}</label>
      <input id="na-mail" class="fi" bind:value={form.email} required autocomplete="off" spellcheck="false" placeholder={t('voce@exemplo.com')} /></div>
  </div>
  {#if provider === 'gmail'}
    <AppPassword bind:password id="na-pass" label={t('Senha de app')} wrong={rejected !== null && rejected === password} />
  {:else}
    <div class="fld"><label class="fl" for="na-pass">{t('Senha')}</label>
      <input id="na-pass" class="fi" type="password" bind:value={password} required autocomplete="new-password" aria-describedby="na-help" />
      <p class="help" id="na-help">{t('A senha vai direto para o cofre do sistema.')}</p></div>
  {/if}
  {#if provider === 'other'}
    <ServerFields bind:form id="na" />
    {#if form.incoming_protocol === 'imap'}
      <div class="fld"><label class="fl" for="na-copy">{t('Cópia do que você envia')}</label>
        <select id="na-copy" class="fi" bind:value={form.sent_copy}>
          <option value="append">{t('Guardar na pasta Enviados do servidor')}</option>
          <option value="server_saves">{t('O provedor guarda sozinho')}</option>
          <option value="none">{t('Só neste computador')}</option>
        </select></div>
    {/if}
  {/if}
  {#each errors as e (e)}<p class="bad" role="alert">{e}</p>{/each}
  <div class="acts">
    <button type="submit" class="rb pri" disabled={busy || !form.email.trim() || !password}>{busy ? t('Testando a conexão…') : t('Testar e conectar')}</button>
    <button type="button" class="tb" onclick={onclose}>{t('Cancelar')}</button>
  </div>
</form>
