<script lang="ts">
  import { t } from '../lib/i18n.svelte';
  // Senha de app do Google: o passo a passo, o campo e o aviso de senha errada.
  import Icon from '../lib/Icon.svelte';
  import { errorMessage, mailAccountHelp } from '../lib/api';

  let { password = $bindable(), id, label, wrong }: {
    password: string;
    id: string;
    label: string;
    /** A senha digitada não tem o formato de uma senha de app. */
    wrong: boolean;
  } = $props();

  let failed = $state<string | null>(null);

  async function open(page: 'security' | 'app_passwords') {
    failed = null;
    try {
      await mailAccountHelp(page);
    } catch (e) {
      failed = errorMessage(e);
    }
  }
</script>

{#snippet strong(text: string)}{#each text.split('**') as part, i (i)}{#if i % 2}<b>{part}</b>{:else}{part}{/if}{/each}{/snippet}

<section class="apw" aria-labelledby="{id}-title">
  <h3 id="{id}-title">{t('Crie uma senha de app no Google')}</h3>
  <p>{t('A senha normal da sua conta não funciona aqui. Entre no Google com o mesmo endereço desta conta.')}</p>
  <ol>
    <li><span>{@render strong(t('Ligue a **Verificação em duas etapas**, se ainda não usa.'))}</span>
      <button type="button" class="rb" onclick={() => open('security')}>{t('Abrir a segurança da conta')}<Icon name="ext" size={16} /></button></li>
    <li><span>{@render strong(t('Crie a senha com o nome **MailFlow**.'))}</span>
      <button type="button" class="rb" onclick={() => open('app_passwords')}>{t('Criar senha de app')}<Icon name="ext" size={16} /></button></li>
    <li><span>{@render strong(t('Copie o código de **16 letras** e cole abaixo. O Google só mostra uma vez.'))}</span></li>
  </ol>
  {#if failed}<p class="bad" role="alert">{failed}</p>{/if}
</section>
<div class="fld">
  <label class="fl" for={id}>{label}</label>
  <input {id} class="fi" type="password" bind:value={password} required autocomplete="new-password" aria-invalid={wrong ? 'true' : undefined} aria-describedby="{id}-help" />
  {#if wrong}
    <p class="bad" id="{id}-help" role="alert">{t('Esta parece ser a senha da sua conta Google. A senha de app tem 16 letras e é criada no passo 2.')}</p>
  {:else}
    <p class="help" id="{id}-help">{t('Pode colar com os espaços.')} {t('A senha vai direto para o cofre do sistema.')}</p>
  {/if}
  <details class="why"><summary>{t('O Google não deixa criar a senha?')}</summary>
    <p class="help">{t('Confira se a verificação em duas etapas está ligada. Em conta de empresa ou escola, quem administra o domínio pode ter bloqueado as senhas de app ou o IMAP: peça para liberar.')}</p></details>
</div>
