<a href="../../adr/0028-new-version-portable-and-accessibility.md"><img src="../../images/flag-us.svg" width="24" height="16" alt=""> English</a> &nbsp;·&nbsp; <a href="0028-new-version-portable-and-accessibility.md"><img src="../../images/flag-br.svg" width="24" height="16" alt=""> <b>Português</b></a>

# ADR 0028 — Aviso de versão nova, versão portátil e acessibilidade

Status: aceito em 2026-12-26, com autorização do usuário para avançar da Fase 4 à 7 sem esperar os gates. **O gate da Fase 7 não foi aprovado.**

## Aviso de versão nova
| Opção | Avaliação |
|---|---|
| Baixar e instalar sozinho (plugin do Tauri) | exige uma segunda chave de assinatura e instala código sem o usuário ver; recusado enquanto o Windows não tiver certificado |
| **Avisar e abrir a página de versões** | escolhido |
| Só o site | quem não visita o GitHub ficaria com falhas já corrigidas |

- Configurações, Sobre: botão "Procurar agora" e opção de procurar uma vez por dia, **desligada por padrão**.
- A consulta é do backend, à lista pública do GitHub, com `User-Agent: MailFlow` e sem versão, sistema ou identificador. O GitHub vê o endereço de internet.
- Da resposta só se usam os números de versão. O endereço aberto no navegador é fixo no programa.

## Versão portátil (Windows)
`.zip` com `MailFlow.exe` e o arquivo `portable`: os dados ficam em `data`, ao lado do programa (ADR 0006). As senhas ficam no cofre do Windows e não acompanham a pasta. Pen drive, rede e pastas sincronizadas continuam recusados, pelo risco ao banco. No Linux, o AppImage já roda sem instalar, com os dados na pasta do usuário.

## Assinatura do Windows
Bloqueada: exige um certificado pago em nome do usuário. O SmartScreen continua avisando.

## Aviso do servidor (IMAP IDLE)
Com o app aberto, uma conexão por conta IMAP espera o servidor avisar mudança na caixa de entrada e antecipa a sincronização. Servidor sem o recurso, ou conexão caída, cai na verificação de 15 em 15 minutos. As outras pastas esperam a sincronização.

## Acessibilidade
`scripts/acessibilidade.mjs` abre o app real com dados sintéticos e passa o axe-core (regras WCAG 2.2 A e AA e boas práticas) por todas as telas, nos temas claro e escuro das três cores, e anda com Tab conferindo a marca de foco. O axe-core não é dependência do projeto.

Corrigido: faltavam região principal e título de primeiro nível; níveis de título pulados; busca, lista e campos do endereço sem marca de foco; convites passados com contraste de 3,4:1; lista vazia anunciada como lista de opções.

**Limites:** a ferramenta não percebe tudo. Nenhum leitor de tela (Narrador, NVDA, TalkBack, Orca) foi usado, e as telas do Android não passaram pelo axe.

## Inventário
Cada release traz `TERCEIROS.md` e `SBOM.cdx.json` (CycloneDX 1.6), gerados por `scripts/licencas.py`.
