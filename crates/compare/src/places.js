const R = v => Math.round(v * 100) / 100, out = [], range = document.createRange();
const put = r => ` ${R(r.x + scrollX)} ${R(r.y + scrollY)} ${R(r.width)} ${R(r.height)}`;
const fields = new Set(['input', 'textarea', 'select']);
const walk = (e, depth, cut, gone) => {
  const name = e.localName;
  let line = `${depth} ${name}`;
  if (!gone && e.getClientRects().length) {
    line += put(e.getBoundingClientRect());
    if (!fields.has(name)) {
      for (let n = e.firstChild; n; n = n.nextSibling) {
        if (n.nodeType !== 3 || !n.data.trim()) continue;
        range.selectNodeContents(n);
        for (const r of range.getClientRects()) if (r.width > 0) line += put(r);
      }
    }
    const s = getComputedStyle(e), some = s.webkitLineClamp !== 'none';
    cut ||= s.overflowX !== 'visible' && (s.textOverflow !== 'clip' || some);
    line += `;${s.display},${s.position},${s.float},${cut ? 'cut' : ''}`;
  }
  out.push(line);
  if (e.namespaceURI === 'http://www.w3.org/2000/svg' || name === 'select' || name === 'head') return;
  // What is in closed details may have a place, and is not seen.
  const closed = name === 'details' && !e.open, first = closed && e.querySelector(':scope > summary');
  for (let c = e.firstElementChild; c; c = c.nextElementSibling) walk(c, depth + 1, cut, gone || closed && c !== first);
};
walk(document.documentElement, 0, false, false);
return out.join('\n');
