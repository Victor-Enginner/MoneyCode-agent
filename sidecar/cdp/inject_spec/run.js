// SPDX-License-Identifier: Apache-2.0
// Verifica que o observer (inject.js) só se instala na Playtech e nunca nas abas da Evolution.
// Uso: node sidecar/cdp/inject_spec/run.js
const fs = require('fs');
const path = require('path');
const vm = require('vm');

const src = fs.readFileSync(path.join(__dirname, '..', 'inject.js'), 'utf8');

function instala(href) {
  const window = { WebSocket: function () {}, __emit: () => {} };
  const ctx = {
    window,
    location: { href },
    document: { body: null, querySelectorAll: () => [], querySelector: () => null, addEventListener() {} },
    MutationObserver: function () { return { observe() {}, disconnect() {} }; },
    setInterval: () => 0, setTimeout: () => 0, clearInterval() {}, clearTimeout() {},
    console,
  };
  window.location = ctx.location;
  window.document = ctx.document;
  try { vm.runInNewContext(src, ctx); } catch (_) { /* DOM mínimo: só importa se instalou */ }
  return window.__monster_injected === true;
}

const casos = [
  ['https://p9801.rtxxx.xyz/livedistributed/26.11.3.1/js/entry.js?game=rol', true],
  ['https://www.jogatudo.com/pt-BR/game/playtech-brasileira.roleta-brasileira', true],
  ['https://igaming-rgs.xyz/play/abc?lang=pt', true],
  ['https://ev9716.rtxxx.xyz/frontend/evo/r2/?s=x#provider=evolution', false],
  ['https://www.jogatudo.com/pt-BR/game/evolution-live.immersive-roulette', false],
  ['https://x.evo-games.com/frontend/', false],
];

let falhas = 0;
for (const [href, esperado] of casos) {
  const got = instala(href);
  const ok = got === esperado;
  if (!ok) falhas++;
  console.log((ok ? 'ok   ' : 'FAIL ') + 'instala=' + got + ' (esperado ' + esperado + ') ' + href.slice(0, 70));
}
console.log(falhas === 0 ? '\nINJECT_SPEC_OK' : '\nINJECT_SPEC_FAILED: ' + falhas);
process.exit(falhas === 0 ? 0 : 1);
