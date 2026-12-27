<script lang="ts">
  // Conectar uma conta: provedor, quem é você e a senha. Servidores só em "Outro".
  import Icon from '../lib/Icon.svelte';
  import { ANDROID } from '../lib/platform';
  import ServerFields from './ServerFields.svelte';
  import { errorMessage, mailAccountAdd, mailAccountCheck, mailErrorText, type AccountSettings } from '../lib/api';
  import { applyProvider, blankAccount, withUsernames, type Provider } from '../lib/providers';

  let { onclose, onadded }: { onclose: () => void; onadded: () => void } = $props();

  const PROVIDERS: [Provider, string, string][] = [
    ['gmail', 'Gmail', 'Com senha de app'],
    ['gmx', 'GMX', 'Com a senha da conta'],
    ['other', 'Outro', 'IMAP ou POP3'],
  ];

  let provider = $state<Provider>('gmail');
  let form = $state<AccountSettings>(applyProvider(blankAccount(), 'gmail'));
  let password = $state('');
  let busy = $state(false);
  let errors = $state<string[]>([]);

  function pick(p: Provider) {
    provider = p;
    form = applyProvider($state.snapshot(form), p);
    errors = [];
  }

  async function connect() {
    busy = true;
    errors = [];
    try {
      const settings = withUsernames($state.snapshot(form));
      const c = await mailAccountCheck(settings, password);
      if ('Err' in c.incoming) errors.push(`Recebimento: ${mailErrorText(c.incoming.Err)}`);
      if ('Err' in c.smtp) errors.push(`Envio: ${mailErrorText(c.smtp.Err)}`);
      if (errors.length) return;
      await mailAccountAdd(settings, password);
      password = '';
      onadded();
    } catch (e) {
      errors = [errorMessage(e)];
    } finally {
      busy = false;
    }
  }
</script>

{#if !ANDROID}<button type="button" class="back" onclick={onclose}><Icon name="left" size={17} />Contas</button>{/if}
<header class="sh"><div><h2>Adicionar conta</h2><p>Escolha o provedor e o resto vem preenchido.</p></div></header>

<form onsubmit={(e) => { e.preventDefault(); void connect(); }}>
  <div class="tiles" role="group" aria-label="Provedor">
    {#each PROVIDERS as [v, name, hint] (v)}
      <button type="button" class="tile txt" aria-pressed={provider === v} onclick={() => pick(v)}><b>{name}</b><small>{hint}</small></button>
    {/each}
  </div>
  <div class="pair">
    <div class="fld"><label class="fl" for="na-name">Seu nome</label>
      <input id="na-name" class="fi" bind:value={form.display_name} maxlength="80" autocomplete="off" placeholder="Como aparece para os outros" /></div>
    <div class="fld"><label class="fl" for="na-mail">Endereço</label>
      <input id="na-mail" class="fi" bind:value={form.email} required autocomplete="off" spellcheck="false" placeholder="voce@exemplo.com" /></div>
  </div>
  <div class="fld"><label class="fl" for="na-pass">{provider === 'gmail' ? 'Senha de app' : 'Senha'}</label>
    <input id="na-pass" class="fi" type="password" bind:value={password} required autocomplete="new-password" aria-describedby="na-help" />
    <p class="help" id="na-help">
      {#if provider === 'gmail'}O Gmail pede uma senha de app, criada na sua Conta Google com a verificação em duas etapas ativa.{/if}
      A senha vai direto para o cofre do sistema.
    </p></div>
  {#if provider === 'other'}
    <ServerFields bind:form id="na" />
    {#if form.incoming_protocol === 'imap'}
      <div class="fld"><label class="fl" for="na-copy">Cópia do que você envia</label>
        <select id="na-copy" class="fi" bind:value={form.sent_copy}>
          <option value="append">Guardar na pasta Enviados do servidor</option>
          <option value="server_saves">O provedor guarda sozinho</option>
          <option value="none">Só neste computador</option>
        </select></div>
    {/if}
  {/if}
  {#each errors as e (e)}<p class="bad" role="alert">{e}</p>{/each}
  <div class="acts">
    <button type="submit" class="rb pri" disabled={busy || !form.email.trim() || !password}>{busy ? 'Testando a conexão…' : 'Testar e conectar'}</button>
    <button type="button" class="tb" onclick={onclose}>Cancelar</button>
  </div>
</form>
