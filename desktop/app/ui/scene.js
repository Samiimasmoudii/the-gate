// The "Show inside" scene: CSS 3D shapes, pipes and camera maths.
const U = 58, ORANGE = '#ff9a3c', YELLOW = '#f7d046';
const PAL = {
  idle: { top: '#6a9bff', a: '#3366e0', b: '#2552c4', edge: 'rgba(190,215,255,.85)' },
  build: { top: '#ffb366', a: '#ee8a2e', b: '#c8691d', edge: '#ffe0bd' },
  wait: { top: '#4a4426', a: '#2a2716', b: '#201e12', edge: YELLOW }
};
const svgUrl = (s) => `url("data:image/svg+xml;utf8,${encodeURIComponent(s)}")`;
const SHIELD = (fill, line) => svgUrl(`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 30 36"><path d="M15 1 29 6v11c0 9-6 15-14 18C7 32 1 26 1 17V6Z" fill="${fill}" stroke="${line}" stroke-width="1.5"/><circle cx="15" cy="15" r="3.2" fill="${line}"/><path d="M13.6 17h2.8l.8 7h-4.4Z" fill="${line}"/></svg>`);
const CLOUD = (fill, line) => svgUrl(`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 30"><path d="M11 28a9 9 0 0 1-1-18 12 12 0 0 1 22-4 10 10 0 0 1 9 11 6 6 0 0 1-1 11Z" fill="${fill}" stroke="${line}" stroke-width="1.5"/></svg>`);
// Kinds without a model of their own: a plinth with its symbol standing over it. Drawn on a 32 by 32 grid.
const ICONS = {
  docs: 'M8 4h11l5 5v19H8ZM19 4v5h5M12 15h8M12 19h8M12 23h5',
  lab: 'M12 4h8M14 4v8L7 25q-1 3 2 3h14q3 0 2-3L18 12V4M10 20h12',
  mic: 'M12 8a4 4 0 0 1 8 0v7a4 4 0 0 1-8 0ZM8 15a8 8 0 0 0 16 0M16 23v5M11 28h10',
  robot: 'M7 11h18v15H7ZM16 11V6M14 5a2 2 0 1 0 4 0a2 2 0 1 0-4 0M12 17v2M20 17v2M12 22h8M4 16v6M28 16v6',
  clock: 'M4 16a12 12 0 1 0 24 0a12 12 0 1 0-24 0M16 9v7l5 3',
  chip: 'M9 9h14v14H9ZM13 13h6v6h-6ZM12 4v5M20 4v5M12 23v5M20 23v5M4 12h5M4 20h5M23 12h5M23 20h5',
  game: 'M10 10h12q7 0 7 9q0 7-5 6l-4-4h-8l-4 4q-5 1-5-6q0-9 7-9ZM10 14v5M8 16.5h5M21 15h.5M23 18h.5',
  brush: 'M27 5 14 18M11 19q4 0 4 4q-2 6-11 5q4-2 3-5q0-4 4-4Z',
  lens: 'M5 13a8 8 0 1 0 16 0a8 8 0 1 0-16 0M19 19l8 8',
  bell: 'M8 23v-8a8 8 0 0 1 16 0v8l3 2H5ZM13 28h6',
  calendar: 'M5 7h22v20H5ZM5 13h22M11 4v6M21 4v6M10 18h3M19 18h3M10 23h3',
  chart: 'M5 27h22M8 27V18M15 27V8M22 27v-13',
  crate: 'M5 9l11-5 11 5v14l-11 5-11-5ZM5 9l11 5 11-5M16 14v14'
};
const ICON = (kind, line) => svgUrl(`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32" fill="none" stroke="${line}" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="${ICONS[kind]}"/></svg>`);
// Camera maths, the same order as the CSS transform on the world
function camProj(cam, k, vw, vh) {
  const d = 1100, s = cam.zoom * k, cy = Math.cos((cam.yaw * Math.PI) / 180), sy = Math.sin((cam.yaw * Math.PI) / 180), cp = Math.cos((cam.pitch * Math.PI) / 180), sp = Math.sin((cam.pitch * Math.PI) / 180);
  return (x, y, z) => {
    const px = x - cam.tx, py = y - cam.ty, x1 = px * cy - py * sy, y1 = px * sy + py * cy;
    const y2 = y1 * cp - z * sp, z2 = y1 * sp + z * cp, f = d / (d - z2 * s);
    return [vw / 2 + x1 * s * f, vh / 2 + (y2 * s + 20) * f];
  };
}
function partPos(map) {
  const L = map.layers.length, FW = 8 * U, FD = L * 2 * U, pos = {};
  map.layers.forEach((_, i) => { const ps = map.parts.filter((p) => p.layer === i); ps.forEach((p, j) => { pos[p.id] = { x: -FW / 2 + ((j + 0.5) * FW) / ps.length, y: -FD / 2 + (i * 2 + 1) * U }; }); });
  return pos;
}
const CAM = { yaw: -32, pitch: 58, zoom: 1, tx: 0, ty: 0 };
function build3d(map, touch, sel, cam, play, onPick) {
  const L = map.layers.length, FW = 8 * U, FD = L * 2 * U, els = [], tops = {};
  const st = (id) => (touch && touch.build.includes(id) ? 'build' : touch && touch.wait.includes(id) ? 'wait' : 'idle');
  const A = (name, dur, more = '') => `${name} ${dur} ${more} ${play}`;
  const face = (w, h, transform, bg, edge, extra = {}) => ({ style: { position: 'absolute', left: 0, top: 0, width: w, height: h, transformOrigin: '0 0', transform, background: bg, boxShadow: edge ? `inset 0 0 0 1px ${edge}` : 'none', ...extra } });
  const boxFaces = (w, d, h, z0, c, bgs = {}) => [
    face(w, h, `translate3d(${-w / 2}px,${-d / 2}px,${z0 + h}px) rotateX(-90deg)`, bgs.front || c.b, c.edge),
    face(d, h, `translate3d(${-w / 2}px,${-d / 2}px,${z0 + h}px) rotateZ(90deg) rotateX(-90deg)`, bgs.side || c.a, c.edge),
    face(d, h, `translate3d(${w / 2}px,${-d / 2}px,${z0 + h}px) rotateZ(90deg) rotateX(-90deg)`, bgs.side || c.a, c.edge),
    face(w, h, `translate3d(${-w / 2}px,${d / 2}px,${z0 + h}px) rotateX(-90deg)`, bgs.front || c.b, c.edge),
    face(w, d, `translate3d(${-w / 2}px,${-d / 2}px,${z0 + h}px)`, bgs.top || c.top, c.edge)
  ];
  const el = (x, y, faces, o = {}) => els.push({ style: { position: 'absolute', left: x, top: y, width: 0, height: 0, transformStyle: 'preserve-3d', ...o.style }, faces: faces.map((f) => ({ text: '', ...f })), pick: o.pick || (() => {}) });
  const bill = (x, y, z, faces, o = {}) => el(x, y, faces, { ...o, style: { transform: `translateZ(${z}px) rotateZ(${-cam.yaw}deg) rotateX(-90deg)`, transition: cam.drag ? 'none' : 'transform .9s cubic-bezier(.2,.8,.3,1)', ...(o.style || {}) } });
  const flat = (w, h, extra) => ({ style: { position: 'absolute', left: -w / 2, top: -h / 2, width: w, height: h, boxSizing: 'border-box', ...extra } });

  // Floor: dark glass slab, a faint grid, one band per layer
  const grid = 'linear-gradient(rgba(120,160,255,.09) 1px, transparent 1px) 0 0/29px 29px, linear-gradient(90deg, rgba(120,160,255,.09) 1px, transparent 1px) 0 0/29px 29px';
  const floor = boxFaces(FW, FD, 12, -12, { top: `${grid}, rgba(6,9,20,.92)`, a: 'rgba(14,18,34,.96)', b: 'rgba(10,13,26,.96)', edge: 'rgba(120,165,255,.35)' });
  map.layers.forEach((_, i) => floor.push(face(FW - 16, 2 * U - 12, `translate3d(${-FW / 2 + 8}px,${-FD / 2 + i * 2 * U + 6}px,.5px)`, i % 2 ? 'rgba(255,154,60,.035)' : 'rgba(120,165,255,.05)', 'rgba(255,255,255,.06)', { borderRadius: 8 })));
  el(0, 0, floor);

  const pos = partPos(map);

  // Pipes on the floor; pulses run along all of them, orange and fast where work is happening
  const pipes = [];
  map.links.forEach(([a, b], k) => {
    const P1 = pos[a], P2 = pos[b], hot = st(a) !== 'idle' || st(b) !== 'idle', ym = P1.y === P2.y ? P1.y : (P1.y + P2.y) / 2 + ((k % 3) - 1) * 8;
    const pts = P1.y === P2.y ? [[P1.x, P1.y], [P2.x, P2.y]] : [[P1.x, P1.y], [P1.x, ym], [P2.x, ym], [P2.x, P2.y]];
    for (let i = 0; i < pts.length - 1; i++) {
      const [x1, y1] = pts[i], [x2, y2] = pts[i + 1], horiz = y1 === y2, len = Math.abs(horiz ? x2 - x1 : y2 - y1);
      if (len < 1) continue;
      const bg = `repeating-linear-gradient(${horiz ? 90 : 180}deg, ${hot ? 'rgba(255,154,60,.18) 0 24px, #ffc285 24px 34px' : 'rgba(0,0,0,.55) 0 30px, rgba(130,175,255,.6) 30px 34px'}, ${hot ? 'rgba(255,154,60,.18)' : 'rgba(0,0,0,.55)'} 34px 36px)`;
      const back = horiz ? x2 < x1 : y2 < y1;
      pipes.push(face(horiz ? len : 4, horiz ? 4 : len, `translate3d(${(horiz ? Math.min(x1, x2) : x1 - 2).toFixed(1)}px,${(horiz ? y1 - 2 : Math.min(y1, y2)).toFixed(1)}px,1px)`, bg, null,
        { borderRadius: 2, animation: A(horiz ? 'slide' : 'slidev', hot ? '.7s' : '2.6s', `linear infinite ${back ? 'reverse' : 'normal'}`) }));
    }
  });
  el(0, 0, pipes);

  const lead = touch && touch.agent ? touch.build[0] : null;
  map.parts.forEach((p, i) => {
    const { x, y } = pos[p.id], s = st(p.id), c = PAL[s], pick = () => onPick(i), rise = { animation: A('risez', '.8s', `cubic-bezier(.2,.8,.3,1) ${0.2 + i * 0.07}s both`) };
    let top = 30;
    if (s === 'build') el(x, y, [flat(70, 70, { borderRadius: '50%', background: 'radial-gradient(rgba(255,154,60,.55), transparent 70%)', animation: A('breathe', '1.8s', 'ease-in-out infinite') })], { style: { transform: 'translateZ(1.5px)' } });
    if (s === 'wait') el(x, y, [flat(52, 52, { borderRadius: '50%', border: `2px solid ${YELLOW}`, animation: A('ring', '2.2s', `ease-out ${-i * 0.3}s infinite`) })], { style: { transform: 'translateZ(1.5px)' } });
    if (i === sel) el(x, y, [flat(74, 74, { borderRadius: '50%', border: '1.5px dashed rgba(255,255,255,.85)', animation: A('turn', '10s', 'linear infinite') })], { style: { transform: 'translateZ(2px)' } });
    const stripes = `repeating-linear-gradient(0deg, transparent 0 6px, rgba(255,255,255,.08) 6px 7px), ${c.b}`;
    if (s === 'build' && (p.kind === 'server' || p.kind === 'screen' || p.kind === 'vault')) {
      // Being built: the part is a stack of small boxes and one box keeps lifting out and dropping back
      const m = 13, g = 3, o = (m + g) / 2;
      [[-1, -1, 0], [1, -1, 0], [-1, 1, 0], [1, 1, 0], [-1, -1, 1], [1, -1, 1], [-1, 1, 1]].forEach(([dx, dy, dz], q) => el(x + dx * o, y + dy * o, boxFaces(m, m, m, dz * (m + g), c), { pick, style: { ...rise, animation: A('risez', '.6s', `cubic-bezier(.2,.8,.3,1) ${0.2 + q * 0.06}s both`) } }));
      el(x + o, y + o, boxFaces(m, m, m, m + g, { ...c, top: '#fff2e0' }), { pick, style: { animation: A('lift', '2.8s', 'ease-in-out 1s infinite') } });
      top = 2 * m + g + 6;
    } else if (p.kind === 'server') {
      el(x, y, boxFaces(30, 30, 28, 0, c, { front: stripes, side: stripes }), { pick, style: rise });
      el(x, y, [0, 1].map((k) => face(4, 4, `translate3d(${8 - k * 7}px,15.6px,${20 - k * 6}px) rotateX(-90deg)`, k && s === 'idle' ? AMBER : GREEN, null, { borderRadius: 2, animation: A('blink', (1.1 + k * 0.5) + 's', `steps(2) ${-(i * 0.37)}s infinite`) })), { pick, style: rise });
      top = 28;
    } else if (p.kind === 'db') {
      const r = 15, h = 32, N = 12, fw = 2 * r * Math.sin(Math.PI / N) + 0.6, rc = r * Math.cos(Math.PI / N);
      const sides = Array.from({ length: N }, (_, q) => face(fw, h, `rotateZ(${(q * 360) / N}deg) translate3d(${-fw / 2}px,${rc}px,${h}px) rotateX(-90deg)`, q % 2 ? c.a : c.b, null));
      [10, 21].forEach((z) => sides.push(flat(2 * r + 1, 2 * r + 1, { borderRadius: '50%', border: `1.5px solid ${c.edge}`, transform: `translateZ(${z}px)` })));
      sides.push(flat(2 * r, 2 * r, { borderRadius: '50%', background: c.top, boxShadow: `inset 0 0 0 1px ${c.edge}`, transform: `translateZ(${h}px)` }));
      el(x, y, sides, { pick, style: rise });
      el(x, y, [flat(2 * r + 3, 2 * r + 3, { borderRadius: '50%', border: `2px solid ${s === 'idle' ? '#9cc0ff' : ORANGE}`, boxShadow: `0 0 10px ${s === 'idle' ? '#5b93ff' : ORANGE}` })], { style: { animation: A('scanz', s === 'idle' ? '3.6s' : '1.4s', `ease-in-out ${-i * 0.5}s infinite`) } });
      top = h;
    } else if (p.kind === 'store') {
      const w = 40, d = 30, h = 18, rh = 12, Ls = Math.hypot(d / 2, rh), ang = (Math.atan2(rh, d / 2) * 180) / Math.PI;
      const f = boxFaces(w, d, h, 0, c);
      f.push(face(w, Ls, `translate3d(${-w / 2}px,0px,${h + rh}px) rotateX(${-ang}deg)`, c.top, c.edge));
      f.push(face(w, Ls, `translate3d(${-w / 2}px,0px,${h + rh}px) rotateX(${ang - 180}deg)`, c.a, c.edge));
      [-1, 1].forEach((sd) => f.push(face(d, rh, `translate3d(${(sd * w) / 2}px,${-d / 2}px,${h + rh}px) rotateZ(90deg) rotateX(-90deg)`, c.b, null, { clipPath: 'polygon(50% 0,100% 100%,0 100%)' })));
      f.push(face(10, 11, `translate3d(-5px,${d / 2 + 0.6}px,11px) rotateX(-90deg)`, '#05070f', null, { boxShadow: `inset 0 2px 0 ${ORANGE}`, animation: A('breathe', '2.6s', `ease-in-out ${-i}s infinite`) }));
      el(x, y, f, { pick, style: rise });
      top = h + rh;
    } else if (p.kind === 'vault') {
      el(x, y, boxFaces(28, 28, 26, 0, c), { pick, style: rise });
      el(x, y, [flat(14, 14, { borderRadius: '50%', border: `2px dashed ${s === 'idle' ? '#cfe0ff' : ORANGE}`, animation: A('turn', '5s', 'linear infinite') })], { style: { transform: 'translate3d(0px,14.6px,13px) rotateX(-90deg)' } });
      top = 26;
    } else if (p.kind === 'shield') {
      el(x, y, boxFaces(22, 22, 5, 0, c), { pick, style: rise });
      const fill = s === 'build' ? '#ee8a2e' : s === 'wait' ? '#2a2716' : '#3366e0', line = s === 'idle' ? '#9cc0ff' : s === 'wait' ? YELLOW : '#ffe0bd';
      bill(x, y, 5, [
        { style: { position: 'absolute', left: -15, top: -36, width: 30, height: 36, background: `${SHIELD('none', line)} center/contain no-repeat`, transformOrigin: '50% 50%', animation: A('ring', '2.6s', `ease-out ${-i * 0.4}s infinite`) } },
        { style: { position: 'absolute', left: -15, top: -36, width: 30, height: 36, background: `${SHIELD(fill, line)} center/contain no-repeat`, animation: A('bob', '3.2s', `ease-in-out ${-i * 0.4}s infinite`) } }
      ], { pick });
      top = 40;
    } else if (p.kind === 'cloud') {
      el(x, y, [flat(40, 40, { borderRadius: '50%', border: '1.5px dashed rgba(150,190,255,.55)', animation: A('turn', '14s', 'linear infinite') })], { style: { transform: 'translateZ(1.5px)' } });
      bill(x, y, 22, [{ style: { position: 'absolute', left: -21, top: -26, width: 42, height: 26, background: `${CLOUD(s === 'idle' ? '#cfd8ea' : ORANGE, s === 'idle' ? '#ffffff' : '#ffe0bd')} center/contain no-repeat`, animation: A('bob', '4s', `ease-in-out ${-i * 0.6}s infinite`) } }], { pick });
      top = 46;
    } else if (ICONS[p.kind]) {
      el(x, y, boxFaces(30, 30, 7, 0, c), { pick, style: rise });
      bill(x, y, 9, [{ style: { position: 'absolute', left: -17, top: -34, width: 34, height: 34, background: `${ICON(p.kind, s === 'idle' ? '#cfe0ff' : s === 'wait' ? YELLOW : '#ffe0bd')} center/contain no-repeat`, filter: `drop-shadow(0 0 4px ${s === 'idle' ? '#5b93ff' : ORANGE})`, animation: A('bob', '3.4s', `ease-in-out ${-i * 0.5}s infinite`) } }], { pick });
      top = 44;
    } else {
      const scr = `linear-gradient(transparent 44%, ${s === 'idle' ? 'rgba(140,180,255,.55)' : 'rgba(255,180,102,.75)'} 50%, transparent 56%) 0 0/100% 100% no-repeat, repeating-linear-gradient(0deg, transparent 0 5px, rgba(140,180,255,.28) 5px 6px), #05070f`;
      const f = [...boxFaces(24, 14, 3, 0, c), ...boxFaces(3, 3, 9, 3, c)];
      boxFaces(38, 4, 24, 12, c, { front: scr }).forEach((q) => f.push(q));
      f.forEach((q) => { if (q.style.background === scr) q.style.animation = A('scan2', s === 'idle' ? '3.4s' : '1.4s', `linear ${-i * 0.5}s infinite`); });
      el(x, y, f, { pick, style: rise });
      top = 36;
    }
    tops[p.id] = top;
    if (p.id === lead) bill(x, y, top + 30, [
      { style: { position: 'absolute', left: -0.5, top: 6, width: 1, height: 24, background: `repeating-linear-gradient(180deg, ${ORANGE} 0 3px, transparent 3px 6px)`, opacity: 0.8 } },
      { style: { position: 'absolute', left: -7, top: -7, width: 14, height: 14, borderRadius: '50%', background: `radial-gradient(#fff2e0, ${ORANGE} 60%)`, boxShadow: `0 0 16px ${ORANGE}`, animation: A('bob', '2.2s', 'ease-in-out infinite') } }
    ]);
    if (i === sel) bill(x, y, top + (p.id === lead ? 52 : 18), [{ style: { position: 'absolute', left: -100 / cam.zoom, top: -22 / cam.zoom, width: 200 / cam.zoom, textAlign: 'center', font: `600 ${(12 / cam.zoom).toFixed(1)}px/1.35 Inter, system-ui, sans-serif`, color: '#fff', textShadow: '0 1px 4px #000' }, text: p.name }]);
  });
  return { els, pos, tops };
}
