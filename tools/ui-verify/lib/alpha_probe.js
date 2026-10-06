(() => {
  const alphaOf = (el) => {
    const c = getComputedStyle(el).backgroundColor;
    let m = c.match(/\/ ([\d.]+)\)$/); if (m) return +m[1];
    m = c.match(/rgba\([^)]*,\s*([\d.]+)\)$/); if (m) return +m[1];
    if (c.startsWith('rgb(') || c.startsWith('color(')) return 1;
    return 0;
  };
  const eff = (sel) => { let el = document.querySelector(sel); if (!el) return null; let t = 1;
    for (; el; el = el.parentElement) t *= 1 - alphaOf(el); return Math.round((1 - t) * 100) / 100; };
  return { sidebar: eff('.sidebar .side-cal-name'), topbar: eff('.topbar'), titlebar: eff('.titlebar'), status: eff('.statusbar'),
    cell: eff('.mcell:not(.out):not(.today) .daynum'), dow: eff('.dowrow .dow'), content: eff('.content') };
})()
