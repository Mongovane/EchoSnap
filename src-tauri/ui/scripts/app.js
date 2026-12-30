import { icon } from './icons.js';
import { invoke, listen, openExternal, IS_MOCK } from './bridge.js';

const state = {
  route: 'overview', // 'overview' | 'lib:<catId>' | 'ai' | 'settings'
  settings: null,
  library: null,
  history: [],
  hotkeys: [],
  lastCandidates: [],
  hasApiKey: false,
  autostart: false,
  diagnostics: null,
  searchQuery: '',
  selectedWordId: null,
  editingWordId: null,
  showBatchDrawer: false,
  showAddCategory: false,
  updateInfo: null,
  palOpen: false,
  palQuery: '',
  palIdx: 0,
};

const esc = (s) =>
  String(s ?? '')
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;')
    .replaceAll("'", '&#39;');

function toast(msg, tone = 'ok') {
  const host = document.getElementById('toast-host');
  const el = document.createElement('div');
  el.className = 'toast';
  const dotCls = tone === 'bad' ? 'bad' : tone === 'warn' ? 'warn' : 'ok';
  el.innerHTML = `<span class="dot ${dotCls}"></span><span>${esc(msg)}</span>`;
  host.appendChild(el);
  setTimeout(() => el.remove(), 2600);
}

function applyTheme() {
  const mode = state.settings?.theme || 'system';
  const dark =
    mode === 'dark' ||
    (mode === 'system' && window.matchMedia('(prefers-color-scheme: dark)').matches);
  document.documentElement.dataset.theme = dark ? 'dark' : 'light';
  document.body.classList.toggle('reduce-motion', Boolean(state.settings?.reduceMotion));
}

function closePopover() {
  document.getElementById('popover-host').innerHTML = '';
}

async function refreshBootstrap(silent = true) {
  const data = await invoke('get_bootstrap');
  state.settings = data.settings;
  state.library = data.library;
  state.history = data.history;
  state.hotkeys = data.hotkeys;
  state.lastCandidates = data.lastCandidates || [];
  state.hasApiKey = data.hasApiKey;
  state.autostart = Boolean(data.autostart);
  state.diagnostics = data.diagnostics;
  applyTheme();
  if (!silent && data.notice) toast(data.notice, 'warn');
  render();
}

async function persistSettings(patchFn, silentToast = null) {
  const next = structuredClone(state.settings);
  patchFn(next);
  try {
    const statuses = await invoke('save_settings', { settings: next });
    state.settings = next;
    state.hotkeys = statuses;
    applyTheme();
    if (silentToast) toast(silentToast, 'ok');
    render();
  } catch (err) {
    toast(String(err.message || err), 'bad');
  }
}

function currentCategory() {
  if (!state.route.startsWith('lib:')) return null;
  const id = state.route.slice(4);
  return state.library?.categories.find((c) => c.id === id) || null;
}

function routeTitle() {
  if (state.route === 'overview') return '总览与热键';
  if (state.route === 'ai') return 'AI 与 OCR';
  if (state.route === 'settings') return '发送与高级';
  return currentCategory()?.name || '词库';
}

/* ==================== Render Sidebar ==================== */
function renderSidebar() {
  const side = document.getElementById('sidebar');
  const regCount = state.hotkeys.filter((h) => h.registered).length;
  const totalHk = state.hotkeys.length;
  const allOk = regCount === totalHk && !state.diagnostics?.foregroundBlockedByUipi;

  const catsHtml = (state.library?.categories || [])
    .map((cat) => {
      const active = state.route === `lib:${cat.id}`;
      const isBuiltin = cat.name === '默认词库' || cat.name === '自定义词库';
      return `
        <button class="nav-row ${active ? 'active' : ''}" data-route="lib:${esc(cat.id)}">
          ${icon(isBuiltin ? 'book' : 'folder', 14)}
          <span class="lbl">${esc(cat.name)}</span>
          <span class="meta tabular">${cat.words.length}</span>
          ${isBuiltin ? '' : `<span class="del-cat" data-del-cat="${esc(cat.id)}" title="删除分类">${icon('x', 12)}</span>`}
        </button>`;
    })
    .join('');

  side.innerHTML = `
    <div class="brand">
      <div class="brand-mark">${icon('echo', 14)}</div>
      <span class="brand-name">EchoSnap</span>
      <span class="brand-ver">v${esc(state.diagnostics?.appVersion || '4.0.0')}</span>
    </div>

    <nav class="nav-group" aria-label="主导航">
      <div class="nav-head"><span>工作台</span></div>
      <button class="nav-row ${state.route === 'overview' ? 'active' : ''}" data-route="overview">
        ${icon('home', 14)}
        <span class="lbl">总览与热键</span>
      </button>
      <button class="nav-row ${state.route === 'ai' ? 'active' : ''}" data-route="ai">
        ${icon('cpu', 14)}
        <span class="lbl">AI 与 OCR</span>
        <span class="dot ${state.hasApiKey ? 'ok' : 'warn'}"></span>
      </button>
      <button class="nav-row ${state.route === 'settings' ? 'active' : ''}" data-route="settings">
        ${icon('sliders', 14)}
        <span class="lbl">发送与高级</span>
      </button>
    </nav>

    <nav class="nav-group" aria-label="词库分类">
      <div class="nav-head">
        <span>词库</span>
        <span class="tabular">${state.library?.categories.reduce((a, c) => a + c.words.length, 0) || 0}</span>
      </div>
      ${catsHtml}
      ${
        state.showAddCategory
          ? `<input class="field sm" id="new-cat-input" placeholder="输入分类名并回车…" maxlength="32" />`
          : `<button class="side-add" id="btn-show-add-cat">${icon('plus', 13)}<span>新建分类</span></button>`
      }
    </nav>

    <div class="side-foot">
      <div class="sf-line">
        <span class="dot ${allOk ? 'ok' : 'warn'}"></span>
        <span class="tabular">${regCount}/${totalHk} 热键已就绪</span>
      </div>
      <div class="sf-sub">${esc(state.diagnostics?.secretBackend || '系统凭据')} · ${state.hasApiKey ? '已配置密钥' : '未配置密钥'}</div>
    </div>
  `;

  side.querySelectorAll('[data-route]').forEach((btn) => {
    btn.addEventListener('click', (e) => {
      const del = e.target.closest('[data-del-cat]');
      if (del) return;
      state.route = btn.dataset.route;
      state.searchQuery = '';
      state.selectedWordId = null;
      state.editingWordId = null;
      state.showBatchDrawer = false;
      closePopover();
      render();
    });
  });

  side.querySelectorAll('[data-del-cat]').forEach((el) => {
    el.addEventListener('click', async (e) => {
      e.stopPropagation();
      const id = el.dataset.delCat;
      try {
        await invoke('delete_category', { categoryId: id });
        if (state.route === `lib:${id}`) state.route = 'overview';
        toast('已删除分类');
        await refreshBootstrap();
      } catch (err) {
        toast(String(err.message || err), 'bad');
      }
    });
  });

  const addCatBtn = side.querySelector('#btn-show-add-cat');
  if (addCatBtn) {
    addCatBtn.addEventListener('click', () => {
      state.showAddCategory = true;
      renderSidebar();
      side.querySelector('#new-cat-input')?.focus();
    });
  }

  const newCatInput = side.querySelector('#new-cat-input');
  if (newCatInput) {
    newCatInput.addEventListener('keydown', async (e) => {
      if (e.key === 'Escape') {
        state.showAddCategory = false;
        renderSidebar();
      } else if (e.key === 'Enter') {
        const name = newCatInput.value.trim();
        if (!name) {
          state.showAddCategory = false;
          renderSidebar();
          return;
        }
        try {
          const cat = await invoke('add_category', { name });
          state.showAddCategory = false;
          state.route = `lib:${cat.id}`;
          toast(`已创建分类「${cat.name}」`);
          await refreshBootstrap();
        } catch (err) {
          toast(String(err.message || err), 'bad');
        }
      }
    });
    newCatInput.addEventListener('blur', () => {
      state.showAddCategory = false;
      renderSidebar();
    });
  }
}

/* ==================== Render Topbar ==================== */
function renderTopbar() {
  const top = document.getElementById('topbar');
  const s = state.settings;
  const cat = currentCategory();
  const isDark = document.documentElement.dataset.theme === 'dark';

  const palKey = state.diagnostics?.os === 'macos' ? '⌘K' : 'Ctrl K';
  top.innerHTML = `
    <span class="top-title">${esc(routeTitle())}</span>
    ${cat ? `<span class="top-meta tabular">${cat.words.length} 条</span>` : ''}
    ${IS_MOCK ? `<span class="chip warn">浏览器预览</span>` : ''}
    <div class="spacer"></div>
    <div class="quick-toggles">
      <button class="btn sm ${s.send.isAllChat ? 'on' : 'quiet'}" id="tg-all">
        ${s.send.isAllChat ? '/all 所有人' : '队伍频道'}
      </button>
      <button class="btn sm ${s.send.isPerWord ? 'on' : 'quiet'}" id="tg-perword">
        ${s.send.isPerWord ? '逐字发送' : '整句发送'}
      </button>
      <button class="btn sm accent" id="btn-top-snip">
        ${icon('crop', 13)}<span>截图回击</span>
      </button>
    </div>
    <button class="search-trigger" id="btn-pal">
      ${icon('search', 13)}<span>命令</span><span class="kbd">${palKey}</span>
    </button>
    <button class="icon-btn" id="btn-theme" title="切换浅色 / 深色主题">
      ${icon(isDark ? 'sun' : 'moon', 15)}
    </button>
  `;

  top.querySelector('#tg-all').addEventListener('click', () => {
    persistSettings(
      (cfg) => { cfg.send.isAllChat = !cfg.send.isAllChat; },
      !s.send.isAllChat ? '已切换为所有人频道 (/all)' : '已切换为队伍频道'
    );
  });

  top.querySelector('#tg-perword').addEventListener('click', () => {
    persistSettings(
      (cfg) => { cfg.send.isPerWord = !cfg.send.isPerWord; },
      !s.send.isPerWord ? '已开启逐字发送' : '已切回整句发送'
    );
  });

  top.querySelector('#btn-top-snip').addEventListener('click', async () => {
    try {
      await invoke('start_ai_snip');
      if (IS_MOCK) toast('桌面端将冻结当前屏幕并弹出框选遮罩', 'ok');
    } catch (err) {
      toast(String(err.message || err), 'bad');
    }
  });

  top.querySelector('#btn-pal').addEventListener('click', openPalette);
  top.querySelector('#btn-theme').addEventListener('click', () => {
    const next = isDark ? 'light' : 'dark';
    persistSettings((cfg) => { cfg.theme = next; });
  });
}

/* ==================== Render Overview Page ==================== */
function renderOverview(panel) {
  const s = state.settings;
  const conflicts = state.hotkeys.filter((h) => !h.registered);
  const blocked = state.diagnostics?.foregroundBlockedByUipi;

  const hkRows = state.hotkeys
    .map(
      (h) => `
      <div class="pref-row">
        <div class="pref-meta">
          <div class="pref-label">${esc(h.label)}</div>
          ${h.error ? `<div class="pref-hint err">${esc(h.error)}</div>` : ''}
        </div>
        <div class="pref-ctrl">
          <span class="chip ${h.registered ? 'ok' : 'bad'}">${h.registered ? '已就绪' : '冲突'}</span>
          <span class="kbd">${esc(h.accelerator || '未设置')}</span>
        </div>
      </div>`
    )
    .join('');

  const histRows = state.history.length
    ? state.history
        .slice(0, 12)
        .map(
          (item) => `
          <div class="hist-row">
            <span class="dot ${item.success ? 'ok' : 'bad'}" style="margin-top:6px"></span>
            <div class="hist-body">
              ${item.ocrText ? `<div class="hist-ocr selectable">OCR：${esc(item.ocrText)}</div>` : ''}
              <div class="hist-reply selectable">${item.allChat ? '/all ' : ''}${esc(item.replyText || '—')}</div>
              ${item.error ? `<div class="hist-err">${esc(item.error)}</div>` : ''}
            </div>
            <span class="hist-time">${esc(item.timestamp)}</span>
          </div>`
        )
        .join('')
    : `<div class="empty-state" style="padding:28px"><div class="title">暂无发送记录</div><div>按下热键或点击上方「截图回击」开始使用</div></div>`;

  panel.innerHTML = `
    <div class="page">
      ${
        blocked
          ? `<div class="notice warn">${icon('shield', 15)}<span class="msg">检测到前台窗口以管理员权限运行（UIPI），当前普通权限可能无法模拟按键。请退出后以管理员身份重启 EchoSnap。</span></div>`
          : ''
      }
      ${
        conflicts.length
          ? `<div class="notice bad">${icon('warn', 15)}<span class="msg">${conflicts.length} 个快捷键注册失败，可在「发送与高级」中修改键位。</span></div>`
          : ''
      }
      ${
        state.updateInfo?.hasUpdate
          ? `<div class="notice ok">${icon('refresh', 15)}<span class="msg">发现新版本 v${esc(state.updateInfo.latestVersion)}</span><button class="btn sm" id="btn-open-rel">查看发布</button></div>`
          : ''
      }

      <section class="section">
        <div class="section-head">
          <span class="section-title">主热键行为</span>
          <div class="seg" role="tablist">
            <button data-f2="default-library" class="${s.f2Mode === 'default-library' ? 'active' : ''}">F2 默认词库</button>
            <button data-f2="ai-snip" class="${s.f2Mode === 'ai-snip' ? 'active' : ''}">F2 截图 AI 回击</button>
          </div>
        </div>
        <div class="section-desc">
          所有热键已迁移至系统注册表（非低级钩子阻塞），并通过后台线程异步执行。若游戏内开启逐字发送，随时按 ${esc(s.hotkeys.emergencyStop)} 中止。
        </div>
      </section>

      <section class="section">
        <div class="section-head">
          <span class="section-title">快捷键状态</span>
          <div style="display:flex;gap:6px">
            <button class="btn sm" id="btn-resnip" ${s.lastCrop ? '' : 'disabled'}>${icon('refresh', 12)}<span>重识上次区域</span></button>
            <button class="btn sm bad" id="btn-stop">${icon('stop', 12)}<span>紧急停止</span></button>
          </div>
        </div>
        <div class="list-surface">${hkRows}</div>
      </section>

      ${
        state.lastCandidates.length > 1
          ? `<section class="section">
               <div class="section-head"><span class="section-title">最近 AI 候选回复</span></div>
               <div class="list-surface">
                 ${state.lastCandidates
                   .map(
                     (cand, idx) => `
                   <div class="pref-row">
                     <div class="pref-meta"><div class="pref-label selectable">${idx + 1}. ${esc(cand)}</div></div>
                     <div class="pref-ctrl">
                       <button class="btn sm" data-send-cand="${idx}">${icon('send', 12)}<span>发送</span></button>
                     </div>
                   </div>`
                   )
                   .join('')}
               </div>
             </section>`
          : ''
      }

      <section class="section">
        <div class="section-head">
          <span class="section-title">最近发送</span>
          ${state.history.length ? `<button class="btn sm quiet" id="btn-clear-hist">清空</button>` : ''}
        </div>
        <div class="list-surface">${histRows}</div>
      </section>
    </div>
  `;

  panel.querySelectorAll('[data-f2]').forEach((btn) => {
    btn.addEventListener('click', () => {
      const mode = btn.dataset.f2;
      persistSettings((cfg) => { cfg.f2Mode = mode; }, mode === 'ai-snip' ? 'F2 已切换为 AI 截图回击' : 'F2 已切换为默认词库');
    });
  });

  panel.querySelector('#btn-resnip')?.addEventListener('click', async () => {
    try {
      const reply = await invoke('quick_resnip');
      toast(`重识完成：${reply}`, 'ok');
      await refreshBootstrap();
    } catch (err) {
      toast(String(err.message || err), 'warn');
    }
  });

  panel.querySelectorAll('[data-send-cand]').forEach((btn) => {
    btn.addEventListener('click', async () => {
      const text = state.lastCandidates[Number(btn.dataset.sendCand)];
      if (!text) return;
      try {
        await invoke('trigger_send_phrase', { content: text });
        toast('将在 0.6s 后发送到当前焦点窗口');
      } catch (err) {
        toast(String(err.message || err), 'warn');
      }
    });
  });

  panel.querySelector('#btn-stop')?.addEventListener('click', async () => {
    await invoke('emergency_stop');
    toast('已请求中止当前发送', 'warn');
  });

  panel.querySelector('#btn-clear-hist')?.addEventListener('click', async () => {
    await invoke('clear_history');
    await refreshBootstrap();
  });

  panel.querySelector('#btn-open-rel')?.addEventListener('click', () => {
    if (state.updateInfo?.releaseUrl) openExternal(state.updateInfo.releaseUrl);
  });
}

/* ==================== Render Library Page ==================== */
function renderLibrary(panel, cat) {
  const q = state.searchQuery.trim().toLowerCase();
  const filtered = cat.words.filter((w) => !q || w.content.toLowerCase().includes(q));
  const otherCats = state.library.categories.filter((c) => c.id !== cat.id);

  const listHtml = filtered.length
    ? filtered
        .map((w, idx) => {
          const isEditing = state.editingWordId === w.id;
          const isSel = state.selectedWordId === w.id;
          if (isEditing) {
            return `
              <div class="word-row selected">
                <span class="word-idx">${idx + 1}</span>
                <input class="field sm" id="edit-word-input" style="flex:1" value="${esc(w.content)}" maxlength="200" />
                <button class="btn sm accent" id="btn-save-edit">保存</button>
                <button class="btn sm quiet" id="btn-cancel-edit">取消</button>
              </div>`;
          }
          return `
            <div class="word-row ${isSel ? 'selected' : ''}" data-wid="${esc(w.id)}">
              <span class="word-idx">${idx + 1}</span>
              <span class="word-text selectable">${esc(w.content)}</span>
              <div class="word-actions">
                <button class="icon-btn" data-act="send" data-wid="${esc(w.id)}" title="发送到聊天框">${icon('send', 13)}</button>
                <button class="icon-btn" data-act="copy" data-wid="${esc(w.id)}" title="复制">${icon('copy', 13)}</button>
                ${otherCats.length ? `<button class="icon-btn" data-act="copyto" data-wid="${esc(w.id)}" title="复制到其他分类">${icon('share', 13)}</button>` : ''}
                <button class="icon-btn" data-act="edit" data-wid="${esc(w.id)}" title="编辑">${icon('edit', 13)}</button>
                <button class="icon-btn danger" data-act="del" data-wid="${esc(w.id)}" title="删除">${icon('trash', 13)}</button>
              </div>
            </div>`;
        })
        .join('')
    : `<div class="empty-state">
         <div class="title">${q ? '未找到匹配词条' : '当前词库为空'}</div>
         <div>${q ? '尝试清空筛选词' : '在下方输入框回车添加，或使用「批量导入」一次粘贴多行'}</div>
       </div>`;

  panel.innerHTML = `
    <div class="page wide">
      <div class="lib-toolbar">
        <div class="filter-box">
          ${icon('search', 13)}
          <input id="lib-filter" placeholder="筛选词条…" value="${esc(state.searchQuery)}" />
          ${q ? `<button class="icon-btn" id="btn-clear-filter" style="width:20px;height:20px" title="清空">${icon('x', 12)}</button>` : ''}
        </div>
        <button class="btn" id="btn-toggle-batch">${icon('clipboard', 13)}<span>批量导入</span></button>
        <button class="btn" id="btn-import-json">${icon('folder', 13)}<span>导入 JSON</span></button>
        <button class="btn" id="btn-export-json">${icon('share', 13)}<span>导出</span></button>
        <button class="btn" id="btn-random-send">${icon('send', 13)}<span>随机试发</span></button>
        <input id="file-import-json" type="file" accept=".json,application/json" hidden />
      </div>

      <div class="inline-composer">
        <div style="display:flex;gap:8px;align-items:center">
          <input class="field" id="inline-add-input" style="flex:1" placeholder="新增词条（自动清洗异常空字符，≤200字，回车添加）…" maxlength="200" />
          <button class="btn accent" id="btn-inline-add">${icon('plus', 13)}<span>添加</span></button>
        </div>
      </div>

      ${
        state.showBatchDrawer
          ? `<div class="inline-composer">
               <textarea class="textarea selectable" id="batch-input" placeholder="每行一条词条，自动去重、跳过空行并按原顺序插入…"></textarea>
               <div class="composer-actions">
                 <span class="pref-hint">支持 CRLF / LF / 带 BOM 文本自动清洗</span>
                 <div style="display:flex;gap:6px">
                   <button class="btn sm quiet" id="btn-batch-close">收起</button>
                   <button class="btn sm accent" id="btn-batch-go">导入到「${esc(cat.name)}」</button>
                 </div>
               </div>
             </div>`
          : ''
      }

      <div class="word-list" id="word-list">${listHtml}</div>
    </div>
  `;

  const filterEl = panel.querySelector('#lib-filter');
  filterEl.addEventListener('input', () => {
    state.searchQuery = filterEl.value;
    const pos = filterEl.selectionStart;
    renderLibrary(panel, cat);
    const next = panel.querySelector('#lib-filter');
    next.focus();
    next.setSelectionRange(pos, pos);
  });
  panel.querySelector('#btn-clear-filter')?.addEventListener('click', () => {
    state.searchQuery = '';
    renderLibrary(panel, cat);
  });

  const doAdd = async () => {
    const input = panel.querySelector('#inline-add-input');
    const content = input.value;
    if (!content.trim()) return;
    try {
      await invoke('add_word', { categoryId: cat.id, content });
      input.value = '';
      toast('已添加词条');
      await refreshBootstrap();
    } catch (err) {
      toast(String(err.message || err), 'bad');
    }
  };
  panel.querySelector('#btn-inline-add').addEventListener('click', doAdd);
  panel.querySelector('#inline-add-input').addEventListener('keydown', (e) => {
    if (e.key === 'Enter') doAdd();
  });

  panel.querySelector('#btn-toggle-batch').addEventListener('click', () => {
    state.showBatchDrawer = !state.showBatchDrawer;
    renderLibrary(panel, cat);
    if (state.showBatchDrawer) panel.querySelector('#batch-input')?.focus();
  });
  panel.querySelector('#btn-batch-close')?.addEventListener('click', () => {
    state.showBatchDrawer = false;
    renderLibrary(panel, cat);
  });
  panel.querySelector('#btn-batch-go')?.addEventListener('click', async () => {
    const rawText = panel.querySelector('#batch-input').value;
    try {
      const r = await invoke('batch_import_words', { categoryId: cat.id, rawText });
      state.showBatchDrawer = false;
      toast(
        `导入 ${r.added} · 空行 ${r.skippedEmpty} · 重复 ${r.skippedDuplicate} · 超长 ${r.skippedTooLong} · 清洗 ${r.sanitizedCount}`
      );
      await refreshBootstrap();
    } catch (err) {
      toast(String(err.message || err), 'bad');
    }
  });

  panel.querySelector('#btn-export-json').addEventListener('click', async () => {
    try {
      const raw = await invoke('export_library_json');
      const blob = new Blob([raw], { type: 'application/json;charset=utf-8' });
      const url = URL.createObjectURL(blob);
      const a = document.createElement('a');
      a.href = url;
      a.download = 'echosnap-library.json';
      a.click();
      URL.revokeObjectURL(url);
      toast('已导出词库 JSON');
    } catch (err) {
      toast(String(err.message || err), 'bad');
    }
  });

  const fileInput = panel.querySelector('#file-import-json');
  panel.querySelector('#btn-import-json').addEventListener('click', () => fileInput.click());
  fileInput.addEventListener('change', async () => {
    const file = fileInput.files?.[0];
    if (!file) return;
    try {
      const rawJson = await file.text();
      const r = await invoke('import_library_json', { rawJson });
      toast(`JSON 导入 ${r.added} 条 · 重复 ${r.skippedDuplicate} · 清洗 ${r.sanitizedCount}`);
      await refreshBootstrap();
    } catch (err) {
      toast(String(err.message || err), 'bad');
    } finally {
      fileInput.value = '';
    }
  });

  panel.querySelector('#btn-random-send').addEventListener('click', async () => {
    await invoke('trigger_category_random', { categoryName: cat.name });
    toast(`已从「${cat.name}」触发发送`);
    setTimeout(() => refreshBootstrap(), 350);
  });

  // Inline edit wiring
  const editInput = panel.querySelector('#edit-word-input');
  if (editInput) {
    editInput.focus();
    editInput.select();
    const saveEdit = async () => {
      try {
        await invoke('update_word', {
          categoryId: cat.id,
          wordId: state.editingWordId,
          content: editInput.value,
        });
        state.editingWordId = null;
        toast('已更新词条');
        await refreshBootstrap();
      } catch (err) {
        toast(String(err.message || err), 'bad');
      }
    };
    panel.querySelector('#btn-save-edit').addEventListener('click', saveEdit);
    panel.querySelector('#btn-cancel-edit').addEventListener('click', () => {
      state.editingWordId = null;
      renderLibrary(panel, cat);
    });
    editInput.addEventListener('keydown', (e) => {
      if (e.key === 'Enter') saveEdit();
      if (e.key === 'Escape') {
        state.editingWordId = null;
        renderLibrary(panel, cat);
      }
    });
  }

  // Row selection & double-click edit
  panel.querySelectorAll('.word-row[data-wid]').forEach((row) => {
    row.addEventListener('click', (e) => {
      if (e.target.closest('[data-act]')) return;
      state.selectedWordId = row.dataset.wid;
      panel.querySelectorAll('.word-row').forEach((r) => r.classList.remove('selected'));
      row.classList.add('selected');
    });
    row.addEventListener('dblclick', (e) => {
      if (e.target.closest('[data-act]')) return;
      state.editingWordId = row.dataset.wid;
      renderLibrary(panel, cat);
    });
  });

  // Row action buttons
  panel.querySelectorAll('[data-act]').forEach((btn) => {
    btn.addEventListener('click', async (e) => {
      e.stopPropagation();
      const act = btn.dataset.act;
      const wid = btn.dataset.wid;
      const word = cat.words.find((w) => w.id === wid);
      if (!word) return;

      if (act === 'edit') {
        state.editingWordId = wid;
        renderLibrary(panel, cat);
      } else if (act === 'del') {
        await invoke('delete_word', { categoryId: cat.id, wordId: wid });
        toast('已删除');
        await refreshBootstrap();
      } else if (act === 'copy') {
        await navigator.clipboard?.writeText(word.content);
        toast('已复制到剪贴板');
      } else if (act === 'send') {
        try {
          await invoke('trigger_send_phrase', { content: word.content });
          toast('将在 0.6s 后发送到当前焦点窗口');
        } catch (err) {
          toast(String(err.message || err), 'warn');
        }
      } else if (act === 'copyto') {
        const rect = btn.getBoundingClientRect();
        const host = document.getElementById('popover-host');
        host.innerHTML = `<div class="popover" style="top:${rect.bottom + 4}px;left:${Math.max(12, rect.right - 170)}px">
          ${otherCats
            .map((c) => `<button class="pop-item" data-target="${esc(c.id)}"><span>复制到「${esc(c.name)}」</span></button>`)
            .join('')}
        </div>`;
        host.querySelectorAll('[data-target]').forEach((item) => {
          item.addEventListener('click', async () => {
            closePopover();
            try {
              await invoke('copy_word_to_category', {
                sourceCategoryId: cat.id,
                wordId: wid,
                targetCategoryId: item.dataset.target,
              });
              toast('已复制到目标分类');
              await refreshBootstrap();
            } catch (err) {
              toast(String(err.message || err), 'bad');
            }
          });
        });
      }
    });
  });
}

/* ==================== Render AI & OCR Page ==================== */
function renderAi(panel) {
  const s = state.settings;
  panel.innerHTML = `
    <div class="page">
      <section class="section">
        <div class="section-head">
          <span class="section-title">模型接口与安全密钥</span>
          <span class="chip ${state.hasApiKey ? 'ok' : 'warn'}">${state.hasApiKey ? '密钥已存系统钥匙串' : '未配置密钥'}</span>
        </div>
        <div class="list-surface">
          <div class="pref-row">
            <div class="pref-meta">
              <div class="pref-label">API Key</div>
              <div class="pref-hint">安全保存于 ${esc(state.diagnostics?.secretBackend || '系统钥匙串')}，不会写入 settings.json</div>
            </div>
            <div class="pref-ctrl">
              <input class="field w-md" id="ai-key-input" type="password" placeholder="${state.hasApiKey ? '已保存，输入以覆盖…' : 'xai-...'}" />
              <button class="btn sm accent" id="btn-save-key">保存</button>
              ${state.hasApiKey ? `<button class="btn sm bad" id="btn-del-key">清除</button>` : ''}
            </div>
          </div>
          <div class="pref-row">
            <div class="pref-meta">
              <div class="pref-label">API Base URL</div>
              <div class="pref-hint">兼容 xAI / OpenAI / Ollama（远程强制 HTTPS）</div>
            </div>
            <div class="pref-ctrl">
              <input class="field w-lg" id="ai-url" value="${esc(s.ai.baseUrl)}" />
            </div>
          </div>
          <div class="pref-row">
            <div class="pref-meta">
              <div class="pref-label">模型名称</div>
              <div class="pref-hint">默认 grok-3-fast，可填任意兼容模型</div>
            </div>
            <div class="pref-ctrl">
              <input class="field w-md" id="ai-model" value="${esc(s.ai.model)}" />
              <button class="btn sm" id="btn-test-ai">测试连接</button>
            </div>
          </div>
        </div>
      </section>

      <section class="section">
        <div class="section-head">
          <span class="section-title">System Prompt 与生成策略</span>
        </div>
        <div class="list-surface">
          <div class="pref-row" style="flex-direction:column;align-items:stretch;gap:8px">
            <div class="pref-label">提示词</div>
            <textarea class="textarea selectable" id="ai-prompt">${esc(s.ai.systemPrompt)}</textarea>
          </div>
          <div class="pref-row">
            <div class="pref-meta">
              <div class="pref-label">启用 AI 回复</div>
              <div class="pref-hint">关闭后截图与重识热键会被拦截提示</div>
            </div>
            <div class="pref-ctrl">
              <button class="switch" role="switch" id="sw-ai-enabled" aria-checked="${s.ai.enabled}"></button>
            </div>
          </div>
          <div class="pref-row">
            <div class="pref-meta">
              <div class="pref-label">参数（超时 s / Max Tokens / 温度 % / 候选数）</div>
              <div class="pref-hint">仅在关闭「自动发送」（预览模式）时生成多条候选（1–3）</div>
            </div>
            <div class="pref-ctrl">
              <input class="field sm w-sm tabular" id="ai-timeout" type="number" min="3" max="60" value="${s.ai.timeoutSecs}" title="超时秒数" />
              <input class="field sm w-sm tabular" id="ai-tokens" type="number" min="16" max="512" value="${s.ai.maxTokens}" title="最大 Tokens" />
              <input class="field sm w-sm tabular" id="ai-temp" type="number" min="0" max="150" value="${s.ai.temperaturePercent}" title="温度百分比" />
              <input class="field sm w-sm tabular" id="ai-cands" type="number" min="1" max="3" value="${s.ai.candidatesCount}" title="候选条数" />
            </div>
          </div>
          <div class="pref-row">
            <div class="pref-meta">
              <div class="pref-label">生成后自动发送到游戏</div>
              <div class="pref-hint">关闭后改为预览模式：仅复制到剪贴板并在右下角 HUD 提示</div>
            </div>
            <div class="pref-ctrl">
              <button class="switch" role="switch" id="sw-auto-send" aria-checked="${s.ai.autoSend}"></button>
            </div>
          </div>
          <div class="pref-row">
            <div class="pref-meta">
              <div class="pref-label">在 HUD 中显示 OCR 原文</div>
            </div>
            <div class="pref-ctrl">
              <button class="switch" role="switch" id="sw-hud-ocr" aria-checked="${s.ai.includeOcrInHud}"></button>
            </div>
          </div>
        </div>
      </section>

      <section class="section">
        <div class="section-head">
          <span class="section-title">本地 OCR</span>
          <span class="chip">${esc(state.diagnostics?.ocrBackend || 'WinRT')}</span>
        </div>
        <div class="list-surface">
          <div class="pref-row">
            <div class="pref-meta">
              <div class="pref-label">识别语言</div>
              <div class="pref-hint">已检测语言包：${esc(state.diagnostics?.ocrLanguages?.join(', ') || '需在 Windows 语言设置中安装中文(简体) OCR')}</div>
            </div>
            <div class="pref-ctrl">
              <input class="field w-md" id="ocr-lang" value="${esc(s.ocr.language)}" />
            </div>
          </div>
          <div class="pref-row">
            <div class="pref-meta">
              <div class="pref-label">自动移除时间戳与中文多余空格</div>
              <div class="pref-hint">过滤 [12:34] 等聊天前缀并压缩游戏字体 OCR 间距</div>
            </div>
            <div class="pref-ctrl">
              <button class="switch" role="switch" id="sw-strip-ts" aria-checked="${s.ocr.stripTimestamps}"></button>
            </div>
          </div>
          <div class="pref-row">
            <div class="pref-meta">
              <div class="pref-label">最少有效字符数</div>
              <div class="pref-hint">低于该字数的识别结果视为噪声丢弃</div>
            </div>
            <div class="pref-ctrl">
              <input class="field sm w-sm tabular" id="ocr-min" type="number" min="1" max="50" value="${s.ocr.minChars}" />
            </div>
          </div>
        </div>
      </section>

      <div style="display:flex;justify-content:flex-end">
        <button class="btn accent" id="btn-save-ai">保存 AI 与 OCR 设置</button>
      </div>
    </div>
  `;

  panel.querySelector('#btn-save-key').addEventListener('click', async () => {
    const val = panel.querySelector('#ai-key-input').value.trim();
    if (!val) return toast('请先输入 API Key', 'warn');
    try {
      state.hasApiKey = await invoke('set_api_key', { apiKey: val });
      toast('API Key 已加密存入系统钥匙串');
      await refreshBootstrap();
    } catch (err) {
      toast(String(err.message || err), 'bad');
    }
  });
  panel.querySelector('#btn-del-key')?.addEventListener('click', async () => {
    await invoke('delete_api_key');
    toast('已清除 API Key');
    await refreshBootstrap();
  });
  panel.querySelector('#btn-test-ai').addEventListener('click', async () => {
    toast('正在测试连接…', 'ok');
    try {
      const sample = await invoke('test_ai_connection');
      toast(`连接成功：${sample}`, 'ok');
    } catch (err) {
      toast(String(err.message || err), 'bad');
    }
  });
  panel.querySelector('#sw-ai-enabled').addEventListener('click', () =>
    persistSettings((c) => { c.ai.enabled = !c.ai.enabled; })
  );
  panel.querySelector('#sw-auto-send').addEventListener('click', () =>
    persistSettings((c) => { c.ai.autoSend = !c.ai.autoSend; })
  );
  panel.querySelector('#sw-hud-ocr').addEventListener('click', () =>
    persistSettings((c) => { c.ai.includeOcrInHud = !c.ai.includeOcrInHud; })
  );
  panel.querySelector('#sw-strip-ts').addEventListener('click', () =>
    persistSettings((c) => { c.ocr.stripTimestamps = !c.ocr.stripTimestamps; })
  );
  panel.querySelector('#btn-save-ai').addEventListener('click', () =>
    persistSettings((c) => {
      c.ai.baseUrl = panel.querySelector('#ai-url').value;
      c.ai.model = panel.querySelector('#ai-model').value;
      c.ai.systemPrompt = panel.querySelector('#ai-prompt').value;
      c.ai.timeoutSecs = Number(panel.querySelector('#ai-timeout').value) || 15;
      c.ai.maxTokens = Number(panel.querySelector('#ai-tokens').value) || 120;
      c.ai.temperaturePercent = Number(panel.querySelector('#ai-temp').value) ?? 85;
      c.ai.candidatesCount = Number(panel.querySelector('#ai-cands').value) || 1;
      c.ocr.language = panel.querySelector('#ocr-lang').value.trim() || 'zh-Hans-CN';
      c.ocr.minChars = Number(panel.querySelector('#ocr-min').value) || 2;
    }, 'AI 与 OCR 设置已保存')
  );
}

/* ==================== Render Send & Advanced Page ==================== */
function renderSettings(panel) {
  const s = state.settings;
  const d = state.diagnostics;

  panel.innerHTML = `
    <div class="page">
      <section class="section">
        <div class="section-head"><span class="section-title">消息投递（Windows 游戏兼容）</span></div>
        <div class="list-surface">
          <div class="pref-row">
            <div class="pref-meta">
              <div class="pref-label">投递方式</div>
              <div class="pref-hint">推荐「剪贴板粘贴 (Ctrl+V)」：不丢中文、兼容输入法且支持 Emoji</div>
            </div>
            <div class="pref-ctrl">
              <div class="seg">
                <button data-method="clipboard-paste" class="${s.send.sendMethod === 'clipboard-paste' ? 'active' : ''}">剪贴板粘贴</button>
                <button data-method="direct-input" class="${s.send.sendMethod === 'direct-input' ? 'active' : ''}">Unicode 直输</button>
              </div>
            </div>
          </div>
          <div class="pref-row">
            <div class="pref-meta">
              <div class="pref-label">发送后恢复原剪贴板</div>
            </div>
            <div class="pref-ctrl">
              <button class="switch" role="switch" id="sw-restore-cb" aria-checked="${s.send.restoreClipboard}"></button>
            </div>
          </div>
          <div class="pref-row">
            <div class="pref-meta">
              <div class="pref-label">洗牌防连续重复</div>
              <div class="pref-hint">每轮抽完所有词条前不会重复发送同一句</div>
            </div>
            <div class="pref-ctrl">
              <button class="switch" role="switch" id="sw-shuffle" aria-checked="${s.send.noRepeatShuffle}"></button>
            </div>
          </div>
          <div class="pref-row">
            <div class="pref-meta">
              <div class="pref-label">频道前缀（队伍 / 所有人）</div>
              <div class="pref-hint">默认队伍无前缀，所有人模式自动添加 /all </div>
            </div>
            <div class="pref-ctrl">
              <input class="field sm w-sm" id="p-team" value="${esc(s.send.chatPrefix)}" placeholder="无" />
              <input class="field sm w-sm" id="p-all" value="${esc(s.send.allChatPrefix)}" />
            </div>
          </div>
          <div class="pref-row">
            <div class="pref-meta">
              <div class="pref-label">时序与防误触冷却 (ms)</div>
              <div class="pref-hint">开聊延迟 / 回车前延迟 / 逐字间隔 / 剪贴板恢复 / 冷却</div>
            </div>
            <div class="pref-ctrl">
              <input class="field sm" style="width:62px" id="d-open" type="number" min="0" max="2000" value="${s.send.openChatDelayMs}" title="打开聊天框延迟" />
              <input class="field sm" style="width:62px" id="d-enter" type="number" min="0" max="2000" value="${s.send.beforeEnterDelayMs}" title="提交回车前延迟" />
              <input class="field sm" style="width:62px" id="d-per" type="number" min="20" max="5000" value="${s.send.perWordDelayMs}" title="逐字间隔" />
              <input class="field sm" style="width:62px" id="d-cb" type="number" min="40" max="1000" value="${s.send.clipboardRestoreDelayMs}" title="剪贴板恢复延迟" />
              <input class="field sm" style="width:62px" id="d-cool" type="number" min="0" max="5000" value="${s.send.cooldownMs}" title="冷却时间" />
            </div>
          </div>
          <div class="pref-row">
            <div class="pref-meta">
              <div class="pref-label">防串窗校验原窗口（推荐开启）</div>
              <div class="pref-hint">AI 生成期间若切到其他软件，仅复制剪贴板不自动发送</div>
            </div>
            <div class="pref-ctrl">
              <button class="switch" role="switch" id="sw-verify-hwnd" aria-checked="${s.send.verifyTargetWindow}"></button>
            </div>
          </div>
          <div class="pref-row">
            <div class="pref-meta">
              <div class="pref-label">窗口标题白名单（留空则全局生效）</div>
              <div class="pref-hint">逗号分隔，如 League of Legends, 英雄联盟，避免误劫持 F2 重命名</div>
            </div>
            <div class="pref-ctrl">
              <input class="field sm w-lg" id="win-filter" value="${esc(s.windowTitleFilter)}" placeholder="留空表示所有窗口可用" />
            </div>
          </div>
        </div>
      </section>

      <section class="section">
        <div class="section-head"><span class="section-title">快捷键绑定</span></div>
        <div class="list-surface">
          ${[
            ['primaryF2', '主热键 (F2)', s.hotkeys.primaryF2],
            ['customLibrary', '自定义词库', s.hotkeys.customLibrary],
            ['aiSnip', 'AI 截图回击', s.hotkeys.aiSnip],
            ['quickResnip', '一键重识上次区域', s.hotkeys.quickResnip],
            ['toggleAllChat', '切换所有人', s.hotkeys.toggleAllChat],
            ['togglePerWord', '切换逐字发送', s.hotkeys.togglePerWord],
            ['emergencyStop', '紧急停止', s.hotkeys.emergencyStop],
          ]
            .map(
              ([key, lbl, val]) => `
            <div class="pref-row">
              <div class="pref-meta"><div class="pref-label">${lbl}</div></div>
              <div class="pref-ctrl"><input class="field sm w-md" data-hk="${key}" value="${esc(val)}" /></div>
            </div>`
            )
            .join('')}
        </div>
      </section>

      <section class="section">
        <div class="section-head"><span class="section-title">外观与驻留</span></div>
        <div class="list-surface">
          <div class="pref-row">
            <div class="pref-meta"><div class="pref-label">主题模式</div></div>
            <div class="pref-ctrl">
              <div class="seg">
                <button data-theme-set="system" class="${s.theme === 'system' ? 'active' : ''}">跟随系统</button>
                <button data-theme-set="light" class="${s.theme === 'light' ? 'active' : ''}">浅色</button>
                <button data-theme-set="dark" class="${s.theme === 'dark' ? 'active' : ''}">深色</button>
              </div>
            </div>
          </div>
          <div class="pref-row">
            <div class="pref-meta"><div class="pref-label">关闭窗口时最小化到托盘</div><div class="pref-hint">保持热键监听常驻后台（借鉴 tern daemon 生命周期）</div></div>
            <div class="pref-ctrl"><button class="switch" role="switch" id="sw-tray" aria-checked="${s.minimizeToTray}"></button></div>
          </div>
          <div class="pref-row">
            <div class="pref-meta"><div class="pref-label">HUD 浮窗位置</div><div class="pref-hint">默认右上角以避开 LOL 右下角小地图，且已启用鼠标穿透</div></div>
            <div class="pref-ctrl">
              <div class="seg">
                <button data-hud-pos="top-right" class="${s.hudPosition === 'top-right' ? 'active' : ''}">右上角</button>
                <button data-hud-pos="top-center" class="${s.hudPosition === 'top-center' ? 'active' : ''}">顶部居中</button>
                <button data-hud-pos="bottom-left" class="${s.hudPosition === 'bottom-left' ? 'active' : ''}">左下角</button>
              </div>
            </div>
          </div>
          <div class="pref-row">
            <div class="pref-meta"><div class="pref-label">开机自动启动</div></div>
            <div class="pref-ctrl"><button class="switch" role="switch" id="sw-autostart" aria-checked="${state.autostart}"></button></div>
          </div>
          <div class="pref-row">
            <div class="pref-meta"><div class="pref-label">操作时弹出无焦点玻璃 HUD</div></div>
            <div class="pref-ctrl"><button class="switch" role="switch" id="sw-hud" aria-checked="${s.showHudOnAction}"></button></div>
          </div>
        </div>
      </section>

      <section class="section">
        <div class="section-head">
          <span class="section-title">运行环境诊断与更新</span>
          <button class="btn sm" id="btn-check-upd">${icon('refresh', 13)}<span>检查更新</span></button>
        </div>
        <div class="list-surface">
          <div class="diag-grid">
            <div class="diag-k">系统 / 架构</div><div class="diag-v">${esc(d?.os)} / ${esc(d?.arch)}</div>
            <div class="diag-k">输入后端</div><div class="diag-v">${esc(d?.inputBackend)}</div>
            <div class="diag-k">管理员权限</div><div class="diag-v">${d?.isElevated ? '是（可向管理员游戏发送按键）' : '否（若游戏为管理员，请提权启动）'}</div>
            <div class="diag-k">配置文件</div><div class="diag-v mono selectable">${esc(d?.settingsPath)}</div>
            <div class="diag-k">词库文件</div><div class="diag-v mono selectable">${esc(d?.libraryPath)}</div>
          </div>
        </div>
      </section>

      <div style="display:flex;justify-content:flex-end">
        <button class="btn accent" id="btn-save-settings">保存设置并重载热键</button>
      </div>
    </div>
  `;

  panel.querySelectorAll('[data-method]').forEach((b) =>
    b.addEventListener('click', () => persistSettings((c) => { c.send.sendMethod = b.dataset.method; }))
  );
  panel.querySelectorAll('[data-theme-set]').forEach((b) =>
    b.addEventListener('click', () => persistSettings((c) => { c.theme = b.dataset.themeSet; }))
  );
  panel.querySelectorAll('[data-hud-pos]').forEach((b) =>
    b.addEventListener('click', () => persistSettings((c) => { c.hudPosition = b.dataset.hudPos; }))
  );
  panel.querySelector('#sw-verify-hwnd').addEventListener('click', () =>
    persistSettings((c) => { c.send.verifyTargetWindow = !c.send.verifyTargetWindow; })
  );
  panel.querySelector('#sw-autostart').addEventListener('click', async () => {
    try {
      state.autostart = await invoke('set_autostart', { enabled: !state.autostart });
      toast(state.autostart ? '已开启开机自启动' : '已关闭开机自启动');
      render();
    } catch (err) {
      toast(String(err.message || err), 'bad');
    }
  });
  panel.querySelector('#sw-restore-cb').addEventListener('click', () =>
    persistSettings((c) => { c.send.restoreClipboard = !c.send.restoreClipboard; })
  );
  panel.querySelector('#sw-shuffle').addEventListener('click', () =>
    persistSettings((c) => { c.send.noRepeatShuffle = !c.send.noRepeatShuffle; })
  );
  panel.querySelector('#sw-tray').addEventListener('click', () =>
    persistSettings((c) => { c.minimizeToTray = !c.minimizeToTray; })
  );
  panel.querySelector('#sw-hud').addEventListener('click', () =>
    persistSettings((c) => { c.showHudOnAction = !c.showHudOnAction; })
  );
  panel.querySelector('#btn-save-settings').addEventListener('click', () =>
    persistSettings((c) => {
      c.send.chatPrefix = panel.querySelector('#p-team').value;
      c.send.allChatPrefix = panel.querySelector('#p-all').value;
      c.send.openChatDelayMs = Number(panel.querySelector('#d-open').value) || 0;
      c.send.beforeEnterDelayMs = Number(panel.querySelector('#d-enter').value) || 0;
      c.send.perWordDelayMs = Number(panel.querySelector('#d-per').value) || 220;
      c.send.clipboardRestoreDelayMs = Number(panel.querySelector('#d-cb').value) || 140;
      c.send.cooldownMs = Number(panel.querySelector('#d-cool').value) || 0;
      c.windowTitleFilter = panel.querySelector('#win-filter').value.trim();
      panel.querySelectorAll('[data-hk]').forEach((inp) => {
        c.hotkeys[inp.dataset.hk] = inp.value.trim();
      });
    }, '设置已保存并重新注册热键')
  );
  panel.querySelector('#btn-check-upd').addEventListener('click', async () => {
    try {
      const info = await invoke('check_updates');
      state.updateInfo = info;
      if (info.hasUpdate) {
        toast(`发现新版本 v${info.latestVersion}`, 'ok');
        state.route = 'overview';
        render();
      } else {
        toast(`已是最新版本 v${info.currentVersion}`);
      }
    } catch (err) {
      toast(String(err.message || err), 'bad');
    }
  });
}

/* ==================== Command Palette (⌘/Ctrl+K) ==================== */
function paletteItems() {
  const items = [
    { group: '快速操作', label: '触发 AI 截图回击', hint: state.settings.hotkeys.aiSnip, icon: 'crop', run: () => invoke('start_ai_snip') },
    { group: '快速操作', label: '重识上次聊天区域', hint: state.settings.hotkeys.quickResnip, icon: 'refresh', run: () => invoke('quick_resnip').then((r) => toast(`重识完成：${r}`)).catch((e) => toast(String(e.message || e), 'warn')) },
    { group: '快速操作', label: '从默认词库随机发送', hint: state.settings.hotkeys.primaryF2, icon: 'send', run: () => invoke('trigger_category_random', { categoryName: '默认词库' }) },
    { group: '快速操作', label: '切换所有人模式 (/all)', hint: state.settings.send.isAllChat ? '当前开' : '当前关', icon: 'bolt', run: () => persistSettings((c) => { c.send.isAllChat = !c.send.isAllChat; }) },
    { group: '快速操作', label: '切换逐字发送模式', hint: state.settings.send.isPerWord ? '当前开' : '当前关', icon: 'bolt', run: () => persistSettings((c) => { c.send.isPerWord = !c.send.isPerWord; }) },
    { group: '快速操作', label: '紧急停止发送', hint: state.settings.hotkeys.emergencyStop, icon: 'stop', run: () => invoke('emergency_stop') },
    { group: '导航', label: '总览与热键', icon: 'home', run: () => { state.route = 'overview'; render(); } },
    { group: '导航', label: 'AI 与 OCR 设置', icon: 'cpu', run: () => { state.route = 'ai'; render(); } },
    { group: '导航', label: '发送与高级设置', icon: 'sliders', run: () => { state.route = 'settings'; render(); } },
    ...(state.library?.categories || []).map((c) => ({
      group: '词库',
      label: c.name,
      hint: `${c.words.length} 条`,
      icon: 'book',
      run: () => { state.route = `lib:${c.id}`; render(); },
    })),
    { group: '外观', label: '切换到浅色主题', icon: 'sun', run: () => persistSettings((c) => { c.theme = 'light'; }) },
    { group: '外观', label: '切换到深色主题', icon: 'moon', run: () => persistSettings((c) => { c.theme = 'dark'; }) },
  ];
  const q = state.palQuery.trim().toLowerCase();
  return q ? items.filter((it) => it.label.toLowerCase().includes(q) || it.group.toLowerCase().includes(q)) : items;
}

function openPalette() {
  state.palOpen = true;
  state.palQuery = '';
  state.palIdx = 0;
  const el = document.getElementById('palette');
  el.hidden = false;
  document.getElementById('pal-icon').innerHTML = icon('search', 16);
  const inp = document.getElementById('pal-input');
  inp.value = '';
  renderPalette();
  inp.focus();
}

function closePalette() {
  state.palOpen = false;
  document.getElementById('palette').hidden = true;
}

function renderPalette() {
  const list = document.getElementById('pal-list');
  const items = paletteItems();
  if (!items.length) {
    list.innerHTML = `<div class="empty-state" style="padding:28px">无匹配命令</div>`;
    return;
  }
  state.palIdx = Math.min(state.palIdx, items.length - 1);
  let lastGroup = '';
  list.innerHTML = items
    .map((it, idx) => {
      const head = it.group !== lastGroup ? `<div class="ck-group">${esc(it.group)}</div>` : '';
      lastGroup = it.group;
      return `${head}<button class="ck-item" role="option" aria-selected="${idx === state.palIdx}" data-pal-idx="${idx}">
        ${icon(it.icon, 14)}
        <span class="ck-label">${esc(it.label)}</span>
        ${it.hint ? `<span class="ck-hint">${esc(it.hint)}</span>` : ''}
      </button>`;
    })
    .join('');
  list.querySelectorAll('[data-pal-idx]').forEach((btn) => {
    btn.addEventListener('click', () => {
      const item = items[Number(btn.dataset.palIdx)];
      closePalette();
      item?.run();
    });
  });
}

function render() {
  if (!state.settings) return;
  renderSidebar();
  renderTopbar();
  const panel = document.getElementById('panel');
  const cat = currentCategory();
  if (cat) renderLibrary(panel, cat);
  else if (state.route === 'ai') renderAi(panel);
  else if (state.route === 'settings') renderSettings(panel);
  else renderOverview(panel);
}

/* ==================== Global Events & Boot ==================== */
document.addEventListener('click', (e) => {
  if (!e.target.closest('.popover') && !e.target.closest('[data-act="copyto"]')) {
    closePopover();
  }
});

document.getElementById('palette').addEventListener('click', (e) => {
  if (e.target.id === 'palette') closePalette();
});

document.getElementById('pal-input').addEventListener('input', (e) => {
  state.palQuery = e.target.value;
  state.palIdx = 0;
  renderPalette();
});

document.addEventListener('keydown', (e) => {
  if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
    e.preventDefault();
    if (state.palOpen) closePalette();
    else openPalette();
    return;
  }
  if (!state.palOpen) return;
  const items = paletteItems();
  if (e.key === 'Escape') {
    closePalette();
  } else if (e.key === 'ArrowDown') {
    e.preventDefault();
    state.palIdx = (state.palIdx + 1) % Math.max(1, items.length);
    renderPalette();
  } else if (e.key === 'ArrowUp') {
    e.preventDefault();
    state.palIdx = (state.palIdx - 1 + Math.max(1, items.length)) % Math.max(1, items.length);
    renderPalette();
  } else if (e.key === 'Enter' && items[state.palIdx]) {
    e.preventDefault();
    const chosen = items[state.palIdx];
    closePalette();
    chosen.run();
  }
});

window.matchMedia('(prefers-color-scheme: dark)').addEventListener('change', () => applyTheme());

(async function boot() {
  await refreshBootstrap(false);
  await listen('state-changed', () => refreshBootstrap(true));
  await listen('update-available', (event) => {
    state.updateInfo = event.payload;
    toast(`发现新版本 v${event.payload.latestVersion}`, 'ok');
    render();
  });
})();
