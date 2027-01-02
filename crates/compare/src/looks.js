const names = ['display', 'position', 'float', 'clear', 'box-sizing', 'width', 'height', 'min-width', 'max-width', 'min-height', 'max-height',
  'margin-top', 'margin-right', 'margin-bottom', 'margin-left', 'padding-top', 'padding-right', 'padding-bottom', 'padding-left',
  'border-top-width', 'border-right-width', 'border-bottom-width', 'border-left-width', 'top', 'right', 'bottom', 'left',
  'font-family', 'font-size', 'font-weight', 'font-style', 'font-stretch', 'font-variant-caps', 'font-variant-numeric', 'font-feature-settings',
  'font-variation-settings', 'font-kerning', 'line-height', 'letter-spacing', 'word-spacing', 'text-transform', 'text-indent', 'text-align', 'text-wrap-mode',
  'text-wrap-style', 'white-space-collapse', 'word-break', 'overflow-wrap', 'hyphens', 'vertical-align', 'writing-mode', 'direction', 'unicode-bidi',
  'flex-direction', 'flex-wrap', 'flex-grow', 'flex-shrink', 'flex-basis', 'align-items', 'align-self', 'align-content', 'justify-content', 'justify-items',
  'justify-self', 'row-gap', 'column-gap', 'order', 'grid-template-columns', 'grid-template-rows', 'grid-template-areas', 'grid-auto-flow', 'grid-row-start', 'grid-column-start',
  'grid-row-end', 'grid-column-end', 'column-count', 'column-width', 'aspect-ratio', 'object-fit', 'overflow-x', 'overflow-y', 'table-layout',
  'border-collapse', 'border-spacing', 'caption-side', 'list-style-type', 'list-style-position', 'transform', 'translate', 'rotate', 'scale', 'contain', 'content-visibility',
  'container-type', 'zoom', '-webkit-line-clamp', 'appearance', 'visibility', 'tab-size', 'ruby-position', 'initial-letter', 'text-box-trim', 'interpolate-size'];
return arguments[0].map(path => {
  let e = document.documentElement;
  for (const n of path) e = e && e.children[n];
  if (!e) return null;
  const s = getComputedStyle(e), all = {};
  for (const n of names) { const v = s.getPropertyValue(n); if (v) all[n] = v; }
  const name = `${e.localName}${e.id ? '#' + e.id : ''}${[...e.classList].slice(0, 3).map(c => '.' + c).join('')}`;
  const own = [...e.childNodes].filter(n => n.nodeType === 3).map(n => n.data).join(' ').replace(/\s+/g, ' ').trim().slice(0, 60);
  return { name, text: own, type: e.getAttribute('type') || '', style: all };
});
