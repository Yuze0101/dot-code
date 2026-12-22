# Dot Code UI

The Native Shell (NSH) application for Dot Code. The screen is TSX, styled with
`nsh-glyph`, and backed by a Rust `nshm` crate that talks to `dot-code-host`.

```sh
nsh run crates/ui                 # desktop
nsh run crates/ui --target tui    # terminal
nsh run crates/ui/Showcase.tsx    # P0 + P1 + P2 component showcase, desktop
nsh run crates/ui/Showcase.tsx --target tui
nsh check crates/ui
nsh check crates/ui/Showcase.tsx
nsh test crates/ui
nsh test crates/ui --target tui
```

`App.tsx` mounts the workspace. `src/workspace.tsx` coordinates the workspace
and host calls; `src/workspace-parts.tsx` holds the status bar, session rail,
transcript, composer, and interaction gate; `src/workspace-dialogs.tsx` holds
the model, session, project, and attachment dialogs; `src/workspace-types.ts`
and `src/workspace-state.ts` hold shared types and snapshot parsing.
`src/components/` holds the project components, and `ext/dot-code-native`
exposes the host-backed `Workbench` class. The showcase entry is
`Showcase.tsx` with its state matrices in `src/showcase.tsx`,
`src/showcase-p1.tsx` and `src/showcase-p2.tsx`. It is the visual acceptance
route for the P0, P1 and P2 components across ASCII, Amber and Monochrome
themes and Light, Dark and System modes. Generated NSH files stay in
`crates/ui/.nsh/`.

Project components import only `nsh`, `nsh-glyph` and local helpers:

- P0: `ProjectPicker`, `TrustPrompt`, `ModelEffortPicker`, `PlanCard`,
  `PlanHandoff`, `ApprovalCard`, `ThinkingBlock`, `ContextMeter`,
  `CheckpointActions`, `UndoPreviewDialog`, `ActivityInbox`, `ProviderCard`,
  `OAuthDeviceFlow`, and `QuestionCard`.
- P1: `HomeStart`, `SideQuestionSheet`, `ApprovalQueue`, `PermissionRuleRow`,
  `AutoApproveRow`, `CompactionDivider`, `SubagentBar`, `SubagentChip`,
  `JobRow`, `UsageLimitBanner`, `SessionRecapCard`, `TurnStatsRow`,
  `CheckpointTimeline`, `RewindButton`, `SessionInfoPanel`, `BranchSelector`,
  `FilePreviewPane`, `TurnDoneToast`, `ProviderNotice`, `TerminalTabs`, and
  `IntegrationList`.
- P2: `HighlightsDialog`, `RecoveryCard`, `IncomingMessageRow`,
  `ReviewHeader`, `SessionForkDialog`, `WorktreeBadge`, `GitActionMenu`,
  `CommitBox`, and `ToolPermissionsTable`.
- Project-level assembly: `SettingsWindow`, composed from `SettingsList`,
  `ThemeSwatches`, `Switch`, `ToggleGroup`, `Input`, `ListPicker`, `Kbd`,
  `KeyValueList` and `NoticeBanner`.

The workspace shows `WAITING` only for real pending approvals or questions.
Approvals default to off (`allow_all`); the model settings dialog can switch
the policy. Unavailable capabilities stay disabled with a reason rather than
rendering fake controls. `Ctrl+,` and the command palette open `SettingsWindow`
with eight pages, immediate-apply host callbacks, live shortcut filtering,
wrapping narrow navigation and explicit disabled reasons.

Run `scripts/e2e/run.sh` from the repository root for the local desktop and
TUI acceptance fixture.

The UI depends on the published `nsh-glyph` 0.5.0 from crates.io; no local
path dependency is committed.

## 国际化（i18n）

Dot Code 使用 nsh 0.10.1 自带的 i18n，不引入额外库。翻译文件放在
`crates/ui/locales/`，`nsh.json` 的 `locales` 声明应用提供的语言：

```json
{
  "locales": ["en", "zh-CN"]
}
```

当前使用 rust-i18n 的 `_version: 1` 每语言一文件格式（JSON、YAML 或
TOML 均可）。语言标签取文件名，例如 `locales/zh.json` 提供 `zh`；
对象会扁平化为点分 key，例如：

```json
{
  "_version": 1,
  "home": {
    "subtitle": {
      "project": "Start a new chat in %{project} / %{branch}"
    }
  }
}
```

对应的 TypeScript key 是 `home.subtitle.project`，参数写作
`t("home.subtitle.project", { project, branch })`。`%{name}` 参数必须在所有
语言中保持一致；`nsh check` 会从 `locales/` 生成
`.nsh/types/nsh/translations.d.ts`，并检查 key 与参数类型。该生成目录不提交。
源码中不写注释，翻译文件只看 key、文案和参数。

key 约定为稳定的语义路径 `<area>.<surface>.<item>`，例如
`settings.language.label`、`home.empty.title`、`components.approval_card.kind.command`、
`workspace.parts.status.idle`、`dialogs.model.profile_credential`、`host.errors.session_busy`，
不要用英文原文当 key。同一 key 的所有语言文件必须齐全，避免某语言悄悄回退。
`en.json` 与 `zh.json` 的 key 集合和 `%{name}` 参数必须完全一致。

### nsh i18n API 与回退

从 `nsh/i18n` 导入：

- `t(key, options?)`：读取当前语言文案；`options.locale` 可临时指定语言。
  它订阅语言与翻译变更，切换后自动重渲染。
- `setLocale(tag | null)`：设置应用语言；传 `null` 跟随系统语言。
- `locale()`：来自 `nsh`，返回当前生效的 BCP 47 标签，是响应式值。
- `availableLocales()`：返回应用实际提供翻译的语言，排序后的数组。
- `addTranslations(map)`：运行时合并翻译；已有语言的给定 key 被覆盖，
  其他 key 保留，新语言被加入。常用于扩展包或异步加载。

回退由 nsh 处理：先查精确语言，再逐级去掉末尾子标签
（`zh-Hant-TW` → `zh-Hant` → `zh`），然后回退到 `en`；仍找不到时显示
`<locale>.<key>`，开发构建还会记录一次缺失警告。因此 `zh-CN`、`zh-TW`
都能使用 `locales/zh.json`，新增地区变体时可按需再建 `zh-CN.json` 等文件。

### 语言设置与持久化

设置窗口的「通用 → 启动与语言 → 界面语言」提供跟随系统、English 和
简体中文。选项来自 `src/i18n.ts`：`languageOptions()` 用
`availableLocales()` 过滤应用实际提供的语言，切换时调用 `setLocale()`。
当前选择通过 `nsh/storage` 的 `dot-code.language` 键保存（桌面/TUI 为
应用数据目录中的 `storage.json`，Web 为 `localStorage`）。
`App.tsx` 在启动时调用 `restoreLanguagePreference()`，选择「跟随系统」
时不写死语言，`setLocale(null)` 让 nsh 按 `localeSettings().languages`
选择首个有翻译的语言。

### 新增文案与语言

1. 在 `locales/en.json` 与所有已有语言文件中加同一 key，必要时补参数。
2. 在界面中调用 `t()`；组件不要缓存返回的字符串，直接渲染或在 handler 中调用。
3. 新增语言时创建 `locales/<tag>.json`（或从 `_version: 1` 迁移为单文件
   `_version: 2`），把它加入 `nsh.json` 的 `locales`，并在
   `src/i18n.ts` 的 `LANGUAGE_CHOICES` 加一个可选项。
4. 运行 `nsh check crates/ui` 检查生成类型，再运行
   `nsh test crates/ui` 与 `nsh test crates/ui --target tui` 验证桌面和 TUI。

### 覆盖范围与宿主文案

界面层已全部通过 `t()` 取文案：工作区状态栏、侧栏、转录、工具输出/差异视图、
输入框、命令面板、全部设置页面、模型/项目/会话/附件对话框，以及 `src/components/`
下的全部 P0/P1/P2 项目组件（含无障碍标签、占位符、空态、错误与动态句子）。
`Showcase.tsx` 的演示控件、分区标题与校验提示也使用同一套 `t()`；`Showcase` 中
模拟模型/宿主返回的演示数据（示例指令、对话、提交信息、发布说明、演示错误文本）
保持原文，属于 fixture 数据。

宿主与本机适配层返回的固定错误、状态与凭据文案在 `src/host-messages.ts` 中映射为
`host.*` 翻译 key，覆盖 session/项目/模型/连接/OAuth/输出/审批/问题等固定消息；
`ext/dot-code-native` 的原生文件对话框标签通过 Rust 侧 `nsh_core::t!` 读取同一份
`locales/`。未知的外部错误（供应商、网络、模型或工具输出）、模型生成的回复、用户
输入与工具输出保持原文，不做 UI 翻译。

### 验证

- `nsh check crates/ui`：检查生成的翻译 key 与参数类型。
- `nsh test crates/ui` 与 `nsh test crates/ui --target tui`：验证桌面与 TUI，
  包括语言切换、回退和界面回归。
