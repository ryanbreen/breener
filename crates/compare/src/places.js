const R = v => Math.round(v * 100) / 100, out = [], range = document.createRange();
const put = r => ` ${R(r.x + scrollX)} ${R(r.y + scrollY)} ${R(r.width)} ${R(r.height)}`;
const fields = new Set(['input', 'textarea', 'select']);
const walk = (e, depth) => {
  const name = e.localName;
  let line = `${depth} ${name}`;
  if (e.getClientRects().length) {
    line += put(e.getBoundingClientRect());
    if (!fields.has(name)) {
      for (let n = e.firstChild; n; n = n.nextSibling) {
        if (n.nodeType !== 3 || !n.data.trim()) continue;
        range.selectNodeContents(n);
        for (const r of range.getClientRects()) if (r.width > 0) line += put(r);
      }
    }
    const s = getComputedStyle(e);
    line += `;${s.display},${s.position},${s.float}`;
  }
  out.push(line);
  if (e.namespaceURI === 'http://www.w3.org/2000/svg' || name === 'select' || name === 'head') return;
  for (let c = e.firstElementChild; c; c = c.nextElementSibling) walk(c, depth + 1);
};
walk(document.documentElement, 0);
return out.join('\n');
