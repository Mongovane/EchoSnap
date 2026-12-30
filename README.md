# EchoSnap（回响快语）

基于 **Rust + Tauri v2** 重构的桌面版游戏快捷发言与 AI 截图回击工具（前身为 `Mongovane/ZuAnBot`）。界面与工程规范参考 [stencil-hq/tern](https://github.com/stencil-hq/tern) 的 **Geist Glass** 设计系统（MIT），在保留原版全部词库管理能力的同时，完整实现 **「截图 → 本地 WinRT OCR → xAI (`grok-3-fast`) / OpenAI 兼容模型 → 自动回击」** 工作流，并修复了原 C# 实现中的稳定性、兼容性与安全性问题。

> **命名说明**：新名称 **EchoSnap**（回响快语）对应产品的两个核心能力：**Echo**（对游戏聊天的机智回响与快捷语料）+ **Snap**（一键冻结截图与瞬间响应）。原有 `ZuAnBot` 用户数据目录 `%LOCALAPPDATA%\ZuAnBot\wordsLibrary.json` 与凭据条目会自动无缝迁移，无需手动导出。

---

## 目录结构（借鉴 `tern` 的 `lib/` 与 `app/` 分层）

```text
EchoSnap/
├── Cargo.toml                  # Workspace 根配置
├── .github/workflows/ci.yml    # Windows / macOS 自动检查、单测与 Windows 安装包构建
├── crates/
│   ├── echosnap-core/          # 纯 Rust 领域核心（零 UI / OS 依赖，可全平台单测）
│   │   ├── models.rs           # 词库、稀疏设置、热键、HUD、历史、诊断模型
│   │   ├── validation.rs       # 异常空字符 \0 清洗、字数校验、HTTPS 校验、AI 回复清理
│   │   ├── storage.rs          # 同目录原子写入、损坏备份隔离、旧版 PascalCase 与目录自动迁移、Sparse 配置
│   │   ├── selector.rs         # 洗牌防连重随机选择器（Shuffle Bag）
│   │   ├── ocr_clean.rs        # 聊天时间戳去除、中文多余空格压缩、噪声过滤
│   │   ├── ai.rs               # xAI (grok-3-fast) 及任意 OpenAI 兼容接口客户端
│   │   ├── sender.rs           # 整句/逐字分片、单飞锁、冷却防抖、紧急停止协调器
│   │   └── updater.rs          # HTTPS GitHub Releases 更新检查（semver）与 SHA-256 校验
│   └── echosnap-platform/      # 跨平台系统适配层（Windows 优先）
│       ├── capture.rs          # xcap 多屏 DPI 自适应截图、归一化裁剪、纯黑帧检测（独占全屏提醒）
│       ├── ocr.rs              # Windows WinRT OcrEngine 纯内存流识别（zh-Hans-CN 回退、超大图自动缩放）
│       ├── input.rs            # Win32 SendInput（含硬件扫描码）+ 剪贴板 Ctrl+V 恢复机制
│       ├── secrets.rs          # Windows 凭据管理器 / macOS Keychain（keyring，兼容读取旧条目）
│       └── elevation.rs        # Windows UIPI 前台管理员窗口检测
└── src-tauri/                  # Tauri v2 桌面壳层 + 零打包 Geist Glass 前端
    ├── tauri.conf.json         # 主窗口、无焦点透明 HUD、NSIS WebView2 引导安装
    ├── capabilities/default.json
    ├── assets/wordsLibrary.json # 迁移自原仓库的 232 条默认词库
    ├── icons/                  # 统一的 EchoSnap 品牌图标（PNG + 多尺寸 Windows ICO）
    └── ui/                     # index.html / overlay.html / hud.html（无 bundler，离线可用）
```

---

## 相比原版修复的 Bug 与功能提升

| 类别 | 原版问题 | EchoSnap v4.0 修复与提升 |
| --- | --- | --- |
| 缺失功能 | 原 `README.md` 规划的截图 → OCR → `grok-3-fast` → 回击未实现 | 新增 `F4` 独立热键（且 `F2` 可一键切换「默认词库 / AI 截图回击」）、全屏冻结框选、内存 WinRT OCR、OpenAI 兼容接口、预览/自动发送双模式 |
| 钩子超时崩溃 | 在 `WH_KEYBOARD_LL` 回调内同步 `Sleep(100)`，易被系统摘钩 | 改用系统级 `RegisterHotKey`（`tauri-plugin-global-shortcut`）+ 后台线程异步发送，冲突不崩溃并在界面高亮提示 |
| 字符截断 | `Word.Content` setter 调用 `Replace('\r', char.MinValue)` 写入 `\0` | 严格清洗 `\0` / `\r` / `\uFEFF` 及控制字符，导入旧版 JSON 时自动修复 |
| 数据丢失 | 读取词库失败直接 `File.Delete` 删库；`File.Copy` 非原子写 | 同目录 `NamedTempFile::persist` 原子写入；损坏文件自动隔离备份为 `.corrupt-<时间戳>.bak` |
| 随机重复 & 弹窗 | `new Random((int)DateTime.Now.Ticks)` 连按重复；空词库弹 `MessageBox` 切出游戏 | Shuffle Bag 洗牌防连续重复；状态与错误仅在右下角无焦点毛玻璃 HUD 提示 |
| 跨分类复制 | `CopyToCommand` 误复制给自身、XAML 缺目标参数 | 显式源/目标分类弹出菜单 + 去重校验 |
| 批量粘贴 | 未 `Trim()`、未去重、倒序插入 | 按原顺序插入、跳过空行/重复/超长项，并弹 toast 显示统计结果 |
| 并发与中断 | 连按热键并发打字乱码；逐字模式无法中止 | 单飞锁 + 冷却防抖 + `Ctrl+Shift+X` 紧急停止 |
| 更新与密钥安全 | 明文 HTTP + 丢失 `costura.zuanbotupdate.exe` 空引用崩溃；API Key 明文存储 | 改走 HTTPS GitHub Releases + `semver` + SHA-256 校验；API Key 加密存入系统凭据管理器 / Keychain |
| Windows 输入法 | `SendKeys` / `Key::Unicode('v')` 导致中文丢字或 `Ctrl+V` 失效 | 默认剪贴板 `VK_CONTROL + VK_V`（含硬件扫描码 + 异常安全恢复原剪贴板），备选 UTF-16 Unicode 直输 |
| 视觉与交互 | 老旧 WPF 虚线网格、高饱和纯蓝选中行、多模态弹窗 | 借鉴 `tern` Geist Glass：单一圆角工作区、1px 发丝线、中性选中板、平直芯片按钮、`Ctrl K` / `⌘K` 命令面板、行内编辑、浅/深双主题 |
| 实测稳定性与防误触 | 后台线程 WinRT 未初始化、HUD 挡 LOL 小地图、切窗串发、PNG 遮罩慢且闪白 | 补全 `CoInitializeEx(MTA)` + 小字放大留边增强；HUD 默认**右上角 + 鼠标穿透 + `WS_EX_NOACTIVATE`** + 冷启动缓存；`JPEG 82` 极速预览 + 加载完成再显示防白闪；AI 请求支持 `Ctrl+Shift+X` 即时中断；发送前校验原 `HWND` 防串窗；支持 `F6` 一键重识上次区域、窗口标题白名单、开机自启、文本/图片双剪贴板保护、多候选预览与词库 JSON 导入导出 |

---

## Windows 兼容说明（Win10 19041+ / Win11）

1. **WebView2 运行时**：`tauri.conf.json` 已开启 `downloadBootstrapper`，Win11 自带，未安装的 Win10 会自动引导安装。
2. **本地中文 OCR 语言包**：WinRT `OcrEngine` 离线免安装，依赖系统中文 OCR 组件。如设置页提示未检测到 `zh-Hans-CN`，请在 **Windows 设置 → 时间和语言 → 语言和区域 → 中文(简体) → 选项 → 添加“光学字符识别”**。
3. **游戏窗口模式**：独占全屏游戏可能拦截桌面截屏（返回黑帧），程序会自动检测纯黑画面并提示切换为 **无边框窗口（Borderless Windowed）**。
4. **管理员权限（UIPI）**：如果目标游戏以管理员身份运行，Windows UIPI 会拦截普通权限程序的 `SendInput`。程序内置检测，如发现前台被拦截会在总览页提示，只需右键「以管理员身份运行」即可。
5. **旧版数据无缝迁移**：首次启动若 `%LOCALAPPDATA%\EchoSnap\wordsLibrary.json` 不存在，会自动检测并迁移 `%LOCALAPPDATA%\ZuAnBot\wordsLibrary.json`（同时兼容读取旧版凭据条目），无需手动操作。

---

## 获取可直接运行的单文件 `EchoSnap.exe`

本工程已针对**双击即用的绿色单文件 `.exe`** 做完配置：
- 前端 HTML / CSS / JS、图标与 232 条默认词库均在编译期**内嵌进 `EchoSnap.exe`**，无需附带任何 `ui/` 目录或 `node_modules`。
- `src-tauri/Cargo.toml`（`[[bin]] name = "EchoSnap"`）与 `tauri.conf.json`（`"mainBinaryName": "EchoSnap"`）已统一产物名。
- `.cargo/config.toml` 已开启 `+crt-static` 静态链接 MSVC C 运行时（避免纯净 Windows 报错缺少 `VCRUNTIME140.dll`），`Cargo.toml` Release Profile 已开启 `opt-level = "s"` + `lto = "thin"` + `strip = true` 压缩体积。
- `windows_subsystem = "windows"` 已启用，双击运行不会闪出黑色命令行窗口。
- 运行依赖：Windows 11 已自带 WebView2；若极少数老旧 Win10 未安装，运行一次 CI 产出的 `EchoSnap-setup.exe`（自动引导安装 WebView2）即可。

### 方式一：GitHub Actions 云端一键出包（推荐，免本地装环境）

1. 将本目录推送到你的 GitHub 仓库（支持 `main` / `master` 分支推送或手动触发 `workflow_dispatch`）。
2. 打开仓库 **Actions → CI → Build Standalone Windows EXE**。
3. 下载产物 `EchoSnap-windows-x64`，解压后直接双击 **`EchoSnap.exe`** 即可运行（同时附带 `EchoSnap-setup.exe` 与 `SHA256SUMS.txt`）。
4. 推送 `v4.0.0` 之类的版本标签时，会自动创建 GitHub Release 并挂载上述文件。

### 方式二：在 Windows 本地一键编译单文件 `EchoSnap.exe`

前置依赖：安装 [Rust stable](https://rustup.rs) 与 Visual Studio Build Tools（勾选「使用 C++ 的桌面开发」）。

双击运行仓库根目录的 **`build-windows.bat`**，或执行：

```powershell
cargo build --release -p echosnap-app --features tauri/custom-protocol --target x86_64-pc-windows-msvc
# 成品路径：target\x86_64-pc-windows-msvc\release\EchoSnap.exe
```

若需要同时生成 NSIS/MSI 安装包：

```powershell
cargo install tauri-cli --version "^2" --locked
cargo tauri build --target x86_64-pc-windows-msvc
```

### 浏览器预览与交互测试（无需 Rust）

```bash
python3 -m http.server 4185 --bind localhost --directory src-tauri/ui
```

- 主界面：`http://localhost:4185/`（支持浅/深色切换、`Ctrl K` / `⌘K` 命令面板、全套增删改查/批量导入/跨分类复制 mock 验证）
- 浮窗 HUD：`http://localhost:4185/hud.html`
- 截图遮罩：`http://localhost:4185/overlay.html`
