// Start: read the data from the Rust side, draw, and keep it fresh while you are looking.
(async () => {
  const root = document.getElementById('app');
  addEventListener('pointerdown', () => { delete document.documentElement.dataset.keys; }, true);
  const invoke = (cmd, args) => window.__TAURI__.core.invoke(cmd, args);
  const read = async () => ({ ...toData(await invoke('snapshot')), invoke });
  let data;
  while (!data) {
    try {
      data = await read();
    } catch (e) {
      root.textContent = 'Could not read the data, trying again. ' + e;
      await new Promise((again) => setTimeout(again, 5000));
    }
  }
  const saved = await invoke('load_layout').catch(() => null);
  if (saved && saved.text > 1) invoke('set_text_size', { size: saved.text }).catch(() => {});
  let gate, queued = false;
  const draw = () => {
    queued = false;
    const was = document.activeElement, held = was && was !== document.body && root.contains(was);
    const covered = held && !!was.closest('[data-overlay]'), at = held ? gate.spot(was) : null;
    patch(root, view(gate, gate.renderVals()));
    // Focus follows what is on screen: into what opened, and back where it came from when that closes.
    const over = root.querySelector('[data-overlay]'), now = document.activeElement;
    if (over) {
      if (!over.contains(now)) (covered ? over.querySelector('button, input, textarea') || over : over).focus({ preventScroll: true });
    } else if (covered) gate.giveBackFocus();
    else if (held && now !== was) {
      // Redrawing may move an element, which drops its focus.
      if (was.isConnected) was.focus({ preventScroll: true });
      else gate.focusAt(at);
    }
    const after = gate.after.splice(0);
    after.forEach((f) => f());
  };
  root.textContent = '';
  gate = new Gate(data, () => { if (!queued) { queued = true; queueMicrotask(draw); } }, saved);
  draw();
  gate.componentDidMount();

  // Live data only while the window is in use.
  const watching = () => gate.state.live && !document.hidden;
  let reading = null, wasWatching = true, ticks = 0, shown = '';
  // Gives "ok", "agents" (they could not be read) or "failed".
  gate.refresh = () => {
    if (!data.live) return Promise.resolve('ok');
    reading = reading || (async () => {
      try {
        const next = await read(), key = JSON.stringify({ ...next, invoke: 0 });
        gate.readAt = Date.now(); gate.readError = '';
        if (key !== shown) { shown = key; gate.load(next); } else gate.setState({});
        return next.tasksError ? 'agents' : 'ok';
      } catch (e) {
        gate.readError = String(e); gate.setState({});
        return 'failed';
      } finally { reading = null; }
    })();
    return reading;
  };
  // The voice state is cheap to ask for, and the server may start or stop at any time.
  let asking = false;
  const voice = async () => {
    if (asking || document.hidden) return;
    asking = true;
    let next = null;
    try { const r = await invoke('voice', { request: { cmd: 'state', window: true } }); if (r.ok) next = r; } catch (e) { /* no server */ }
    const changed = JSON.stringify(next) !== JSON.stringify(gate.voice);
    gate.voice = next;
    asking = false;
    if (changed) gate.setState({});
    gate.offer(next && next.pending);
  };
  setInterval(() => {
    const now = watching();
    ticks += 1;
    if (now && (!wasWatching || ticks % 10 === 0)) gate.refresh();
    if (gate.voice ? gate.voice.state !== 'idle' || ticks % 2 === 0 : ticks % 6 === 0) voice();
    wasWatching = now;
  }, 500);
  voice();
})();
