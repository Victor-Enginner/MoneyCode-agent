// Executa o resolvedor real extraído de sidecar/cdp/click.go contra o layout sintético.
const fs = require('fs');
const path = require('path');
const { buildLayout, makeEnv } = require('./layout');

const goSrc = fs.readFileSync(path.join(__dirname, '..', 'click.go'), 'utf8');
const start = goSrc.indexOf('js := fmt.Sprintf(`') + 'js := fmt.Sprintf(`'.length;
const end = goSrc.indexOf('`, string(targetJSON), fallbackX, fallbackY)');
const template = goSrc.slice(start, end);

const items = buildLayout();

async function resolve(target) {
  const emitted = makeEnv(items);
  const js = template
    .split('%s').join(JSON.stringify(target))
    .split('%d').join('0');
  await new Function('return ' + js)();
  const ev = emitted.filter((e) => e.t === 'click_resolved');
  if (ev.length !== 1) throw new Error('expected exactly one click_resolved, got ' + JSON.stringify(emitted));
  return ev[0];
}

const cases = [
  // Coluna 2 repetindo -> a entrada é nas colunas 1 e 3 (base e topo do pano).
  { target: 'col:1', x: 490, y: 186, how: '2to1-anchor' },
  { target: 'col:3', x: 490, y: 110, how: '2to1-anchor' },
  { target: 'col:2', x: 490, y: 148, how: '2to1-anchor' },
  { target: 'dozen:2', x: 390, y: 224, how: 'cloth-text' },
  { target: 'dozen:3', x: 480, y: 224, how: 'cloth-text' },
  { target: 'chip:10', x: 355, y: 300, how: 'rack' },
  { target: 'chip:5000', x: 635, y: 300, how: 'rack' },
  { target: 'even', x: 320, y: 262, how: 'cloth-text' },
  // Pleno: cai na casa do número na grade derivada das âncoras 2to1.
  { target: 'straight:17', x: 335, y: 148, how: 'cloth-number' },
  { target: 'straight:1', x: 237, y: 186, how: 'cloth-number' },
  { target: 'straight:36', x: 452, y: 110, how: 'cloth-number' },
];

(async () => {
  let failures = 0;
  for (const c of cases) {
    const got = await resolve(c.target);
    const ok = got.found && got.x === c.x && got.y === c.y && got.how === c.how;
    if (!ok) failures++;
    console.log(
      (ok ? 'ok   ' : 'FAIL ') + c.target.padEnd(9) +
      ' found=' + got.found + ' x=' + got.x + ' y=' + got.y + ' how=' + got.how +
      '  (esperado x=' + c.x + ' y=' + c.y + ' how=' + c.how + ')'
    );
  }

  // Sem âncoras do pano no DOM: o alvo sai NÃO resolvido (o sidecar aborta em vez de clicar às cegas).
  const elements = items.filter((it) => it.t !== '2to1');
  const emitted = [];
  global.window = { innerWidth: 1016, innerHeight: 326, __emit: (j) => emitted.push(JSON.parse(j)) };
  global.document = {
    body: { innerText: 'PLACE YOUR BETS' },
    querySelectorAll: () => elements.map((it) => ({
      textContent: it.t,
      children: [],
      getBoundingClientRect: () => ({
        left: it.x - it.w / 2, top: it.y - it.h / 2, width: it.w, height: it.h,
      }),
    })),
    querySelector: () => null,
  };
  const js = template.split('%s').join('"col:1"').split('%d').join('0');
  await new Function('return ' + js)();
  const got = emitted.filter((e) => e.t === 'click_resolved')[0];
  const okUnresolved = !got.found;
  if (!okUnresolved) failures++;
  console.log((okUnresolved ? 'ok   ' : 'FAIL ') + 'sem 2to1 -> found=' + got.found + ' how=' + got.how + ' (esperado found=false)');

  // Pleno inexistente no pano (grade sem o 0 neste layout): não resolve, o sidecar recusa.
  const semZero = await resolve('straight:0');
  const okZero = !semZero.found;
  if (!okZero) failures++;
  console.log((okZero ? 'ok   ' : 'FAIL ') + 'straight:0 -> found=' + semZero.found + ' how=' + semZero.how + ' (esperado found=false)');

  // Janela pequena (medido ao vivo em 06/12: viewport 883x442, rótulos 2to1 em y=315/337/358,
  // altura 17). O limiar fixo de 60 px descartava o pano e TODA entrada de coluna abortava.
  const resolveWith = async (els, target) => {
    const emitted2 = [];
    global.window = { innerWidth: 883, innerHeight: 442, __emit: (j) => emitted2.push(JSON.parse(j)) };
    global.document = {
      body: { innerText: 'PLACE YOUR BETS' },
      querySelectorAll: () => els.map((it) => ({
        textContent: it.t,
        children: [],
        getBoundingClientRect: () => ({
          left: it.x - it.w / 2, top: it.y - it.h / 2, width: it.w, height: it.h,
        }),
      })),
      querySelector: () => null,
    };
    const src = template.split('%s').join(JSON.stringify(target)).split('%d').join('0');
    await new Function('return ' + src)();
    return emitted2.filter((e) => e.t === 'click_resolved')[0];
  };
  const compacto = (ys) => [
    { t: '2to1', x: 603, y: ys[0], w: 10, h: 17 },
    { t: '2to1', x: 603, y: ys[1], w: 10, h: 17 },
    { t: '2to1', x: 603, y: ys[2], w: 10, h: 17 },
  ];
  for (const [target, y] of [['col:1', 358], ['col:2', 337], ['col:3', 315]]) {
    const got = await resolveWith(compacto([315, 337, 358]), target);
    const ok = got.found && got.x === 603 && got.y === y && got.how === '2to1-anchor';
    if (!ok) failures++;
    console.log((ok ? 'ok   ' : 'FAIL ') + 'janela pequena ' + target + ' -> found=' + got.found + ' x=' + got.x + ' y=' + got.y + ' (esperado 603,' + y + ')');
  }
  // Três rótulos amontoados ou desiguais não são o pano: continua recusando.
  for (const ys of [[315, 318, 358], [315, 322, 330]]) {
    const got = await resolveWith(compacto(ys), 'col:1');
    const ok = !got.found;
    if (!ok) failures++;
    console.log((ok ? 'ok   ' : 'FAIL ') + 'rótulos fora de grade ' + JSON.stringify(ys) + ' -> found=' + got.found + ' (esperado found=false)');
  }

  // Mesa mínima (noite de 06/12: iframe ~500x300, fichas em y=241, dúzias em y=220). As fileiras
  // 2to1 ficam a ~12 px uma da outra; a tolerância fixa de 12 px fundia duas fileiras numa só e
  // TODA entrada de coluna e de zero abortava (99 abortos em 10 h). A tolerância agora é do rótulo.
  const mini = [];
  const miniRows = { 1: 220, 2: 208, 3: 196 };
  for (const [col, y] of Object.entries(miniRows)) {
    mini.push({ t: '2to1', x: 310, y, w: 6, h: 10.6 });
    for (let k = 0; k < 12; k++) {
      const n = 3 * k + Number(col);
      mini.push({ t: String(n), x: 300 - (11 - k) * 18, y, w: 7, h: 8 });
    }
  }
  mini.push({ t: '0', x: 84, y: 208, w: 5, h: 8 });
  for (const [target, x, y] of [['col:1', 310, 220], ['col:2', 310, 208], ['col:3', 310, 196], ['straight:0', 84, 208], ['straight:17', 192, 208]]) {
    const got = await resolveWith(mini, target);
    const ok = got.found && got.x === x && got.y === y;
    if (!ok) failures++;
    console.log((ok ? 'ok   ' : 'FAIL ') + 'mesa mínima ' + target.padEnd(11) + ' -> found=' + got.found + ' x=' + got.x + ' y=' + got.y + ' how=' + got.how + ' (esperado ' + x + ',' + y + ')');
  }

  console.log(failures === 0 ? '\nRESOLVER_SPEC_OK' : '\nRESOLVER_SPEC_FAILED: ' + failures);
  process.exit(failures === 0 ? 0 : 1);
})();
