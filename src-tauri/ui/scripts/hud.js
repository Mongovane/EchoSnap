import { invoke, listen } from './bridge.js';

const wrap = document.getElementById('hud-wrap');
let hideTimer = null;

const esc = (s) =>
  String(s ?? '')
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;');

function syncTheme() {
  const dark = window.matchMedia('(prefers-color-scheme: dark)').matches;
  document.documentElement.dataset.theme = dark ? 'dark' : 'light';
}

function renderHud(payload) {
  if (hideTimer) {
    clearTimeout(hideTimer);
    hideTimer = null;
  }
  if (!payload || payload.state === 'idle') {
    wrap.innerHTML = '';
    return;
  }
  const cands = Array.isArray(payload.candidates) && payload.candidates.length > 1
    ? `<div class="hud-candidates">${payload.candidates
        .map((text, i) => `<div class="hud-cand"><span class="hud-cand-idx">${i + 1}.</span><span>${esc(text)}</span></div>`)
        .join('')}</div>`
    : '';

  wrap.innerHTML = `
    <div class="hud-card" role="status">
      <div class="hud-head">
        <span class="dot-pulse ${esc(payload.state)}"></span>
        <span class="hud-title">${esc(payload.title)}</span>
        <span class="hud-detail">${esc(payload.detail)}</span>
      </div>
      ${payload.ocrText ? `<div class="hud-line">OCR：${esc(payload.ocrText)}</div>` : ''}
      ${payload.replyText ? `<div class="hud-reply">${esc(payload.replyText)}</div>` : ''}
      ${cands}
    </div>
  `;

  if (payload.autoHideMs && payload.autoHideMs > 0) {
    hideTimer = setTimeout(() => {
      wrap.innerHTML = '';
      if (window.__TAURI__?.window?.getCurrentWindow) {
        window.__TAURI__.window.getCurrentWindow().hide().catch(() => {});
      }
    }, payload.autoHideMs);
  }
}

syncTheme();
window.matchMedia('(prefers-color-scheme: dark)').addEventListener('change', syncTheme);
listen('hud-update', (event) => renderHud(event.payload));

// Pull cached last payload on mount so the very first toast after cold launch is never dropped.
(async () => {
  if (window.__TAURI__) {
    const last = await invoke('get_last_hud').catch(() => null);
    if (last) renderHud(last);
  } else {
    renderHud({
      state: 'ok',
      title: 'AI 回击已发送',
      detail: '所有人频道',
      ocrText: '中路怎么又没来支援',
      replyText: '刚清完兵线，下波河道我先到',
      candidates: [],
      autoHideMs: 0,
    });
  }
})();
