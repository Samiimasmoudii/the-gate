// What is on screen. A rewrite of the design's template.
const FONT = "Michroma, Inter, system-ui, sans-serif";
const dot = (extra) => h('span', { 'aria-hidden': 'true', style: { flex: 'none', width: 9, height: 9, borderRadius: '50%', boxSizing: 'border-box', ...extra } });
const icon = (size, box, d, width = 1.5) => h('svg', { 'aria-hidden': 'true', width: size, height: size, viewBox: box, fill: 'none', stroke: 'currentColor', 'stroke-width': width, 'stroke-linecap': 'round' }, h('path', { d }));
const LINE = 'border-top:1px solid rgba(143,184,255,.2)';
const HEADBTN = 'width:44px;height:44px;padding:0;border:0;background:none;color:#a9bde3;display:grid;place-items:center';
const PRIMARY = 'min-height:44px;padding:0 16px;border:0;border-radius:8px;background:#a9ccff;color:#05103a;font-weight:600';
const SECONDARY = 'min-height:44px;padding:0 16px;border:1px solid rgba(143,184,255,.5);border-radius:8px;background:none';

function view(gate, v) {
  return h('div', {
    onPointerMove: v.touch, onPointerDown: v.touch, onWheel: v.touch, onKeyDown: v.rootKeys,
    style: 'height:100vh;box-sizing:border-box;padding:0 24px 24px;background:#05103a;color:#e6eeff;font-family:Inter, system-ui, sans-serif;font-size:14px;line-height:20px;display:flex;flex-direction:column;overflow:' + (v.wide ? 'hidden' : 'auto')
  },
    header(gate, v),
    h('main', { ref: v.stageRef, style: v.stageStyle },
      v.wide && rings(),
      v.wide && h('div', { key: 'lines', 'aria-hidden': 'true', style: { position: 'absolute', inset: 0, pointerEvents: 'none', clipPath: v.around } }, v.lines.map((l, i) => pulse(v, l, i))),
      core(v),
      v.heard && h('div', { key: 'caption-' + v.heard.who, role: 'status', style: 'position:absolute;left:50%;top:50%;transform:translateX(-50%);margin-top:136px;width:460px;box-sizing:border-box;padding:8px 16px 10px;border-radius:12px;border:1px solid ' + (v.heard.reply ? 'rgba(255,154,60,.6)' : 'rgba(143,184,255,.45)') + ';background:' + (v.heard.reply ? 'rgba(40,22,8,.95)' : 'rgba(12,32,86,.95)') + ';text-align:center;font-size:15px;line-height:22px;z-index:6;animation:pop .3s ease-out both' },
        h('div', { style: 'font-size:13px;letter-spacing:.08em;text-transform:uppercase;opacity:.65;margin-bottom:2px' }, v.heard.who),
        h('div', { style: v.heard.hint ? 'opacity:.7;font-style:italic' : '' }, v.heard.text)),
      v.asking && askBox(v),
      v.box && taskBox(v),
      v.ghost && h('div', { 'aria-hidden': 'true', style: v.ghost }),
      v.panels.map((p) => panel(v, p)),
      v.guard && guardBar(v),
      v.inside && insideView(v),
      v.menu && menuBox(v)));
}

function header(gate, v) {
  const plain = 'min-height:44px;padding:0 10px;border:0;background:none;color:#a9bde3';
  return h('header', { 'data-comp': 'header', style: 'display:flex;flex-wrap:wrap;align-items:center;gap:4px 8px;padding:10px 0;position:relative;z-index:3' },
    h('h1', { style: { margin: 0, fontFamily: FONT, fontSize: 16, fontWeight: 400, lineHeight: '44px' } }, 'The Gate'),
    h('div', { style: 'display:flex;flex-wrap:wrap;gap:4px;margin-right:auto' },
      v.toggles.map((t) => h('button', { key: t.name, type: 'button', 'aria-pressed': String(t.on), onClick: t.flip, style: { minHeight: 44, padding: '0 8px', border: 0, background: 'none', display: 'flex', alignItems: 'center', gap: 6, color: t.ink } },
        dot({ width: 8, height: 8, border: '1.5px solid #8fb8ff', background: t.fill }), t.name))),
    // Over the screen, not in the row: a message that comes or goes must never move what you are about to press.
    h('div', { style: 'position:fixed;right:24px;bottom:24px;z-index:9;max-width:min(460px, calc(100vw - 48px));display:flex;align-items:center;gap:12px;color:#f7c566' + (v.message || v.undo ? ';padding:10px 16px;border:1px solid rgba(247,197,102,.6);border-radius:12px;background:#0c2056;box-shadow:0 10px 30px rgba(0,0,0,.5)' : '') },
      h('span', { role: 'status', style: 'min-width:0;overflow-wrap:anywhere' }, v.message || (v.undo ? v.undo.label : '')),
      v.undo && h('button', { key: 'undo', type: 'button', onClick: v.undo.run, style: SECONDARY + ';min-height:32px;color:#f7c566' }, 'Undo')),
    h('button', { type: 'button', onClick: v.voice.press, 'aria-label': v.voice.label || v.voice.text, style: plain + ';color:' + v.voice.ink }, v.voice.text),
    h('button', { type: 'button', onClick: v.textSize, 'aria-label': 'Text size: ' + v.size + '. Change it.', title: 'Text size: ' + v.size, style: plain }, { Normal: 'Aa', Large: 'Aa +', Larger: 'Aa ++' }[v.size]),
    h('button', { type: 'button', 'aria-label': 'Reset layout', title: 'Reset layout', onClick: v.reset, style: plain }, 'Reset'),
    h('span', { style: { display: 'flex', alignItems: 'center', gap: 8, color: v.liveInk } }, dot({ width: 8, height: 8, background: v.liveInk }), v.liveText),
    h('span', { title: v.keyHelp, style: 'color:#a9bde3;font-size:13px' }, v.keyHint),
    v.dataLabel && h('span', { style: 'color:#a9bde3' }, v.dataLabel));
}

function rings() {
  const ring = (r, o, dash) => h('circle', { r, 'stroke-opacity': o, 'stroke-dasharray': dash });
  return h('svg', { 'aria-hidden': 'true', viewBox: '-800 -800 1600 1600', style: 'position:absolute;left:50%;top:50%;width:1600px;height:1600px;margin:-800px 0 0 -800px;pointer-events:none', fill: 'none', stroke: '#2b5cc4' },
    ring(230, '.7'), ring(350, '.7', '2 10'), ring(480, '.6'), ring(620, '.6', '60 14'), ring(770, '.5'));
}

function pulse(v, l, i) {
  const flow = { animation: `flow ${v.beat} linear ${l.delay} infinite ${v.play}` };
  return h('svg', { key: 'line' + i, 'aria-hidden': 'true', style: 'position:absolute;inset:0;width:100%;height:100%;overflow:visible;pointer-events:none', fill: 'none', 'stroke-linecap': 'round', 'stroke-linejoin': 'round' },
    h('path', { d: l.d, stroke: '#3f78e8', 'stroke-opacity': '.22', 'stroke-width': 7 }),
    h('path', { d: l.d, stroke: '#5b93ff', 'stroke-opacity': '.75', 'stroke-width': 1.5 }),
    h('path', { d: l.d, pathLength: 100, stroke: '#8fbcff', 'stroke-opacity': '.35', 'stroke-width': 11, 'stroke-dasharray': '14 86', style: flow }),
    h('path', { d: l.d, pathLength: 100, stroke: '#eef6ff', 'stroke-width': 3, 'stroke-dasharray': '14 86', style: flow }),
    h('circle', { cx: l.x, cy: l.y, r: 4, fill: '#dcebff' }));
}

// What the voice is doing: bars while it listens, a spinning arc while it thinks, rings while it speaks.
function voiceRing(v) {
  if (v.voiceState === 'listening') return h('svg', { key: 'voice', 'aria-hidden': 'true', viewBox: '-140 -140 280 280', style: 'position:absolute;left:-25px;top:-25px;width:280px;height:280px;pointer-events:none' },
    Array.from({ length: 48 }, (_, i) => h('line', { x1: 0, y1: -120, x2: 0, y2: -134, stroke: '#ffb366', 'stroke-width': 3, 'stroke-linecap': 'round', transform: `rotate(${i * 7.5})`, style: { animation: `breathe ${0.5 + (i % 5) * 0.14}s ease-in-out ${-(i % 7) * 0.11}s infinite` } })));
  if (v.voiceState === 'thinking') return h('svg', { key: 'voice', 'aria-hidden': 'true', viewBox: '-140 -140 280 280', style: 'position:absolute;left:-25px;top:-25px;width:280px;height:280px;pointer-events:none;animation:turn 1.1s linear infinite' },
    h('circle', { r: 126, fill: 'none', stroke: '#f7d046', 'stroke-width': 3, 'stroke-dasharray': '150 642', 'stroke-linecap': 'round' }));
  if (v.voiceState === 'speaking') return h('div', { key: 'voice', 'aria-hidden': 'true' }, [0, 1, 2].map((i) => h('div', { style: { position: 'absolute', inset: '14px', borderRadius: '50%', border: '2px solid #dcebff', opacity: 0, animation: `ripple 1.5s ease-out ${i * 0.5}s infinite` } })));
  return null;
}

function core(v) {
  // A longer name gets smaller letters and may take two lines.
  const name = v.coreName.toUpperCase(), size = name.length <= 8 ? 23 : name.length <= 11 ? 18 : 15;
  return h('section', { key: 'core', 'data-comp': 'core', 'aria-label': v.coreName + ' core', style: v.coreStyle },
    h('div', { 'aria-hidden': 'true', style: { position: 'absolute', inset: '0', borderRadius: '50%', border: '1.5px solid #8fbcff', opacity: 0, animation: `ripple ${v.beat} ease-out infinite ${v.play}` } }),
    h('svg', { 'aria-hidden': 'true', viewBox: '-115 -115 230 230', fill: 'none', style: { position: 'absolute', left: 0, top: 0, width: '100%', height: '100%', animation: `turn 60s linear infinite ${v.play}` } },
      h('circle', { r: 112, stroke: '#5b93ff', 'stroke-width': 5, 'stroke-dasharray': '1.5 8.27' }),
      h('circle', { r: 103, stroke: '#dcebff', 'stroke-width': 2, 'stroke-dasharray': '120 95.7' })),
    h('button', { type: 'button', 'aria-expanded': String(v.asking), 'aria-label': v.coreName + '. ' + v.coreText + '. Refresh and ask.', onClick: v.pressCore, style: 'position:absolute;inset:20px;padding:0;border-radius:50%;background:#0b1f52;border:1.5px solid #a9ccff;box-shadow:0 0 44px rgba(91,147,255,.6), inset 0 0 34px rgba(91,147,255,.5);display:flex;flex-direction:column;align-items:center;justify-content:center;gap:6px' },
      h('span', { style: { fontFamily: FONT, fontSize: size, lineHeight: '30px', maxWidth: 170, overflowWrap: 'anywhere', textAlign: 'center', color: '#fff', textShadow: '0 0 16px #6ea6ff' } }, name),
      h('span', { role: 'status', style: 'color:#c9dcff' }, v.coreText),
      v.voice.ink === AMBER && h('span', { style: 'color:' + AMBER + ';font-size:13px' }, v.voice.text)),
    voiceRing(v));
}

function askBox(v) {
  const a = v.answer;
  return h('section', { key: 'ask', role: 'dialog', 'data-overlay': 'ask', tabindex: '-1', 'aria-label': 'Ask ' + v.coreName, style: v.askStyle },
    v.askInput && h('div', {},
      h('label', { for: 'ask', style: 'display:block;margin-bottom:8px;font-weight:500' }, 'What do you want to do?'),
      h('div', { style: 'display:flex;gap:8px' },
        h('input', { id: 'ask', ref: v.focusRef, onInput: v.typeAsk, onKeyDown: v.askKeys, autocomplete: 'off', placeholder: 'Type a task or a question', style: 'flex:1;min-width:0;height:44px;box-sizing:border-box;padding:0 12px;border:1px solid #8fb8ff;border-radius:8px;background:#071645;color:#fff;font:inherit;font-size:15px' }),
        h('button', { type: 'button', 'aria-label': 'Speak', onClick: v.speak, style: 'flex:none;width:44px;height:44px;padding:0;border:1px solid rgba(143,184,255,.5);border-radius:8px;background:none;display:grid;place-items:center' },
          icon(18, '0 0 18 18', 'M6.5 4a2.5 2.5 0 0 1 5 0v4a2.5 2.5 0 0 1-5 0ZM3.5 8.5a5.5 5.5 0 0 0 11 0M9 14v2.5')),
        h('button', { type: 'button', onClick: v.sendAsk, style: 'flex:none;' + PRIMARY }, 'Ask')),
      h('button', { type: 'button', onClick: v.askNext, style: 'margin-top:4px;min-height:44px;padding:0;border:0;background:none;color:#a9ccff' }, 'What should I do next?')),
    v.askBusy && h('p', { role: 'status', style: 'margin:0;animation:blink 1.2s infinite' }, v.askBusy),
    a && h('div', {},
      h('p', { style: 'margin:0 0 6px;color:#a9bde3' }, a.question),
      h('p', { style: 'margin:0 0 6px;font-size:15px;line-height:22px' }, a.text),
      h('p', { style: 'margin:0 0 12px;font-size:13px;color:#a9bde3' }, a.read),
      h('div', { style: 'display:flex;flex-wrap:wrap;gap:8px' },
        h('button', { type: 'button', onClick: a.go, style: PRIMARY }, a.goLabel),
        h('button', { type: 'button', onClick: v.askAgain, style: SECONDARY }, 'Ask something else')),
      a.choices && a.choices.length > 0 && h('div', { style: 'display:flex;flex-wrap:wrap;gap:8px;margin-top:10px;align-items:center' },
        h('span', { style: 'font-size:13px;color:#a9bde3' }, 'Or start it in:'),
        a.choices.map((c) => h('button', { type: 'button', onClick: c.pick, style: SECONDARY }, c.label)))));
}

// Before an agent starts: where the work was left, and what you want done.
function taskBox(v) {
  const b = v.box;
  const part = (head, text) => text && h('div', { style: 'margin:0 0 10px' }, h('div', { style: 'font-size:13px;font-weight:600;color:#ffb366' }, head), h('p', { style: 'margin:2px 0 0;line-height:20px;overflow-wrap:anywhere;color:#cfe0ff' }, text));
  return h('section', { key: 'box-' + b.id, role: 'dialog', 'data-overlay': 'box', tabindex: '-1', 'aria-label': 'Start an agent: ' + b.name, style: b.style },
    h('h2', { style: { margin: '0 0 4px', fontFamily: FONT, fontSize: 13, fontWeight: 400, lineHeight: '20px', overflowWrap: 'anywhere' } }, b.name),
    h('p', { style: 'margin:0 0 12px;font-size:13px;color:#a9bde3;overflow-wrap:anywhere' }, b.cwd ? 'Runs in ' + b.cwd : 'Not in a project, so it asks before editing anything.'),
    part('Last asked', b.asked),
    b.ended && h('div', { style: 'margin:0 0 10px' }, h('div', { style: 'font-size:13px;font-weight:600;color:#ffb366' }, 'It ended'),
      h('div', { ref: b.endRef, tabindex: '0', style: 'margin-top:2px;max-height:140px;overflow:auto;white-space:pre-wrap;line-height:20px;overflow-wrap:anywhere;color:#cfe0ff' }, b.ended)),
    h('label', { for: 'task', style: 'display:block;margin-bottom:6px;font-weight:500' }, 'Task'),
    h('textarea', { id: 'task', ref: b.pending ? undefined : v.focusRef, rows: String(Math.min(5, Math.max(1, Math.ceil((b.task || '').length / 56)))), onInput: b.type, onKeyDown: b.keys, autocomplete: 'off', placeholder: 'What should the agent do?', style: 'width:100%;box-sizing:border-box;padding:11px 12px;border:1px solid #8fb8ff;border-radius:8px;background:#071645;color:#fff;font:inherit;font-size:15px;line-height:20px;resize:none;scrollbar-width:none' }, b.suggestion),
    h('div', { style: 'min-height:18px;margin:4px 0 10px;font-size:13px;color:#a9bde3' }, b.from ? 'Suggested from ' + b.from + '. Change it if it is not what you want.' : ''),
    h('div', { style: 'display:flex;flex-wrap:wrap;gap:8px' },
      h('button', { type: 'button', onClick: b.start, style: PRIMARY }, 'Start agent'),
      b.openChat && h('button', { type: 'button', onClick: b.openChat, style: SECONDARY }, 'Open the old chat'),
      h('button', { type: 'button', onClick: b.close, style: SECONDARY }, 'Cancel')));
}

function panel(v, p) {
  const drag = { onPointerMove: p.drag, onPointerUp: p.drop, onPointerCancel: p.cancel };
  return h('section', { key: p.id, 'data-comp': p.id, 'aria-label': p.name, style: p.style },
    h('div', { style: 'display:flex;align-items:center;flex:none;height:48px;padding:0 4px 0 18px' },
      h('h2', { style: { margin: 0, flex: 1, minWidth: 0, fontFamily: FONT, fontSize: 13, fontWeight: 400, lineHeight: '20px', whiteSpace: 'nowrap', overflow: 'hidden', textOverflow: 'ellipsis' } }, p.name),
      v.wide && h('button', { type: 'button', name: 'move', 'aria-label': p.moveLabel, title: 'Drag to move. The others make room.', onPointerDown: p.grab, ...drag, onKeyDown: p.keys, style: HEADBTN + ';cursor:grab;touch-action:none' },
        h('svg', { 'aria-hidden': 'true', width: 16, height: 16, viewBox: '0 0 16 16', fill: 'currentColor' }, [[5, 3], [11, 3], [5, 8], [11, 8], [5, 13], [11, 13]].map(([cx, cy]) => h('circle', { cx, cy, r: 1.4 })))),
      v.wide && h('button', { type: 'button', name: 'expand', 'aria-label': p.expandLabel, 'aria-expanded': String(p.open), onClick: p.expand, style: HEADBTN }, icon(16, '0 0 16 16', p.icon))),
    h('div', { class: 'scroll', onScroll: p.scroll, style: 'flex:1;min-height:0;overflow:auto;padding:0 18px 14px' },
      h('div', { ref: p.measure, style: 'display:flow-root' },
        p.isTasks && v.health.error && readError(v),
        p.isTasks && (v.tasks.length ? taskList(v, p) : !v.health.error && quiet('No agents are running.')),
        p.isRecent && recentList(v),
        p.isAlerts && (v.alerts.length ? alertList(v) : quiet('Nothing needs you.')),
        p.isStatus && statusList(v),
        p.isSync && jobView(v),
        p.isNote && noteView(v),
        p.isMeters && meterList(p),
        p.isTerm && h('div', { style: 'font-family:ui-monospace, monospace;font-size:13px;line-height:20px;padding-top:8px;' + LINE },
          v.termLines.map((x) => h('div', { style: { color: x.ink, whiteSpace: 'pre-wrap', overflowWrap: 'anywhere' } }, x.text))))),
    p.more && h('div', { 'aria-hidden': 'true', style: 'position:absolute;left:0;right:0;bottom:0;height:64px;pointer-events:none;background:linear-gradient(to bottom, rgba(40,92,220,0), rgba(46,102,240,.62) 70%, rgba(70,128,255,.85));-webkit-mask-image:linear-gradient(to bottom, transparent, #000 60%);mask-image:linear-gradient(to bottom, transparent, #000 60%)' }),
    p.canSize && h('button', { type: 'button', tabindex: '-1', 'aria-label': p.sizeLabel, title: 'Drag to resize', onPointerDown: p.sizeGrab, ...drag, style: 'position:absolute;right:0;bottom:0;width:32px;height:32px;padding:0;border:0;background:none;color:#a9bde3;cursor:nwse-resize;touch-action:none' },
      icon(28, '0 0 28 28', 'M22 13 13 22M22 18 18 22')));
}

const quiet = (text) => h('p', { style: 'margin:0;padding:10px 0;color:#a9bde3;' + LINE }, text);

// A list that could not be read says so, with its age, and offers another try.
function readError(v) {
  return h('div', { role: 'alert', style: 'padding:8px 0;' + LINE },
    h('p', { style: 'margin:0 0 6px;color:#ff9191;overflow-wrap:anywhere' }, 'Could not read your agents. ' + v.health.error),
    h('div', { style: 'display:flex;gap:10px;align-items:center;font-size:13px;color:#a9bde3' },
      h('span', { style: 'flex:1' }, v.health.age ? 'This list is ' + v.health.age + ' old.' : 'There is no list yet.'),
      h('button', { type: 'button', onClick: v.retry, style: SMALL }, 'Retry')));
}

const SMALL = 'flex:none;min-height:32px;padding:0 10px;border:1px solid rgba(255,255,255,.18);border-radius:4px;background:none;font-size:13px;color:#a9bde3';
// A name in a list is a 32 px target without making its row taller.
const NAME = 'min-width:32px;min-height:32px;margin:-6px 0;padding:6px 0!important;';

function taskList(v, p) {
  return h('ul', { style: 'margin:0;padding:0;list-style:none' },
    v.tasks.map((t) => h('li', { key: t.id, class: 'item', id: t.kb, 'data-row': t.row, onContextMenu: t.menu, style: { padding: '11px 8px', margin: '0 -8px', borderTop: '1px solid rgba(143,184,255,.2)', animation: t.arrived ? 'arrive 1.6s ease-out .6s both' : 'none' } },
      h('div', { style: 'display:flex;gap:10px;align-items:baseline' },
        dot({ background: t.color }),
        h('button', { type: 'button', 'aria-haspopup': 'menu', onClick: t.menu, style: NAME + 'flex:1;min-width:0;padding:0;border:0;background:none;text-align:left;font-size:15px;font-weight:500' }, t.title),
        h('span', { style: 'flex:none;padding:0 8px;border:1px solid rgba(143,184,255,.45);border-radius:4px;font-size:13px;color:#cfe0ff' }, t.who),
        h('button', { type: 'button', title: 'Move to Recent projects', 'aria-label': 'Hide ' + t.title, onClick: t.hide, style: SMALL }, 'Hide')),
      h('div', { style: 'display:flex;gap:10px;margin:2px 0 7px 19px;font-size:13px;color:#a9bde3' },
        h('span', { style: 'flex:1;min-width:0' }, h('span', { style: { color: t.color } }, t.state), ', ', t.note),
        h('span', { style: 'flex:none;font-variant-numeric:tabular-nums' }, t.count)),
      t.state === 'Waiting' && h('div', { style: 'margin:0 0 6px 19px' },
        t.needs && h('p', { style: 'margin:0 0 6px;color:#ffd0d0;overflow-wrap:anywhere;display:-webkit-box;-webkit-box-orient:vertical;-webkit-line-clamp:3;overflow:hidden' }, t.needs),
        h('div', { style: 'display:flex;gap:10px;align-items:center;font-size:13px;color:#a9bde3' },
          h('span', { style: 'flex:1;min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap' }, t.project ? 'In ' + t.project : 'Not in a project'),
          h('button', { type: 'button', 'aria-label': 'Open ' + t.title, onClick: t.attend, style: SMALL + ';border-color:rgba(255,145,145,.7);color:#ffd0d0' }, 'Open'))),
      t.bar && h('div', { 'aria-hidden': 'true', style: 'height:4px;margin-left:19px;border-radius:2px;background:rgba(143,184,255,.2)' },
        h('div', { style: { height: 4, borderRadius: 2, width: t.pct, background: t.color } })),
      p.open && h('p', { style: 'margin:10px 0 2px 19px;max-width:70ch;color:#cfe0ff' }, t.more))));
}

function recentList(v) {
  const n = v.projects.length;
  if (!n) return quiet('Nothing left behind.');
  return h('div', {},
    h('button', { type: 'button', 'aria-expanded': String(!v.mini), onClick: v.toggleRecent, style: 'width:100%;min-height:36px;padding:0;border:0;background:none;text-align:left;color:#a9ccff' },
      v.mini ? `Show ${n} project${n === 1 ? '' : 's'} · oldest ${v.oldest}` : 'Minimise'),
    !v.mini && h('ul', { style: 'margin:0;padding:0;list-style:none' },
      v.projects.map((p) => h('li', { key: p.id, class: 'item', id: p.kb, 'data-row': p.row, onContextMenu: p.menu, style: { display: 'flex', flexWrap: 'wrap', gap: '4px 10px', alignItems: 'baseline', padding: '8px 8px', margin: '0 -8px', borderTop: '1px solid rgba(143,184,255,.2)' } },
        h('button', { type: 'button', title: 'Show inside. Right-click for more.', 'aria-haspopup': 'menu', onClick: p.show, style: NAME + 'flex:1 1 170px;min-width:0;padding:0;border:0;background:none;text-align:left;font-weight:500;overflow:hidden;text-overflow:ellipsis;white-space:nowrap' }, p.name),
        h('span', { style: 'flex:none;font-size:13px;color:#a9bde3' }, p.when + ' · ' + p.date),
        h('button', { type: 'button', title: 'Choose a task and start an agent there', 'aria-label': 'Start working on ' + p.name, onClick: p.start, style: SMALL + ';border-color:rgba(255,154,60,.7);color:#ffd2a6' }, 'Start working'),
        h('button', { type: 'button', title: 'Remove from this list. Nothing on disk is deleted.', 'aria-label': 'Delete ' + p.name, onClick: p.remove, style: SMALL }, 'Delete')))));
}

function alertList(v) {
  return h('ul', { style: 'margin:0;padding:0;list-style:none' },
    v.alerts.map((a) => h('li', { key: a.id, class: 'item', id: a.kb, 'data-row': a.row, onContextMenu: a.menu, style: { display: 'flex', gap: 10, alignItems: 'baseline', padding: '10px 8px', margin: '0 -8px', borderTop: '1px solid rgba(143,184,255,.2)' } },
      dot({ background: a.color }),
      h('div', { style: 'flex:1;min-width:0' },
        h('button', { type: 'button', 'aria-haspopup': 'menu', onClick: a.menu, style: NAME + 'display:block;width:100%;padding:0;border:0;background:none;text-align:left;font-weight:500' }, a.title),
        h('div', { style: { fontSize: 13, color: a.noteInk, overflowWrap: 'anywhere' } }, a.note),
        a.choices && h('div', { style: 'display:flex;flex-wrap:wrap;gap:8px;margin-top:8px' },
          a.choices.map((c) => h('button', { type: 'button', onClick: c.pick, style: 'min-height:44px;padding:0 14px;border:1px solid #8fb8ff;border-radius:8px;background:none' }, c.label)))))));
}

function statusList(v) {
  return v.groups.map((g) => h('div', {},
    h('h3', { style: 'margin:0;padding:8px 0;font-size:13px;font-weight:600;color:#cfe0ff;' + LINE }, g.name),
    !g.rows.length && quiet('Nothing watched yet. Add services in the settings file.'),
    h('ul', { style: 'margin:0 0 8px;padding:0;list-style:none' },
      g.rows.map((s) => h('li', { class: 'item', id: s.kb, 'data-row': s.row, onContextMenu: s.menu, style: { display: 'flex', gap: 10, alignItems: 'baseline', padding: '6px 8px', margin: '0 -8px' } },
        dot({ border: '1.5px solid ' + s.color, background: s.fill }),
        h('div', { style: 'flex:1;min-width:0' },
          h('button', { type: 'button', 'aria-haspopup': 'menu', onClick: s.menu, style: NAME + 'display:block;padding:0;border:0;background:none;text-align:left' }, s.name),
          s.about && h('div', { style: 'font-size:13px;line-height:16px;color:#a9bde3' }, s.about)),
        h('span', { style: { fontSize: 13, color: s.color, textAlign: 'right' } }, s.state))))));
}

// A scheduled job in its own component: what it does, when it ran and runs next, and its last lines.
function jobView(v) {
  const j = v.job;
  if (!j) return quiet('Nothing to show.');
  const fact = (k, x) => x && h('div', { style: 'display:flex;gap:10px;font-size:13px;line-height:20px' }, h('span', { style: 'width:70px;flex:none;color:#a9bde3' }, k), h('span', {}, x));
  return h('div', { style: 'padding-top:4px' },
    j.about && h('p', { style: 'margin:0 0 6px;font-size:13px;line-height:18px;color:#cfe0ff' }, j.about),
    fact('State', h('span', { style: { color: j.color } }, j.state)), fact('Last run', j.last), fact('Next run', j.next), fact('Result', j.result),
    j.lines.length > 0 && h('div', { style: 'margin-top:6px;padding:6px 8px;border-radius:6px;background:rgba(0,8,30,.45);font-family:ui-monospace, monospace;font-size:13px;line-height:16px;color:#a9bde3' },
      j.lines.slice(-3).map((x) => h('div', { style: 'white-space:nowrap;overflow:hidden;text-overflow:ellipsis' }, x))),
    h('div', { style: 'display:flex;gap:8px;margin-top:8px' },
      h('button', { type: 'button', onClick: j.status, style: SMALL + ';min-height:32px;border-color:rgba(255,154,60,.7);color:#ffd2a6' }, 'Get status'),
      j.hasLog && h('button', { type: 'button', onClick: j.log, style: SMALL + ';min-height:32px' }, 'Show the log')));
}

// The latest note a job wrote, like the morning one, to read here or hear.
function noteView(v) {
  const n = v.note;
  const paras = n.text ? n.text.split(/\n\s*\n/).map((x) => x.replace(/[#*`>_]/g, '').trim()).filter(Boolean) : [];
  return h('div', { style: 'padding-top:4px' },
    h('div', { style: 'font-size:13px;color:#a9bde3;margin-bottom:6px' }, n.written ? 'Written ' + n.written : 'Nothing written yet' + (n.next ? ' · next ' + n.next : '')),
    paras.map((x, i) => h('p', { key: i, style: 'margin:0 0 8px;font-size:13px;line-height:19px;color:#e6eeff' }, x)),
    h('div', { style: 'display:flex;gap:8px;margin-top:4px;flex-wrap:wrap' },
      h('button', { type: 'button', onClick: n.read, style: SMALL + ';min-height:32px;border-color:rgba(255,154,60,.7);color:#ffd2a6' }, 'Read it to me'),
      h('button', { type: 'button', onClick: n.status, style: SMALL + ';min-height:32px' }, 'Get status'),
      n.hasLog && h('button', { type: 'button', onClick: n.log, style: SMALL + ';min-height:32px' }, 'Show the log')));
}

// The guard: fixed at the bottom, tied to the core by a thin dotted line.
function guardBar(v) {
  const g = v.guard;
  return [
    g.wide && h('svg', { key: 'guard-line', 'aria-hidden': 'true', style: { position: 'absolute', left: 0, top: 0, width: '100%', height: '100%', pointerEvents: 'none', overflow: 'visible', zIndex: 1, clipPath: v.around } },
      h('line', { x1: g.x1, y1: g.y1, x2: g.x1, y2: g.y2, stroke: g.ink, 'stroke-width': 1.5, 'stroke-dasharray': '1.5 6', 'stroke-linecap': 'round', opacity: 0.85, style: { animation: 'dash 1.4s linear infinite' } })),
    h('section', { key: 'guard', class: 'guard', 'data-comp': 'guard', 'aria-label': g.name + ': ' + g.state + '. ' + g.summary, onContextMenu: g.menu, style: g.style },
      h('button', { type: 'button', 'aria-haspopup': 'menu', onClick: g.menu, style: 'display:block;width:100%;padding:0 14px;border:0;background:none;text-align:left' },
        h('div', { class: 'guard-more', style: 'font-size:13px;line-height:17px;color:#cfe0ff' },
          h('div', { style: { color: g.ink, fontSize: 13, paddingTop: 8 } }, g.state),
          h('div', { style: 'padding-bottom:2px' }, g.summary)),
        h('div', { style: 'display:flex;align-items:center;justify-content:center;gap:8px;height:32px' },
          h('svg', { 'aria-hidden': 'true', viewBox: '0 0 24 24', width: 16, height: 16, fill: 'none', stroke: g.ink, 'stroke-width': 1.8, 'stroke-linejoin': 'round', style: 'flex:none' },
            h('path', { d: 'M12 2.5 4 5.5v6c0 5 3.4 8.6 8 10 4.6-1.4 8-5 8-10v-6Z' }), h('path', { d: 'M9 12l2.2 2.2L15.5 10' })),
          h('span', { style: 'font-family:' + FONT + ';font-size:13px;letter-spacing:.12em' }, g.name.toUpperCase()),
          g.waiting > 0 && h('span', { style: { minWidth: 18, height: 18, borderRadius: 9, background: g.ink, color: '#1a1200', fontSize: 13, fontWeight: 700, textAlign: 'center', lineHeight: '18px', padding: '0 4px' } }, String(g.waiting)),
          g.broken && h('span', { style: 'color:' + g.ink + ';font-size:13px' }, 'cannot read'))))
  ];
}

function meterList(p) {
  return h('div', { style: 'display:flex;flex-direction:column;gap:10px' },
    p.meters.map((m) => h('div', {},
      h('div', { style: 'display:flex;gap:10px;font-size:13px' },
        h('span', {}, m.name), h('span', { style: 'flex:1;color:#a9bde3' }, m.note), h('span', { style: { fontWeight: 600, fontVariantNumeric: 'tabular-nums', color: m.color || 'inherit' } }, m.text || m.pct)),
      h('div', { 'aria-hidden': 'true', style: 'height:6px;margin-top:4px;border-radius:3px;background:rgba(143,184,255,.2)' },
        h('div', { style: { height: 6, borderRadius: 3, minWidth: 3, width: m.pct, background: m.color || '#a9ccff', boxShadow: m.color ? '0 0 8px ' + m.color : 'none' } })))),
    p.foot && h('div', { style: 'font-size:13px;color:#a9bde3' }, p.foot));
}

function insideView(v) {
  const s = v.inside, g = s.glimpse;
  return h('div', { key: 'inside', style: v.wide ? 'display:contents' : '' },
    h('div', { 'aria-hidden': 'true', onPointerDown: s.close, style: 'position:absolute;inset:0;z-index:5;background:rgba(2,4,12,.3)' }),
    h('section', { role: 'dialog', 'data-overlay': 'inside', 'aria-label': s.title, tabindex: '-1', ref: v.focusRef, style: s.style },
      h('div', { style: s.wrap },
        h('div', { style: 'display:flex;align-items:center;gap:8px;min-height:48px' },
          h('h2', { style: { margin: 0, flex: 1, minWidth: 0, fontFamily: FONT, fontSize: 13, fontWeight: 400, lineHeight: '20px', color: '#fff' } }, s.title),
          s.hasMap && s.live && h('button', { type: 'button', onClick: s.open, style: 'min-height:40px;padding:0 12px;border:1px solid rgba(255,255,255,.2);border-radius:8px;background:none;color:#e6eeff' }, 'Open in terminal'),
          s.hasMap && h('button', { type: 'button', 'aria-pressed': s.details, onClick: s.toggle, style: 'min-height:40px;padding:0 12px;border:1px solid rgba(255,255,255,.2);border-radius:8px;background:none;color:#e6eeff' }, s.detailsLabel),
          h('button', { type: 'button', onClick: s.close, style: 'min-height:40px;padding:0 12px;border:1px solid rgba(255,154,60,.6);border-radius:8px;background:none;color:#ffd2a6' }, '← Back')),
        s.summary && h('p', { style: 'margin:0 0 8px;font-size:13px;line-height:18px;color:#c9dcff' }, s.summary),
        s.hasMap && scene(v, s),
        s.none && aboutChat(v, s))),
    g && glimpse(g));
}

function scene(v, s) {
  const files = s.files.map((f) => h('span', { style: 'display:inline-flex;gap:6px;padding:1px 8px;border:1px solid rgba(255,255,255,.14);border-radius:6px' },
    h('span', { style: { color: f.ink } }, f.what), h('span', { style: 'font-family:ui-monospace, monospace' }, f.path)));
  return h('div', { style: s.view, onPointerDown: s.down, onPointerMove: s.move, onPointerUp: s.up, onPointerCancel: s.up, onWheel: s.wheel, onDoubleClick: s.reset },
    h('div', { style: s.world }, s.els.map((e, i) => h('div', { key: i, style: e.style, onClick: e.pick }, e.faces.map((f) => h('div', { style: f.style }, f.text))))),
    !s.details && s.part && s.part.does && h('div', { style: 'position:absolute;left:12px;right:12px;top:8px;text-align:center;font-size:13px;line-height:18px;color:#e6eeff;text-shadow:0 1px 4px #000;pointer-events:none' }, s.part.name + ': ' + s.part.does),
    h('span', { 'aria-hidden': 'true', style: 'position:absolute;left:12px;bottom:8px;font-size:13px;color:rgba(200,215,240,.55);pointer-events:none' }, 'drag · scroll · click a part'),
    s.details && h('div', { onPointerDown: v.stop, style: 'position:absolute;left:12px;right:12px;bottom:12px;display:flex;flex-direction:column;gap:6px;padding:12px 14px;border:1px solid rgba(255,255,255,.14);border-radius:12px;background:rgba(6,8,18,.82);font-size:13px;cursor:default' },
      h('div', {}, h('span', { style: 'color:#ffb366;font-weight:600' }, 'Now '), s.doing),
      s.hasFiles && h('div', { style: 'display:flex;flex-wrap:wrap;gap:6px' }, files),
      s.part && h('div', {}, h('span', { style: 'font-weight:600' }, s.part.name), h('span', { style: 'color:#a9bde3' }, ' · ' + s.part.where), s.part.does && h('div', { style: 'color:#cfe0ff' }, s.part.does)),
      h('div', { style: 'color:#a9bde3' }, s.source)));
}

// A project without a map: what the chat is about, and the way into it.
function aboutChat(v, s) {
  const a = s.about;
  const part = (head, text) => text && h('div', {}, h('div', { style: 'font-size:13px;font-weight:600;color:#ffb366' }, head), h('p', { style: 'margin:2px 0 0;line-height:20px;overflow-wrap:anywhere' }, text));
  return h('div', { style: 'display:flex;flex-direction:column;gap:12px;padding:6px 0 10px;width:min(520px, 100%);max-height:52vh;overflow:auto' },
    a ? h('div', { style: 'font-size:13px;color:#a9bde3;overflow-wrap:anywhere' }, a.folder + ' · active ' + a.active) : h('p', { style: 'margin:0' }, s.doing),
    a && part('It started with', a.asked),
    a && part('Your last message', a.lastAsk),
    a && part('Latest from Claude', a.latest),
    h('div', { style: 'display:flex;flex-wrap:wrap;gap:8px;align-items:center' },
      h('button', { type: 'button', onClick: s.open, style: PRIMARY }, 'Open in terminal'),
      h('span', { style: 'font-size:13px;color:#a9bde3' }, 'This chat is not in one of your projects, so there is no model of it.')));
}

// A sketch of the page being changed. The real preview comes later.
function glimpse(g) {
  const lamp = (c) => h('span', { style: { width: 5, height: 5, borderRadius: '50%', background: c } });
  const item = (name) => h('div', { style: 'flex:1;height:44px;border-radius:4px;background:#fff;box-shadow:0 1px 2px rgba(0,0,0,.08);display:flex;align-items:flex-end;padding:4px 5px' }, name);
  return [
    h('svg', { 'aria-hidden': 'true', style: 'position:absolute;inset:0;width:100%;height:100%;overflow:visible;pointer-events:none;z-index:7' },
      h('path', { d: g.link, pathLength: 100, fill: 'none', stroke: g.ink, 'stroke-width': 1.5, 'stroke-dasharray': '1.2 1.2', style: { animation: g.linkAnim } }),
      h('circle', { cx: g.sx, cy: g.sy, r: 4, fill: g.ink })),
    h('div', { 'aria-label': 'Preview of the page', style: g.style },
      h('div', { style: g.inner },
        h('div', { style: 'display:flex;align-items:center;gap:4px;height:16px;padding:0 6px;background:rgba(5,8,18,.92);font-size:9px;line-height:16px;color:#c9dcff' }, lamp('#ff9191'), lamp('#f7c566'), lamp('#6fdcb0'), h('span', { style: 'margin-left:4px' }, g.url)),
        h('div', { style: 'padding:6px 8px;color:#1b2a4a;font-size:8px;line-height:11px' },
          h('div', { style: 'font-weight:600;font-size:9px' }, 'Demo shop'),
          h('div', { style: 'display:flex;gap:5px;margin-top:5px' }, item('Mug'), item('Poster')),
          h('div', { style: { marginTop: 8, marginLeft: 'auto', width: 62, textAlign: 'center', borderRadius: 8, padding: '2px 0', background: '#2f6bff', color: '#fff', border: '1.5px solid ' + g.ringInk, animation: g.ping } }, 'Checkout')),
        h('div', { style: { position: 'absolute', left: 0, right: 0, bottom: 0, padding: '2px 6px', background: 'rgba(5,8,18,.92)', color: g.capInk, fontSize: 9, lineHeight: '13px' } }, g.caption)))
  ];
}

function menuBox(v) {
  return h('div', { key: 'menu', style: 'display:contents' },
    h('div', { 'aria-hidden': 'true', onPointerDown: v.closeMenu, onContextMenu: v.closeMenu, style: 'position:fixed;inset:0;z-index:8' }),
    h('div', { role: 'menu', 'data-overlay': 'menu', tabindex: '-1', ref: v.menu.keys ? undefined : v.focusRef, 'aria-label': v.menu.title, style: v.menu.style },
      v.menu.items.map((m, i) => h('button', { type: 'button', role: 'menuitem', class: 'item', ref: v.menu.keys && i === 0 ? v.focusRef : undefined, onClick: m.run, style: { display: 'block', width: '100%', minHeight: 44, padding: '0 14px', border: 0, borderRadius: 6, background: 'none', textAlign: 'left' } }, m.label))));
}
