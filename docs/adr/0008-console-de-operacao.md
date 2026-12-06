# ADR 0008: Console de Operação (React + Vite + Tailwind) servido pelo core

- **Status:** aceito (2026-12-06), decisão do operador ("painel novo primeiro", desenho em `docs/design/2026-12-06-console-multimesa.md`).

## Problema

O painel atual (`ui/live.html`) é um único HTML de ~1.250 linhas com JavaScript solto:
- não cresce para duas mesas;
- não tem tela de configuração;
- os LEDs de saúde eram fixos em "ok" (`crates/ui/src/lib.rs`), o que viola o §10 ("nenhum dado inventado").

## Decisão

- **App novo em `ui/console/`**, separado do `ui/src` antigo:

  | Peça | Por quê |
  |---|---|
  | React 19 + TypeScript | stack do §3 |
  | Vite | build estático, sem servidor Node em produção |
  | Tailwind CSS 4 (`@tailwindcss/vite`) | também previsto no §3; tokens do painel atual viram variáveis de tema |

- **Sem biblioteca de componentes, gráfico ou estado global.** São poucas telas, e cada dependência a mais é superfície de quebra num sistema que roda 24 h.
- **O core serve o build** (`ui/console/dist`) em `127.0.0.1:8791/console`, lendo do disco. Trocar o painel não exige recompilar nem parar o bot.
- **Dados só das APIs do core:**
  - `/api/tick` (4 Hz);
  - `/api/ajustes` (configuração, custo do ciclo e alcance da banca);
  - `/api/saude` (sondagem real a cada 5 s: sidecar, Chrome e último giro).

  O que não tem fonte aparece como `—`.
- **O painel antigo continua em `/`** até o Console ser aprovado em operação.

## Consequências

- **Build com Node** (`npm run build` em `ui/console`). `node_modules` e `dist` ficam fora do git.
- **Configuração única:** a aba Ajustes grava em `config/operacao.json` pelo core, sempre validada e com o Monte Carlo antes de trocar a ficha.
