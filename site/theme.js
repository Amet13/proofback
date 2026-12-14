// Theme for every page: apply the saved choice before first paint, then wire the
// toggle in the header. An explicit choice overrides the system setting.
(() => {
  const root = document.documentElement;
  try { const t = localStorage.getItem('pipeline-theme') || localStorage.getItem('pb-theme'); if (t) root.dataset.theme = t; } catch (e) { /* storage unavailable */ }
  document.addEventListener('DOMContentLoaded', () => {
    const btn = document.querySelector('.pl-theme');
    const isDark = () => root.dataset.theme ? root.dataset.theme === 'dark' : matchMedia('(prefers-color-scheme: dark)').matches;
    const sync = () => btn && btn.setAttribute('aria-pressed', String(isDark()));
    sync();
    matchMedia('(prefers-color-scheme: dark)').addEventListener('change', sync);
    if (btn) btn.addEventListener('click', () => {
      root.dataset.theme = isDark() ? 'light' : 'dark';
      try { localStorage.setItem('pipeline-theme', root.dataset.theme); } catch (e) { /* storage unavailable */ }
      sync();
    });
  });
})();
