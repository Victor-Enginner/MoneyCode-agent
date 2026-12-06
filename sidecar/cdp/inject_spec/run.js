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

// Fita que salta mais de 6 giros: o observer ressincroniza e volta a ver o giro seguinte.
// Antes ele congelava na fita velha e nunca mais emitia giro (06/12, 05:55).
function simulaFita(mini) {
  const emitidos = [];
  let tick = null;
  let fita = [];
  // mini: mesa pequena da noite de 06/12 — dígito único com 3 px de largura, número com 5 px de altura.
  const folhas = () => fita.map((n, i) => ({
    children: [], textContent: String(n),
    getBoundingClientRect: () => (mini
      ? { left: 300 + i * 9, top: 250, width: n < 10 ? 3 : 5, height: 5 }
      : { left: 100 + i * 20, top: 500, width: 16, height: 16 }),
  }));
  const host = { querySelectorAll: () => folhas() };
  const window = { WebSocket: function () {}, innerWidth: 900, innerHeight: 600, __emit: (j) => emitidos.push(JSON.parse(j)) };
  const ctx = {
    window,
    location: { href: 'https://p9801.rtxxx.xyz/livedistributed/x/js/entry.js?game=rol' },
    document: {
      body: { innerText: 'PLACE YOUR BETS', querySelectorAll: () => [] },
      querySelectorAll: () => [],
      querySelector: (sel) => (/history/.test(sel) ? host : null),
      addEventListener() {},
    },
    MutationObserver: function () { return { observe() {}, disconnect() {} }; },
    setInterval: (fn) => { tick = fn; return 1; }, setTimeout: () => 0, clearInterval() {}, clearTimeout() {},
    btoa: (x) => x, console,
  };
  window.location = ctx.location;
  window.document = ctx.document;
  vm.runInNewContext(src, ctx);
  return (nova) => { fita = nova; emitidos.length = 0; tick(); return emitidos.filter((e) => e.t === 'spin').map((e) => e.n); };
}
{
  const passo = simulaFita();
  const A = [11, 12, 26, 15, 18, 12, 19, 0, 5, 19, 21, 32];
  const B = [32, 26, 8, 3, 28, 18, 35, 24, 29, 11, 12, 26];
  const etapas = [
    ['base', A, []],
    ['um giro novo', [7, ...A.slice(0, 11)], [7]],
    ['salto de 9 giros', B, []],
    ['giro depois do salto', [4, ...B.slice(0, 11)], [4]],
  ];
  for (const [nome, fitaAgora, esperado] of etapas) {
    const got = passo(fitaAgora);
    const ok = JSON.stringify(got) === JSON.stringify(esperado);
    if (!ok) falhas++;
    console.log((ok ? 'ok   ' : 'FAIL ') + nome.padEnd(22) + ' emitiu=' + JSON.stringify(got) + ' (esperado ' + JSON.stringify(esperado) + ')');
  }
}

// Mesa pequena: dígitos únicos têm menos de 4 px de largura. Antes eram descartados, a fita chegava
// furada ([12 27 19 18 11 21 26] em vez de [12 9 3 8 27 19 18 11 2 21 26]) e o giro se perdia (~45% na noite de 06/12).
{
  const passo = simulaFita(true);
  const A = [12, 9, 3, 8, 27, 19, 18, 11, 2, 21, 26, 20];
  const etapas = [
    ['mini base', A, []],
    ['mini giro de 1 dígito', [5, ...A.slice(0, 11)], [5]],
    ['mini giro de 2 dígitos', [35, 5, ...A.slice(0, 10)], [35]],
    ['mini zero', [0, 35, 5, ...A.slice(0, 9)], [0]],
  ];
  for (const [nome, fitaAgora, esperado] of etapas) {
    const got = passo(fitaAgora);
    const ok = JSON.stringify(got) === JSON.stringify(esperado);
    if (!ok) falhas++;
    console.log((ok ? 'ok   ' : 'FAIL ') + nome.padEnd(22) + ' emitiu=' + JSON.stringify(got) + ' (esperado ' + JSON.stringify(esperado) + ')');
  }
}

console.log(falhas === 0 ? '\nINJECT_SPEC_OK' : '\nINJECT_SPEC_FAILED: ' + falhas);
process.exit(falhas === 0 ? 0 : 1);
