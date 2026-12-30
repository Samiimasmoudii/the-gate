// Turns the demo files (sample data and map files) into what the screen draws.
const STATES = { working: ['Working', '#7db4ff'], stopped: ['Stopped', '#f7c566'], done: ['Done', '#6fdcb0'], waiting: ['Waiting', '#ff9191'], idle: ['Idle', '#a9bde3'], closed: ['Closed', '#a9bde3'] };
const NOTES = { working: 'an agent is on it', stopped: 'no session is running', done: 'finished', waiting: 'needs someone', idle: 'open, your turn when you like', closed: 'you closed it' };
const LEVELS = { warn: '#f7c566', alert: '#ff9191' };
const OVERVIEW = 'All projects';
const RULES = ' Do safe steps alone (read, test, edit on a branch). Ask before changing network settings, installing or deleting. Report Fixed, Needs you or Failed.';
const day = (secs) => new Date(secs * 1000).toLocaleDateString('en-GB', { day: 'numeric', month: 'short' });
function ago(secs) {
  const s = Math.max(0, Date.now() / 1000 - secs);
  if (s < 3600) return Math.max(1, Math.round(s / 60)) + ' min ago';
  if (s < 86400) return Math.round(s / 3600) + ' h ago';
  const d = Math.round(s / 86400);
  return d === 1 ? 'yesterday' : d + ' days ago';
}
const short = (n) => (n >= 1e6 ? (n / 1e6).toFixed(1) + 'M' : n >= 1e3 ? Math.round(n / 1e3) + 'k' : String(n));

function toMap(name, raw, live) {
  return {
    project: name, source: live ? 'Read from the project map and git status.' : 'Demo project. The files are invented.', layers: raw.layers, about: raw.about || '',
    parts: (raw.part || []).map((p) => ({ id: p.id, name: p.name, kind: p.kind, does: p.does || '', look: p.look, files: (p.files || []).join(', ') || 'no files here', layer: raw.layers.indexOf(p.layer) })),
    links: (raw.part || []).flatMap((p) => (p.talks_to || []).filter((to) => raw.part.some((q) => q.id === to)).map((to) => [p.id, to]))
  };
}

function toTask(t, maps, live) {
  const [state, color] = STATES[t.state] || STATES.waiting, [done, of] = t.progress || [0, 1];
  const files = t.files || [], building = t.building || [], pending = t.pending || [];
  const names = files.map((f) => f[0]).join(', ');
  const about = t.about || null;
  return {
    id: t.id, title: t.title, who: t.who, state, color, note: t.note || (live && t.state === 'waiting' ? 'is asking you something' : live && about && t.state !== 'closed' ? 'last active ' + ago(about.active) : NOTES[t.state]),
    bar: !live || of > 1,
    about: about && { folder: t.cwd || '', active: ago(about.active) + ', ' + day(about.active), asked: about.asked, lastAsk: about.last_ask, latest: about.latest, ending: about.ending, file: about.file },
    needs: t.needs, project: t.project, folder: t.folder,
    count: live && of <= 1 ? '' : done + ' of ' + of, pct: of ? Math.round((100 * done) / of) + '%' : '0%',
    more: t.more || (about && about.latest) || (names ? 'Files: ' + names + '.' : 'Nothing more to show.'),
    cwd: t.cwd, returned: !!t.returned,
    session: live ? t.session : t.state === 'working' ? t.id + '-session' : undefined,
    map: maps[t.project] ? t.project : maps[OVERVIEW] ? OVERVIEW : undefined,
    touch: maps[t.project] ? {
      agent: t.state === 'working', build: building, wait: pending, files,
      doing: t.state === 'working' ? 'Working on: ' + t.title + '.' : t.state === 'stopped' ? 'Stopped. These are the last changes.' : t.state === 'done' ? 'Finished.' : 'Waiting for someone.'
    } : undefined
  };
}

function toAlert(n, tasks, live) {
  const review = !live && n.level === 'alert' ? tasks.find((t) => t.state === 'Waiting') : null;
  const verb = review ? 'Review with Claude' : 'Fix with Claude';
  const id = 'note-' + n.title;
  const what = (review ? 'Review this: ' : 'Fix this: ') + n.title + '. ' + n.note + '.';
  return {
    id, color: LEVELS[n.level] || '#a9bde3', title: n.title, note: n.note, fix: verb, cwd: n.cwd, task: review ? review.id : 'fix-' + id,
    what, prompt: what + RULES,
    end: review ? { color: '#6fdcb0', note: 'Review finished. Sample result, nothing was reviewed.' }
      : { color: '#f7c566', note: 'Needs you: restart the preview?', picks: [['Restart it', 'Preview restarted'], ['Leave it', 'Left as it is']] }
  };
}

function toData({ mode, sample, maps: raw, core_name: coreName, voice_on: voiceOn }) {
  const live = mode === 'live', maps = {};
  Object.keys(raw).forEach((name) => { maps[name] = toMap(name, raw[name], live); });
  const tasks = sample.tasks.map((t) => toTask(t, maps, live));
  const pct = (x) => Math.round(x * 100) + '%';
  const meter = (name, value, note) => (value === undefined || value === null ? [] : [{ name, note: note || '', pct: pct(value) }]);
  // A plan limit shows how much is used, like Claude's own screen, and turns red from 90%.
  const used = (name, share, resets) => (share === undefined || share === null ? [] : [{ name, note: resets ? 'resets ' + resets : '', pct: pct(share), text: pct(share) + ' used', color: share >= 0.9 ? '#ff6b6b' : '' }]);
  const usage = sample.usage || {}, machine = sample.machine || {};
  const today = usage.tokens_today !== undefined ? short(usage.tokens_today) + ' tokens today' : '';
  // A watched service, with what it does and, for a scheduled one, when it ran and runs next.
  const service = (s) => {
    const down = /not |down|stopped|failed|off|inactive/i.test(s.state), bad = /down|failed/i.test(s.state) || /ended with/.test(s.result || '');
    return { name: s.name, state: s.state.charAt(0).toUpperCase() + s.state.slice(1), color: bad ? '#ff9191' : down ? '#a9bde3' : '#6fdcb0', full: !down || bad,
      about: s.about || '', hasLog: !!s.log, lines: Array.isArray(s.log) ? s.log : [], last: s.last || '', next: s.next || '', since: s.since || '', result: s.result || '' };
  };
  return {
    coreName: coreName || 'The Gate', voiceOn: voiceOn !== false, live, maps, tasks, tasksError: sample.tasks_error || null,
    projects: (sample.projects || []).map((p) => {
      const last = p.last || Date.now() / 1000 - (p.days_ago || 0) * 86400;
      return { id: 'p-' + (p.key || p.path || p.name), key: p.key || p.name, name: p.name, path: p.path, exists: !!p.path && p.exists !== false, about: p.about || null, session: p.session, agent: p.agent, model: p.model, folder: p.folder, open: p.open, when: 'Checked ' + ago(last), date: day(last) };
    }),
    alerts: sample.notifications.map((n) => toAlert(n, tasks, live)),
    status: sample.status.map(service),
    panel: (sample.panels || []).map(service)[0] || null,
    guard: sample.guard || null,
    note: sample.note ? { ...service(sample.note), text: (sample.note.note && sample.note.note.text) || '', written: sample.note.note && sample.note.note.written ? ago(sample.note.note.written) + ', ' + day(sample.note.note.written) : '' } : null,
    meters: {
      usage: [...used('This session', usage.five_hours, usage.five_hours_resets), ...used('This week', usage.week, usage.week_resets)],
      machine: [...meter('Memory', machine.memory, machine.memory_note), ...meter('Disk', machine.disk, machine.disk_note)]
    },
    foot: { usage: live ? today || usage.note || '' : 'Sample numbers', machine: live ? '' : 'Sample numbers' }
  };
}
