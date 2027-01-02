const n = performance.getEntriesByType('navigation')[0], f = performance.getEntriesByName('first-contentful-paint')[0];
const o = new PerformanceObserver(() => {});
o.observe({ type: 'largest-contentful-paint', buffered: true });
const l = o.takeRecords().pop();
return [performance.timeOrigin, f ? f.startTime : null, l ? l.startTime : null, n && n.loadEventEnd > 0 ? n.loadEventEnd : null];
