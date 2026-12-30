// Unified Tauri v2 IPC bridge with a safe mock fallback for browser preview/QA.

const isTauri = () => Boolean(window.__TAURI__ && window.__TAURI__.core && window.__TAURI__.core.invoke);

export const IS_MOCK = !isTauri();

function createMockState() {
  const defaultId = 'cat-default';
  const customId = 'cat-custom';
  return {
    settings: {
      schemaVersion: 2,
      theme: 'system',
      reduceMotion: false,
      f2Mode: 'ai-snip',
      hudPosition: 'top-right',
      windowTitleFilter: '',
      lastCrop: { x: 0.02, y: 0.62, width: 0.28, height: 0.22 },
      minimizeToTray: true,
      showHudOnAction: true,
      checkUpdatesOnStart: true,
      githubRepo: 'Mongovane/ZuAnBot',
      hotkeys: {
        primaryF2: 'F2',
        customLibrary: 'F3',
        aiSnip: 'F4',
        quickResnip: 'F6',
        toggleAllChat: 'F11',
        togglePerWord: 'F12',
        emergencyStop: 'Ctrl+Shift+X',
      },
      send: {
        isAllChat: false,
        isPerWord: false,
        sendMethod: 'clipboard-paste',
        chatPrefix: '',
        allChatPrefix: '/all ',
        openChatDelayMs: 80,
        beforeEnterDelayMs: 60,
        perWordDelayMs: 220,
        clipboardRestoreDelayMs: 140,
        cooldownMs: 350,
        restoreClipboard: true,
        noRepeatShuffle: true,
        verifyTargetWindow: true,
      },
      ai: {
        enabled: true,
        baseUrl: 'https://api.x.ai/v1',
        model: 'grok-3-fast',
        systemPrompt:
          '你是一个幽默、反应快的英雄联盟玩家。请针对对方的话给出简短、机智且不涉及人身攻击或违规词的回应。只输出回复本身，不要引号或解释，不超过20个字。',
        timeoutSecs: 15,
        maxTokens: 120,
        temperaturePercent: 85,
        candidatesCount: 1,
        autoSend: true,
        includeOcrInHud: true,
      },
      ocr: {
        language: 'zh-Hans-CN',
        minChars: 2,
        stripTimestamps: true,
      },
    },
    library: {
      schemaVersion: 2,
      categories: [
        {
          id: defaultId,
          name: '默认词库',
          words: [
            { id: 'w-1', content: '稳住别急，等我打完这波野', pinned: false, tags: [] },
            { id: 'w-2', content: '补刀比打架重要，先发育到三件套', pinned: false, tags: [] },
            { id: 'w-3', content: '这波我背锅，下波团看我开', pinned: false, tags: [] },
            { id: 'w-4', content: '对线期先做好视野，别压太深', pinned: false, tags: [] },
            { id: 'w-5', content: '龙快刷了，提前十秒落位', pinned: false, tags: [] },
          ],
        },
        {
          id: customId,
          name: '自定义词库',
          words: [
            { id: 'w-c1', content: '打得不错，下波继续配合', pinned: false, tags: [] },
            { id: 'w-c2', content: '先推中线再转小龙', pinned: false, tags: [] },
          ],
        },
      ],
    },
    history: [
      {
        id: 'h-1',
        timestamp: '16:38:12',
        source: 'ai-snip',
        ocrText: '中路怎么又没来支援',
        replyText: '刚清完兵线，下波河道我先到',
        allChat: false,
        success: true,
        error: null,
      },
      {
        id: 'h-2',
        timestamp: '16:35:04',
        source: 'default-library',
        ocrText: null,
        replyText: '补刀比打架重要，先发育到三件套',
        allChat: true,
        success: true,
        error: null,
      },
    ],
    hotkeys: [
      { id: 'primary_f2', label: '主热键 (默认词库 / 智能截图)', accelerator: 'F2', registered: true, error: null },
      { id: 'custom_library', label: '自定义词库', accelerator: 'F3', registered: true, error: null },
      { id: 'ai_snip', label: 'AI 截图回击', accelerator: 'F4', registered: true, error: null },
      { id: 'quick_resnip', label: '一键重识上次区域', accelerator: 'F6', registered: true, error: null },
      { id: 'toggle_all_chat', label: '切换所有人 (/all)', accelerator: 'F11', registered: true, error: null },
      { id: 'toggle_per_word', label: '切换逐字发送', accelerator: 'F12', registered: false, error: '预览模式模拟冲突：已被其他程序占用' },
      { id: 'emergency_stop', label: '紧急停止发送', accelerator: 'Ctrl+Shift+X', registered: true, error: null },
    ],
    lastCandidates: ['刚清完兵线，马上来河道', '稳住发育，龙团见', '这波先推线再支援'],
    hasApiKey: true,
    autostart: false,
    notice: null,
    diagnostics: {
      os: 'windows',
      arch: 'x86_64',
      appVersion: '4.0.0',
      dataDir: 'C:\\Users\\Demo\\AppData\\Local\\EchoSnap',
      settingsPath: 'C:\\Users\\Demo\\AppData\\Local\\EchoSnap\\settings.json',
      libraryPath: 'C:\\Users\\Demo\\AppData\\Local\\EchoSnap\\wordsLibrary.json',
      isElevated: false,
      foregroundBlockedByUipi: false,
      ocrBackend: 'Windows WinRT OcrEngine (MTA + 小字增强)',
      ocrLanguages: ['zh-Hans-CN', 'en-US'],
      secretBackend: 'Windows 凭据管理器',
      hasApiKey: true,
      inputBackend: 'Win32 SendInput (含扫描码) + 文本/图片剪贴板保护',
    },
  };
}

let mockDb = IS_MOCK ? createMockState() : null;
const mockListeners = new Map();

function uid() {
  return 'id-' + Math.random().toString(36).slice(2, 10);
}

function sanitize(raw) {
  return String(raw || '')
    .replace(/[\0\r\uFEFF]/g, '')
    .replace(/\s+/g, ' ')
    .trim();
}

async function mockInvoke(cmd, args = {}) {
  switch (cmd) {
    case 'get_bootstrap':
      return structuredClone(mockDb);
    case 'save_settings':
      mockDb.settings = structuredClone(args.settings);
      return structuredClone(mockDb.hotkeys);
    case 'set_api_key':
      mockDb.hasApiKey = Boolean(args.apiKey && args.apiKey.trim());
      mockDb.diagnostics.hasApiKey = mockDb.hasApiKey;
      return mockDb.hasApiKey;
    case 'delete_api_key':
      mockDb.hasApiKey = false;
      mockDb.diagnostics.hasApiKey = false;
      return null;
    case 'test_ai_connection':
      return '刚清完这波线，马上到场支援！';
    case 'add_category': {
      const name = sanitize(args.name);
      if (!name) throw new Error('分类名称不能为空');
      if (mockDb.library.categories.some((c) => c.name === name)) throw new Error(`分类「${name}」已存在`);
      const cat = { id: uid(), name, words: [] };
      mockDb.library.categories.push(cat);
      return structuredClone(cat);
    }
    case 'rename_category': {
      const name = sanitize(args.newName);
      const cat = mockDb.library.categories.find((c) => c.id === args.categoryId);
      if (cat && name) cat.name = name;
      return null;
    }
    case 'delete_category':
      mockDb.library.categories = mockDb.library.categories.filter((c) => c.id !== args.categoryId);
      return null;
    case 'add_word': {
      const content = sanitize(args.content);
      if (!content) throw new Error('词条内容不能为空');
      const cat = mockDb.library.categories.find((c) => c.id === args.categoryId);
      if (!cat) throw new Error('分类不存在');
      if (cat.words.some((w) => w.content === content)) throw new Error('该词条已存在');
      const w = { id: uid(), content, pinned: false, tags: [] };
      cat.words.unshift(w);
      return structuredClone(w);
    }
    case 'update_word': {
      const content = sanitize(args.content);
      if (!content) throw new Error('词条内容不能为空');
      const cat = mockDb.library.categories.find((c) => c.id === args.categoryId);
      const w = cat && cat.words.find((item) => item.id === args.wordId);
      if (w) w.content = content;
      return null;
    }
    case 'delete_word': {
      const cat = mockDb.library.categories.find((c) => c.id === args.categoryId);
      if (cat) cat.words = cat.words.filter((w) => w.id !== args.wordId);
      return null;
    }
    case 'copy_word_to_category': {
      const src = mockDb.library.categories.find((c) => c.id === args.sourceCategoryId);
      const dst = mockDb.library.categories.find((c) => c.id === args.targetCategoryId);
      const w = src && src.words.find((item) => item.id === args.wordId);
      if (!dst || !w) throw new Error('目标分类或词条不存在');
      if (dst.words.some((item) => item.content === w.content)) throw new Error('目标分类已存在相同词条');
      dst.words.unshift({ id: uid(), content: w.content, pinned: false, tags: [] });
      return null;
    }
    case 'batch_import_words': {
      const cat = mockDb.library.categories.find((c) => c.id === args.categoryId);
      if (!cat) throw new Error('分类不存在');
      const lines = String(args.rawText || '').split(/\r?\n/);
      const seen = new Set(cat.words.map((w) => w.content));
      const report = { added: 0, skippedEmpty: 0, skippedDuplicate: 0, skippedTooLong: 0, sanitizedCount: 0 };
      const batch = [];
      for (const line of lines) {
        const cleaned = sanitize(line);
        if (cleaned !== line.trim()) report.sanitizedCount++;
        if (!cleaned) { report.skippedEmpty++; continue; }
        if (cleaned.length > 200) { report.skippedTooLong++; continue; }
        if (seen.has(cleaned)) { report.skippedDuplicate++; continue; }
        seen.add(cleaned);
        batch.push({ id: uid(), content: cleaned, pinned: false, tags: [] });
        report.added++;
      }
      cat.words.push(...batch);
      return report;
    }
    case 'trigger_send_phrase':
      mockDb.history.unshift({
        id: uid(),
        timestamp: new Date().toTimeString().slice(0, 8),
        source: 'manual',
        ocrText: null,
        replyText: args.content,
        allChat: mockDb.settings.send.isAllChat,
        success: true,
        error: null,
      });
      return null;
    case 'trigger_category_random': {
      const cat = mockDb.library.categories.find((c) => c.name === args.categoryName);
      if (cat && cat.words.length) {
        const pick = cat.words[Math.floor(Math.random() * cat.words.length)].content;
        mockDb.history.unshift({
          id: uid(),
          timestamp: new Date().toTimeString().slice(0, 8),
          source: args.categoryName === '自定义词库' ? 'custom-library' : 'default-library',
          ocrText: null,
          replyText: pick,
          allChat: mockDb.settings.send.isAllChat,
          success: true,
          error: null,
        });
      }
      return null;
    }
    case 'start_ai_snip':
    case 'show_overlay_window':
      return null;
    case 'quick_resnip':
      return '刚清完这波线，马上到场！';
    case 'export_library_json':
      return JSON.stringify(mockDb.library, null, 2);
    case 'import_library_json': {
      const parsed = JSON.parse(args.rawJson);
      const cats = parsed.categories || parsed.Categories || [];
      const report = { added: 0, skippedEmpty: 0, skippedDuplicate: 0, skippedTooLong: 0, sanitizedCount: 0 };
      for (const sc of cats) {
        const name = sc.name || sc.CategoryName || '导入分类';
        let dst = mockDb.library.categories.find((c) => c.name === name);
        if (!dst) {
          dst = { id: uid(), name, words: [] };
          mockDb.library.categories.push(dst);
        }
        const seen = new Set(dst.words.map((w) => w.content));
        for (const w of sc.words || sc.Words || []) {
          const c = sanitize(w.content ?? w.Content);
          if (!c) { report.skippedEmpty++; continue; }
          if (seen.has(c)) { report.skippedDuplicate++; continue; }
          seen.add(c);
          dst.words.push({ id: uid(), content: c, pinned: false, tags: [] });
          report.added++;
        }
      }
      return report;
    }
    case 'get_last_hud':
      return null;
    case 'get_autostart':
      return mockDb.autostart;
    case 'set_autostart':
      mockDb.autostart = Boolean(args.enabled);
      return mockDb.autostart;
    case 'emergency_stop':
      return null;
    case 'clear_history':
      mockDb.history = [];
      return null;
    case 'check_updates':
      return {
        currentVersion: '4.0.0',
        latestVersion: '4.0.0',
        hasUpdate: false,
        releaseUrl: 'https://github.com/Mongovane/ZuAnBot/releases',
        releaseNotes: '当前预览为最新重构版本',
        downloadUrl: null,
        sha256: null,
      };
    case 'get_diagnostics':
      return structuredClone(mockDb.diagnostics);
    case 'get_overlay_frame':
      return { dataUrl: '', blackWarning: false, monitorName: 'Preview' };
    default:
      return null;
  }
}

export async function invoke(cmd, args = {}) {
  if (isTauri()) {
    return window.__TAURI__.core.invoke(cmd, args);
  }
  return mockInvoke(cmd, args);
}

export async function listen(eventName, handler) {
  if (isTauri() && window.__TAURI__.event && window.__TAURI__.event.listen) {
    return window.__TAURI__.event.listen(eventName, handler);
  }
  if (!mockListeners.has(eventName)) mockListeners.set(eventName, []);
  mockListeners.get(eventName).push(handler);
  return () => {
    const arr = mockListeners.get(eventName) || [];
    mockListeners.set(eventName, arr.filter((fn) => fn !== handler));
  };
}

export async function openExternal(url) {
  if (isTauri() && window.__TAURI__.opener && window.__TAURI__.opener.openUrl) {
    return window.__TAURI__.opener.openUrl(url);
  }
  window.open(url, '_blank', 'noopener');
}
