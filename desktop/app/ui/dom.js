// A very small renderer: h() describes the screen, patch() changes only what differs.
// Elements are kept between renders, so CSS animations, focus and pointer capture survive.
const SVG_NS = 'http://www.w3.org/2000/svg';
const UNITLESS = new Set(['zIndex', 'opacity', 'flex', 'flexGrow', 'flexShrink', 'fontWeight', 'lineHeight', 'order']);
const EVENTS = { onDoubleClick: 'ondblclick' };

function h(tag, props, ...children) { return { tag, props: props || {}, children }; }

// Lists keep their own keys, and an empty slot (false or null) keeps its place.
function flatten(children, prefix, out) {
  children.forEach((c, i) => {
    const key = prefix + (c && c.props && c.props.key !== undefined ? 'k' + c.props.key : i);
    if (Array.isArray(c)) flatten(c, key + ':', out);
    else if (c === null || c === undefined || c === false || c === true || c === '') out.push({ key, empty: true });
    else if (typeof c === 'object') out.push({ ...c, key });
    else out.push({ key, text: String(c) });
  });
  return out;
}

function setStyle(el, next, prev) {
  if (typeof next === 'string' || typeof prev === 'string') {
    if (next === prev) return;
    el.style.cssText = typeof next === 'string' ? next : '';
    prev = undefined;
    if (typeof next === 'string') return;
  }
  const a = prev || {}, b = next || {};
  Object.keys(a).forEach((k) => { if (!(k in b)) el.style[k] = ''; });
  Object.keys(b).forEach((k) => {
    if (a[k] === b[k]) return;
    const v = b[k];
    el.style[k] = typeof v === 'number' && !UNITLESS.has(k) ? v + 'px' : v ?? '';
  });
}

function setProp(el, name, next, prev) {
  if (name === 'key' || name === 'ref') return;
  if (name === 'style') setStyle(el, next, prev);
  else if (name.startsWith('on')) el[EVENTS[name] || name.toLowerCase()] = next || null;
  else if (next === undefined || next === null) el.removeAttribute(name);
  else if (next !== prev) el.setAttribute(name, next);
}

function create(v, svg, refs) {
  if (v.empty) return document.createComment('');
  if (v.text !== undefined) return document.createTextNode(v.text);
  const isSvg = svg || v.tag === 'svg';
  const el = isSvg ? document.createElementNS(SVG_NS, v.tag) : document.createElement(v.tag);
  Object.keys(v.props).forEach((k) => setProp(el, k, v.props[k], undefined));
  el._kids = flatten(v.children, '', []);
  el._kids.forEach((c) => { c.node = create(c, isSvg, refs); el.appendChild(c.node); });
  if (v.props.ref) refs.push(() => v.props.ref(el));
  return el;
}

function release(v) {
  if (v.empty || v.text !== undefined) return;
  if (v.props.ref) v.props.ref(null);
  v.node._kids.forEach(release);
}

function update(el, next, svg, refs) {
  const old = new Map(el._kids.map((c) => [c.key, c]));
  const kids = flatten(next, '', []);
  kids.forEach((c) => {
    const o = old.get(c.key);
    const same = o && !!o.empty === !!c.empty && o.tag === c.tag && (o.text === undefined) === (c.text === undefined);
    if (!same) { c.node = create(c, svg, refs); return; }
    old.delete(c.key);
    c.node = o.node;
    if (c.text !== undefined) { if (c.text !== o.text) c.node.data = c.text; return; }
    if (c.empty) return;
    new Set([...Object.keys(o.props), ...Object.keys(c.props)]).forEach((k) => setProp(c.node, k, c.props[k], o.props[k]));
    update(c.node, c.children, svg || c.tag === 'svg', refs);
    if (c.props.ref !== o.props.ref) { if (o.props.ref) o.props.ref(null); if (c.props.ref) refs.push(() => c.props.ref(c.node)); }
  });
  old.forEach((o) => { release(o); o.node.remove(); });
  kids.forEach((c, i) => { if (el.childNodes[i] !== c.node) el.insertBefore(c.node, el.childNodes[i] || null); });
  el._kids = kids;
}

function patch(root, tree) {
  const refs = [];
  if (!root._kids) root._kids = [];
  update(root, [tree], false, refs);
  refs.forEach((f) => f());
}
