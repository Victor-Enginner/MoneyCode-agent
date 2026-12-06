// SPDX-License-Identifier: Apache-2.0
// SO LEITURA: mapeia linha das colunas por posicao e acompanha estado da rodada + resultados por N segundos.
const base = 'http://127.0.0.1:9222';
const segundos = Number(process.argv[2] || 100);
const alvo = (await (await fetch(`${base}/json/list`)).json()).find((t) => t.type === 'iframe' && /frontend\/evo/.test(t.url));
const ws = new WebSocket(alvo.webSocketDebuggerUrl);
await new Promise((r, j) => { ws.onopen = r; ws.onerror = j; });
let id = 0; const pend = new Map(); const ctxs = [];
ws.onmessage = (m) => { const d = JSON.parse(m.data); if (d.method === 'Runtime.executionContextCreated') ctxs.push(d.params.context); if (d.id && pend.has(d.id)) { pend.get(d.id)(d); pend.delete(d.id); } };
const send = (method, params = {}) => new Promise((r) => { const i = ++id; pend.set(i, r); ws.send(JSON.stringify({ id: i, method, params })); });
await send('Runtime.enable'); await new Promise((r) => setTimeout(r, 800));
let ctx = null, best = -1;
for (const c of ctxs) { const n = (await send('Runtime.evaluate', { expression: 'document.querySelectorAll("[data-role]").length', contextId: c.id, returnByValue: true })).result?.result?.value ?? 0; if (n > best) { best = n; ctx = c.id; } }
const ev = async (e) => (await send('Runtime.evaluate', { expression: e, contextId: ctx, returnByValue: true })).result?.result?.value;
const mapa = await ev(String.raw`(() => {
  const out = [];
  for (const g of document.querySelectorAll('[data-role="base-grid"], [data-role="standard-container"], [data-role="perspective-betting-grid"]')) {
    const y = (s) => { const e = g.querySelector('[data-bet-spot-id="' + s + '"]'); if (!e) return null; const r = e.getBoundingClientRect(); return [Math.round(r.left + r.width/2), Math.round(r.top + r.height/2)]; };
    const o = { grid: g.getAttribute('data-role') };
    for (const k of ['top2to1','middle2to1','bottom2to1','1','2','3','4','5','6','34','35','36']) o[k] = y(k);
    out.push(o);
  }
  return out;
})()`);
console.log(JSON.stringify(mapa, null, 0));
ws.close();
