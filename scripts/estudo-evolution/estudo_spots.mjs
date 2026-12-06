// SPDX-License-Identifier: Apache-2.0
// SO LEITURA: atributos dos pontos de aposta da mesa da Evolution (onde clicar), sem clicar.
const base = 'http://127.0.0.1:9222';
const alvo = (await (await fetch(`${base}/json/list`)).json()).find((t) => t.type === 'iframe' && /frontend\/evo/.test(t.url));
const ws = new WebSocket(alvo.webSocketDebuggerUrl);
await new Promise((r, j) => { ws.onopen = r; ws.onerror = j; });
let id = 0; const pend = new Map(); const ctxs = [];
ws.onmessage = (m) => { const d = JSON.parse(m.data); if (d.method === 'Runtime.executionContextCreated') ctxs.push(d.params.context); if (d.id && pend.has(d.id)) { pend.get(d.id)(d); pend.delete(d.id); } };
const send = (method, params = {}) => new Promise((r) => { const i = ++id; pend.set(i, r); ws.send(JSON.stringify({ id: i, method, params })); });
const expr = String.raw`(() => {
  const attrs = {};
  for (const e of document.querySelectorAll('*')) for (const a of e.attributes) if (/bet|spot/i.test(a.name)) { attrs[a.name] ??= new Set(); if (attrs[a.name].size < 60) attrs[a.name].add(a.value); }
  const out = {}; for (const k in attrs) out[k] = [...attrs[k]];
  const grid = document.querySelector('[data-role="perspective-betting-grid"]') || document.querySelector('[data-role="standard-container"]');
  const amostra = grid ? [...grid.querySelectorAll('*')].filter((e) => /^(1st|2nd|3rd|1-18|19-36|EVEN|ODD|2 ?to ?1|2:1)/i.test((e.textContent||'').trim()) && e.children.length < 3).slice(0, 12)
     .map((e) => ({ tag: e.tagName, txt: e.textContent.trim().slice(0, 20), attrs: [...e.attributes].map((a) => a.name + '=' + a.value.slice(0, 40)).join(' '), pai: [...(e.parentElement?.attributes||[])].map((a) => a.name + '=' + a.value.slice(0, 40)).join(' ') })) : [];
  const rn = [...document.querySelectorAll('[data-role="recent-number"]')].map((e) => e.textContent.trim());
  return { attrs: out, amostra, recentes: rn, estado: document.querySelector('[data-role="traffic-light-text"]')?.textContent };
})()`;
await send('Runtime.enable'); await new Promise((r) => setTimeout(r, 800));
let melhor = null;
for (const c of ctxs) {
  const n = (await send('Runtime.evaluate', { expression: 'document.querySelectorAll("[data-role]").length', contextId: c.id, returnByValue: true })).result?.result?.value ?? 0;
  if (!melhor || n > melhor.n) melhor = { id: c.id, n, nome: c.name, frame: c.auxData?.frameId };
}
const r = await send('Runtime.evaluate', { expression: expr, contextId: melhor.id, returnByValue: true });
console.log(JSON.stringify({ ctx: melhor, ...(r.result?.result?.value ?? { erro: r.result }) }));
ws.close();
