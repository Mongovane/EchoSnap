import { invoke } from './bridge.js';

const bgShot = document.getElementById('bg-shot');
const scrim = document.getElementById('scrim');
const selBox = document.getElementById('sel-box');
const selSize = document.getElementById('sel-size');
const hintBar = document.getElementById('hint-bar');

let startX = 0;
let startY = 0;
let dragging = false;

async function init() {
  try {
    const frame = await invoke('get_overlay_frame');
    if (frame.blackWarning) {
      hintBar.classList.add('warn');
      hintBar.textContent = '检测到画面几乎全黑（独占全屏游戏可能拦截截屏，请改为无边框窗口）· 右键或 Esc 取消';
    }
    if (frame.dataUrl) {
      // Wait until the JPEG preview decodes before revealing the window (eliminates white flash).
      await new Promise((resolve) => {
        bgShot.onload = () => resolve();
        bgShot.onerror = () => resolve();
        bgShot.src = frame.dataUrl;
      });
    }
    await invoke('show_overlay_window');
  } catch (err) {
    hintBar.classList.add('warn');
    hintBar.textContent = `无法加载截屏预览：${err.message || err}`;
    await invoke('show_overlay_window').catch(() => {});
  }
}

function updateBox(x, y) {
  const left = Math.min(startX, x);
  const top = Math.min(startY, y);
  const w = Math.abs(x - startX);
  const h = Math.abs(y - startY);
  scrim.style.display = 'none';
  selBox.style.display = 'block';
  selBox.style.left = `${left}px`;
  selBox.style.top = `${top}px`;
  selBox.style.width = `${w}px`;
  selBox.style.height = `${h}px`;
  selSize.style.display = 'block';
  selSize.style.left = `${left}px`;
  selSize.style.top = `${Math.max(8, top - 24)}px`;
  selSize.textContent = `${Math.round(w)} × ${Math.round(h)}`;
}

async function cancel() {
  await invoke('cancel_overlay');
}

window.addEventListener('mousedown', (e) => {
  if (e.button === 2) {
    e.preventDefault();
    cancel();
    return;
  }
  if (e.button !== 0) return;
  dragging = true;
  startX = e.clientX;
  startY = e.clientY;
  updateBox(e.clientX, e.clientY);
});

window.addEventListener('mousemove', (e) => {
  if (!dragging) return;
  updateBox(e.clientX, e.clientY);
});

window.addEventListener('mouseup', async (e) => {
  if (!dragging) return;
  dragging = false;
  const left = Math.min(startX, e.clientX);
  const top = Math.min(startY, e.clientY);
  const w = Math.abs(e.clientX - startX);
  const h = Math.abs(e.clientY - startY);
  if (w < 8 || h < 8) {
    await cancel();
    return;
  }
  // Normalized [0..1] crop coordinates eliminate Windows mixed-DPI rounding drift.
  const vw = Math.max(1, window.innerWidth);
  const vh = Math.max(1, window.innerHeight);
  try {
    await invoke('submit_overlay_crop', {
      rect: {
        x: left / vw,
        y: top / vh,
        width: w / vw,
        height: h / vh,
      },
    });
  } catch {
    await cancel();
  }
});

window.addEventListener('contextmenu', (e) => {
  e.preventDefault();
  cancel();
});

window.addEventListener('keydown', (e) => {
  if (e.key === 'Escape') cancel();
});

init();
