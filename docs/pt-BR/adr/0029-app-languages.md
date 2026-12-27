<a href="../../adr/0029-app-languages.md"><img src="../../images/flag-us.svg" width="24" height="16" alt=""> English</a> &nbsp;·&nbsp; <a href="0029-app-languages.md"><img src="../../images/flag-br.svg" width="24" height="16" alt=""> <b>Português</b></a>

# ADR 0029 — Idiomas do aplicativo

Status: aceito em 2026-12-27. O usuário pediu inglês e espanhol e aprovou um instalador só, com a opção dentro do app.

## Contexto
Os textos estavam em português, escritos direto nas telas e em parte do backend.

## Instalador ou opção no app
| Opção | Avaliação |
|---|---|
| Um instalador por idioma | triplica os arquivos de cada versão e obriga a reinstalar para trocar de idioma |
| **Um instalador, opção dentro do app** | escolhido |

O instalador do Windows leva os três idiomas e segue o do Windows. Ele não decide o idioma do app.

## Como os textos são traduzidos
| Opção | Avaliação |
|---|---|
| Chaves inventadas (`settings.theme.title`) em três arquivos | as telas ficam difíceis de ler, e cada texto precisa de um nome |
| Biblioteca de i18n | mais uma dependência para o que cabe num arquivo curto |
| **O texto em português é a chave** | escolhido: a tela continua legível, e o TypeScript recusa texto sem tradução |

- `apps/desktop/src/lib/i18n.svelte.ts` tem `t()`, `count()` para singular e plural, e `known()` para textos que vêm do backend. Só o idioma em uso é carregado, sem rede.
- Trocar o idioma atualiza as telas na hora, sem reiniciar.
- Datas e números vêm do `Intl`, com a região do sistema quando é do mesmo idioma.
- "Igual ao sistema" é o padrão. Sistema em outro idioma recebe inglês.

## Backend
- **Os erros continuam em português** e a interface os traduz. Um teste lê o código Rust e falha se alguma mensagem não tiver tradução. Mensagem desconhecida aparece como veio, nunca vazia.
- **Textos fora da janela** (diálogos do sistema, notificações, página de login do Google, leia-me do backup, citação das respostas e prefixo de encaminhamento) usam `tr()` em `mailflow-core`. O idioma é um por processo, porque o app só tem um usuário por vez.
- **Marcadores já gravados**, como "Você" e "(sem assunto)", ficam no banco em português e são traduzidos na exibição. Isso evita migrar dados e reprocessar mensagens.

## Leitura de e-mails e pesquisa
O conteúdo dos e-mails nunca é traduzido. O app passou a reconhecer cabeçalhos de citação, despedidas e cargos em espanhol. A pesquisa aceita os operadores dos três idiomas a qualquer momento.

## Consequências
- Mudar um texto em português exige mudar a chave nos dois dicionários. A checagem de tipos aponta onde.
- Dois textos iguais em português e diferentes em outro idioma precisam de frases diferentes.
- Os logs e os comentários do código continuam em português.

## Evidência e limites
- Testes: mesmas chaves e variáveis nos idiomas, todo erro do backend coberto, nenhum texto sem uso, troca na hora.
- Telas conferidas nos três idiomas com dados fictícios, em 1280 e 900 pixels, com o axe-core e o teclado.
- **As traduções não foram revisadas por falantes nativos.** O instalador em cada idioma, o Linux e um celular Android estão em [PENDING_TESTS.md](../PENDING_TESTS.md).
