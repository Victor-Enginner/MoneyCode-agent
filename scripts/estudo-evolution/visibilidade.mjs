// SPDX-License-Identifier: Apache-2.0
// Le document.visibilityState das paginas de mesa no Chrome dedicado. Opcional: --frente=<trecho da url> traz a aba para a frente.
const base = 'http://127.0.0.1:9222';
const frente = process.argv.find((a) => a.startsWith('--frente='))?.slice(9);
const alvos = (await (await fetch(`${base}/json/list`)).json()).filter((t) => t.type === 'page' && /jogatudo/.test(t.url));
for (const t of alvos) {
  const ws = new WebSocket(t.webSocketDebuggerUrl);
  await new Promise((r, j) => { ws.onopen = r; ws.onerror = j; });
  let id = 0; const pend = new Map();
  ws.onmessage = (m) => { const d = JSON.parse(m.data); if (d.id && pend.has(d.id)) { pend.get(d.id)(d); pend.delete(d.id); } };
  const send = (method, params = {}) => new Promise((r) => { const i = ++id; pend.set(i, r); ws.send(JSON.stringify({ id: i, method, params })); });
  if (frente && t.url.includes(frente)) await send('Page.bringToFront');
  const v = await send('Runtime.evaluate', { expression: 'document.visibilityState + " foco=" + document.hasFocus()', returnByValue: true });
  console.log(t.url.split('/game/')[1], '=>', v.result?.result?.value);
  ws.close();
}
