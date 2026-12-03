# 更新日志

本文档记录 `agy-tui` 各正式版本的功能新增、体验改进与缺陷修复。

---

## [v0.3.0] - 2026-12-04

本次版本围绕「多任务并行与跨协议协同」「远程微信交互」与「多后端工具语义统一」进行了大幅升级，正式引入多 ACP 异构 Worker 编排体系、并行多会话热切换及共享微信桥接守护进程。

### 新增功能

#### 1. 多 ACP 异构 Worker 编排（`agy-tui worker`）
- **完整编排子命令集**：新增 `agy-tui worker spawn / send / list / status / cancel / close` 子命令，均支持 `--json` 结构化输出。
- **本地鉴权控制通道**：`agy-tui` 主进程自动绑定本机回环随机端口并生成随机鉴权令牌，通过环境变量注入宿主 ACP 进程与派生 Worker，实现安全可控的本地 RPC 编排。
- **多 ACP 独立后端池**：支持在单次 TUI 运行期同时维护多个相互隔离的 ACP 子进程；内置 `agy`、`codex`、`claude` 协议别名，并支持通过 `--acp "<完整命令>"` 拉起任意第三方 ACP Server。
- **模型、思考等级与模式精准匹配**：支持通过 `--model`、`--effort`、`--mode` 关键词自动下发配置并等待回执生效；目标后端未匹配到指定模型或等级时显式报错并列出全部候选项，避免静默回退。
- **同步与异步回传机制**：
  - 同步模式（`--wait`）：阻塞等待本轮结束并直接返回末条助手正文，避免重复推送父会话。
  - 异步模式（默认）：Worker 回合结束后自动提取末条正文并以 `[Worker 回复]` 格式投递至父会话（父会话空闲立即唤醒，忙碌自动排队）。
  - 支持 `--oneshot`（首轮完成后自动释放后端进程并保留只读记录）及 `--permission ask|auto|deny` 权限审批策略。
- **并发与递归防护**：内置默认并发存活上限（8）与嵌套派生最大深度（2）保护，防止异常循环耗尽系统资源。
- **侧边栏 Worker 独立分区**：右侧边栏新增 Worker 分区，实时展示各 Worker 的协议、模型、工作区与运行状态，支持点击切入查看或人工审批。

#### 2. 微信双向桥接与远程操控
- **多实例共享守护进程**：新增 `agy-tui wechat daemon`，多个启用微信接入的 `agy-tui` 实例自动共享同一微信账号与长轮询通道；全部实例断开后守护进程按空闲宽限期自动退出。
- **双端扫码登录与按需接入**：
  - 支持 TUI 内置高对比度二维码浮层（`/wechat login`）与独立命令行扫码（`agy-tui wechat login`）。
  - 新增 `--wechat` / `--no-wechat` 启动参数及 `/wechat on|off|toggle|auto on|auto off|status|logout` 命令，支持区分单次会话开关与全局默认开关。
- **CLI 媒体与文本发送**：新增 `agy-tui wechat send-file`（支持自动识别图片/视频/文件、AES-128-ECB 加密上传微信 CDN、单文件上限 100MB 及 `--caption` 说明文本）与 `agy-tui wechat send-text` / `status`。
- **多实例定向路由与多图暂存**：
  - 支持微信端通过 `/ls` 查看在线实例、`/use <N>` 切换默认目标，或使用 `#N` / `@N` / `#项目名` 前缀单条定向发送。
  - 支持微信入站图片自动解密并作为多模态载荷传给模型；支持连续发图暂存并通过 `/end [补充文字]` 一次提交，`/cancel` 取消暂存。
- **权限卡与提问卡远程审批**：ACP 权限请求与 `elicitation/create` 表单同步推送至微信文本卡片，支持回复序号、`y`/`n`/`允许`/`拒绝`、多选及逐题作答，并具备多卡防串台保护。
- **微信纯文本会话控制指令**：支持中英文别名指令与编号交互菜单，覆盖 `/help`、`/status`、`/model`、`/effort`、`/mode`、`/new`、`/ws`、`/resume`、`/queue`、`/todo`、`/last`、`/stop`、`/cancel`，其中只读查询在等待卡片期间也可安全执行。

#### 3. 并行多会话管理与侧边栏热切换
- **并行会话池**：新建或切换会话时，原有活跃会话保留在后台并行池中持续运行，不再中断在途生成或工具调用。
- **秒级热切换与实时状态徽标**：点击侧边栏会话项即可瞬时切换前台视图；侧边栏实时呈现各会话的运行中、待审批、待提问与未读完成状态徽标。

#### 4. 跨 ACP 工具语义归一化与可配置标签风格
- **Codex / Claude 协议深度适配**：统一解析并归一化 `codex-acp` 与 `claude-agent-acp` 上报的工具名、类别、路径、Diff、内容块数组输出与 `_meta.terminal_output_delta` 流式增量输出，消除裸 `tool`、`mcp__acp__*` 及非命令工具误标 `$ ` 提示符的问题。
- **中英文语义标签切换**：新增 `/tools [zh|en|semantic|toggle]` 命令及 `--tool-labels <zh|en>` 启动参数，可在中文描述与语义英文动词（如 `Ran` / `Read` / `Edited` / `Explored`）之间切换并持久化，同时覆盖思考过程、底栏状态与任务清单文案。

### 修复与工程化
- **Windows 启动兼容修复**：修复 Windows 终端启动时主动发起 VT 图形协议探测可能产生控制序列残留的问题，并清理继承的 VT 输入模式状态。
- **CI/CD 增强**：新增可手动触发的 Windows 测试构建工作流（`.github/workflows/windows-test-build.yml`）。

---

## [v0.2.1] - 2026-11-30

### 新增功能
- **终端内联图片预览**：支持在输入框、消息记录与工具输出中直接渲染图片预览，自动适配 Kitty Graphics、iTerm2 与 Sixel 终端图形协议，并在不支持原生协议的终端中自动回退至半块字符渲染。
- **富媒体排版与阅读优化**：
  - 支持 LaTeX 行内/块级公式、Mermaid 图表与独立 SVG 光栅化渲染预览。
  - 支持连续文件读取分组折叠、思考过程折叠以及终端控制字符安全净化。
- **主题与外观增强**：扩展至 14 套内置深浅/透明主题，支持自定义 JSON 配色、Material Design 3 HCT 种子色自动派生以及 `/theme reload|export|dir` 热管理。
- **交互与观测能力完善**：
  - 原生支持交互式提问抽屉（`elicitation/create`）、生成期消息排队与即时插话（`/queue`、`Ctrl+S`）。
  - 新增本地 `agy` 子代理只读增量追踪、底部常驻任务清单停靠条（`Ctrl+T` / `/todo`）、滚动黏性用户消息条及底栏 Git 分支展示。
- **项目更名与配置迁移**：正式更名为 `agy-tui`，首次启动自动迁移旧版 `litemiyu-acp` 用户偏好。

### 修复
- 隔离并发单元测试中的全局主题状态，消除多线程测试竞争。
- 清理 Windows 与 macOS 平台下的条件编译告警。

---

## [v0.2.0] - 2026-11-25

### 新增功能
- **ACP v1 核心客户端**：完整支持 `initialize`、`session/new`、`session/load`、`session/list`、`session/prompt`、`session/cancel`、`session/set_config_option`、`session/set_mode`、`session/request_permission`、`fs/read_text_file`、`fs/write_text_file` 及全套 `session/update` 流式事件。
- **Markdown 与代码呈现**：实现 Box-drawing 自适应表格、轻量 Unicode Mermaid 图表、20+ 语言语法高亮、Shell 命令语义高亮与统一 Diff 视图。
- **智能补全与多平台输入**：实现 `/`（命令）、`#`（`SKILL.md`）、`@`（工作区文件）三触发符补全；支持 Windows 与 Linux（`wl-paste` / `xclip`）剪贴板图片粘贴、外部编辑器（`Ctrl+G`）及 Unix 下 Kitty 键盘增强协议（`Shift+Enter` 换行）。
- **低延迟渲染管线**：Unix 启用 `use-dev-tty` 电平触发轮询与 DEC Mode 2026 同步帧提交，消除高频输入与滚轮卡顿。
- **跨平台发布流水线**：接入 Linux（x64 / arm64）、macOS（arm64 / x64）与 Windows（x64）自动化 CI 与 Release 打包流程。
