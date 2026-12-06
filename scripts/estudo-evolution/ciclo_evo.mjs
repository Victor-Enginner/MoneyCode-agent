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
  const c = (s) => { const e = document.querySelector('[data-bet-spot-id="' + s + '"]'); if (!e) return null; const r = e.getBoundingClientRect(); return Math.round(r.top + r.height / 2); };
  const linhas = {}; for (const k of ['top2to1','middle2to1','bottom2to1']) linhas[k] = c(k);
  const nums = {}; for (const n of [1,2,3,34,35,36]) nums[n] = c(String(n));
  return { linhas, nums };
})()`);
console.log('MAPA', JSON.stringify(mapa));
const ler = `(() => ({ estado: (document.querySelector('[data-role="traffic-light-text"]')?.textContent || '').trim(),
  timer: (document.querySelector('[data-role="timer-content"]')?.textContent || '').trim(),
  ultimo: (document.querySelector('[data-role="recent-number"]')?.textContent || '').trim(),
  saldo: (document.querySelector('[data-role="balance-label-value"]')?.textContent || '').replace(/[\u2066-\u2069]/g, ''),
  bilhete: (document.querySelector('[data-role="total-bet-label-value"]')?.textContent || '').replace(/[\u2066-\u2069]/g, '') }))()`;
let prev = ''; const t0 = Date.now();
while (Date.now() - t0 < segundos * 1000) {
  const s = await ev(ler);
  const chave = `${s.estado}|${s.ultimo}|${s.saldo}|${s.bilhete}`;
  if (chave !== prev) { console.log(((Date.now() - t0) / 1000).toFixed(1).padStart(6) + 's', JSON.stringify(s)); prev = chave; }
  await new Promise((r) => setTimeout(r, 250));
}
ws.close();
