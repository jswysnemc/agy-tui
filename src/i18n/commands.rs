//! 【TUI】【命令与帮助双语清单】提供中英文双语本地斜杠命令补全菜单与 `/help` 快捷键帮助条目。

use super::{UiLang, is_en};

/// 中文模式本地斜杠命令注册表。
pub const LOCAL_COMMANDS_ZH: &[(&str, &str)] = &[
    ("acp", "切换主后端或配置 ACP 后端 (/acp [agy|codex|claude|gemini|opencode|config])"),
    ("acp-config", "打开 ACP 配置面板（配置入口命令、启动命令、自定义后端与默认启动后端）"),
    ("worker", "会话与 Worker 双向转换 (/worker attach ... | /worker detach [target])"),
    ("btw", "发起零污染主上下文、不打断运行中回合的旁路追问 (/btw [问题])"),
    ("model", "切换模型（按 ACP 后端声明的配置项联动思考等级）"),
    ("effort", "切换思考等级 (low/medium/high/xhigh)"),
    ("context", "查看明细 (/context info) 或设置 ACP 上下文上限 (200k/自定义/max)"),
    ("perm", "切换执行权限模式 (default/accept-edits/yolo/plan，兼容 /mode)"),
    ("yolo", "开启 / 关闭 YOLO 全自动免审批执行模式"),
    ("plan", "开启 / 关闭 Plan 只读规划模式"),
    ("queue", "切换排队等待 / 即时插话模式或管理待发队列"),
    ("resume", "浏览并恢复历史会话"),
    ("new", "开启新会话"),
    ("clear", "清空并开启新会话"),
    ("image", "粘贴剪贴板图片或附加本地图片路径 (/image [路径])"),
    ("theme", "切换配色主题（支持 /theme reload | export [名] | dir）"),
    ("lang", "切换中英文界面与工具标签 (zh 中文 / en English / toggle)"),
    ("thought", "配置思考展示形态 (compact 单行收起 / preview 3行预览 / expanded 展开)"),
    ("todos", "切换待办 Todos 默认单行收起或展开 (compact / expand / toggle)"),
    ("wechat", "配置微信接入（扫码登录 / 开关守护 / 查看状态）"),
    ("bg", "切换铺底色 / 透明继承终端背景"),
    ("sidebar", "显示 / 隐藏右侧边栏 (Ctrl+B)"),
    ("width", "切换显示宽度（较窄 / 稍宽 / 铺满）"),
    ("overview", "右侧消息速览，悬停预览、点击跳转 (/overview [on|off])"),
    ("todo", "展开 / 收起待办清单 (Ctrl+T，同 /todos)"),
    ("copy", "复制回答原文（/copy [n|all]）；或鼠标直接拖拽划词自动复制"),
    ("mouse", "开关鼠标捕获（关闭后可直接终端划词）"),
    ("usage", "查看 AGY / Codex 账号额度与重置倒计时（支持 /usage refresh | copy，别名 /quota）"),
    ("status", "查看当前会话、模型、上下文与配置状态"),
    ("help", "查看快捷键与命令帮助"),
    ("quit", "退出 agy-tui"),
];

/// 英文模式本地斜杠命令注册表。
pub const LOCAL_COMMANDS_EN: &[(&str, &str)] = &[
    ("acp", "Switch primary backend or configure ACP entry/launch (/acp [agy|codex|claude|gemini|opencode|config])"),
    ("acp-config", "Open ACP config panel (entry command, launch command, custom backends & default)"),
    ("worker", "Convert between session and Worker (/worker attach ... | /worker detach [target])"),
    ("btw", "Ask an ephemeral side question without mutating context or interrupting active turns (/btw [question])"),
    ("model", "Switch model (effort follows config options exposed by the ACP backend)"),
    ("effort", "Switch reasoning effort (low/medium/high/xhigh)"),
    ("context", "Inspect context (/context info) or configure its limit (200k/custom/max)"),
    ("perm", "Switch execution permission mode (default/accept-edits/yolo/plan, alias /mode)"),
    ("yolo", "Toggle YOLO auto-approve execution mode"),
    ("plan", "Toggle Plan read-only planning mode"),
    ("queue", "Switch Queue / Steer mode or manage queued messages"),
    ("resume", "Browse and resume previous sessions"),
    ("new", "Start a new session"),
    ("clear", "Clear and start a new session"),
    ("image", "Paste clipboard image or attach local image (/image [path])"),
    ("theme", "Switch color theme (/theme reload | export [name] | dir)"),
    ("lang", "Switch UI & tool label language (zh Chinese / en English / toggle)"),
    ("thought", "Configure thinking display (compact / preview / expanded)"),
    ("todos", "Configure Todos default display (compact / expand / toggle)"),
    ("wechat", "Configure WeChat bridge (QR login / toggle daemon / status)"),
    ("bg", "Toggle opaque background / transparent terminal background"),
    ("sidebar", "Show / hide right sidebar (Ctrl+B)"),
    ("width", "Change display width (narrow / wide / full)"),
    ("overview", "Message overview on the right, hover to preview and click to jump (/overview [on|off])"),
    ("todo", "Expand / collapse Todos bar (Ctrl+T, alias for /todos)"),
    ("copy", "Copy assistant reply (/copy [n|all]); or drag to select and auto-copy"),
    ("mouse", "Toggle mouse capture (disable for native terminal selection)"),
    ("usage", "Inspect AGY or Codex account quota and reset countdown (/usage [refresh|copy], alias /quota)"),
    ("status", "View current session, model, context, and config status"),
    ("help", "View keybindings and slash commands"),
    ("quit", "Quit agy-tui"),
];

/// 返回当前界面语言对应的本地斜杠命令补全清单。
pub const fn local_commands(lang: UiLang) -> &'static [(&'static str, &'static str)] {
    if is_en(lang) {
        LOCAL_COMMANDS_EN
    } else {
        LOCAL_COMMANDS_ZH
    }
}

/// 中文 `/help` 快捷键与命令帮助清单。
const HELP_ROWS_ZH: &[(&str, &str)] = &[
    ("/acp [后端|命令]", "实时切换主后端（agy / codex / claude / gemini / opencode 或自定义 ACP）"),
    ("/btw [问题]", "发起不污染主历史、不阻塞运行中回合的只读旁路追问浮窗"),
    ("Enter / Shift+Enter", "发送消息 / 输入换行（亦支持 Ctrl+J、Alt+Enter）"),
    ("Ctrl+S / ↑(空输入框)", "运行中立即并发插话发送（或发出队首） / 撤回排队消息到输入框"),
    ("/queue [queue|steer]", "切换生成期消息策略（排队等待 / 即时插话）或管理待发队列"),
    ("Ctrl+A / Ctrl+E", "光标移至输入框最开头 / 最末尾（Home/End 移至当前行首尾）"),
    ("Ctrl+H", "搜索当前会话的输入历史，回车填入输入框，Esc 取消"),
    ("Ctrl+G (Alt+G)", "用 $EDITOR / notepad.exe 打开输入框正文，保存退出后替换"),
    ("Ctrl+V / Alt+V / 拖拽", "粘贴截图/图片或大段文本（自动折叠为原子块，退格一键删除）"),
    ("/image [路径]", "手动粘贴剪贴板图片或附加指定本地图片"),
    ("Shift + Tab / /yolo", "循环切换执行模式 (default / accept-edits / yolo / plan) 或一键开关 YOLO"),
    ("Ctrl + B / /sidebar", "显示 / 隐藏右侧边栏"),
    ("Ctrl + T / /todos", "展开 / 收起待办 Todos（/todos [compact|expand] 默认单行）"),
    ("/thought [compact|preview]", "配置思考展示形态：单行收起 / 末尾 3 行预览 / 展开全部"),
    ("Ctrl + O", "展开 / 折叠全部思考过程与长 Diff / 工具详情"),
    ("PgUp / PgDn / 滚轮", "滚动对话内容；End 回到底部恢复跟随"),
    ("Ctrl+C", "子标签页确认退出；普通会话中断生成或连续按两次退出"),
    ("Esc", "中断当前生成 / 关闭浮层 / 清空输入框"),
    ("/model · /effort · /perm", "切换模型、思考等级与执行权限模式（按 ACP 后端声明联动）"),
    ("/context [info|300k|max]", "查看上下文明细或设置 ACP 后端声明的上下文窗口上限"),
    ("/resume · /new", "按当前目录/全部与最近时间搜索恢复会话（Tab 切换范围）"),
    ("/theme · /bg", "14 套内置配色 + 自定义 JSON (/theme export|reload|dir) / 透明背景"),
    ("/lang [zh|en|toggle]", "切换中英文界面与工具标签（中文 / English）"),
    ("/overview [on|off] · /width", "右侧消息速览悬浮预览与点击跳转 / 切换对话栏宽度"),
    ("/wechat [on|off|login]", "微信扫码接入、开关异步守护与状态查询（发图暂存，/end 提交）"),
    ("/status · /usage", "查看当前会话上下文状态或查询 AGY / Codex 账号额度与重置倒计时"),
    ("/copy [n|all] · /mouse", "复制回答原文 / 开关鼠标捕获；直接左键拖选松手自动复制"),
    ("鼠标拖拽 / 点击", "左键拖选正文或侧边栏松手即复制（不串栏）；点击展开或开链接"),
];

/// 英文 `/help` 快捷键与命令帮助清单。
const HELP_ROWS_EN: &[(&str, &str)] = &[
    ("/acp [backend|cmd]", "Switch primary backend live (agy / codex / claude / gemini / opencode or custom ACP)"),
    ("/btw [question]", "Ask a read-only ephemeral side question in a floating overlay without mutating history"),
    ("Enter / Shift+Enter", "Send message / insert newline (also Ctrl+J, Alt+Enter)"),
    ("Ctrl+S / ↑(empty input)", "Steer immediately while busy (or flush queue head) / recall queued message"),
    ("/queue [queue|steer]", "Switch busy send strategy (Queue / Steer) or manage queued messages"),
    ("Ctrl+A / Ctrl+E", "Move cursor to start / end of input (Home/End for current line)"),
    ("Ctrl+H", "Search input history, Enter to edit, Esc to cancel"),
    ("Ctrl+G (Alt+G)", "Open input text in $EDITOR / notepad.exe; save & quit to apply"),
    ("Ctrl+V / Alt+V / Drop", "Paste image/screenshot or large text (atomic block; Backspace removes all)"),
    ("/image [path]", "Paste clipboard image or attach a local image file"),
    ("Shift + Tab / /yolo", "Cycle execution mode (default / accept-edits / yolo / plan) or toggle YOLO"),
    ("Ctrl + B / /sidebar", "Show / hide right sidebar"),
    ("Ctrl + T / /todos", "Expand / collapse Todos bar (/todos [compact|expand])"),
    ("/thought [compact|preview]", "Configure thinking display: single-line / 3-line preview / expanded"),
    ("Ctrl + O", "Expand / collapse all thinking blocks, long diffs, and tool details"),
    ("PgUp / PgDn / Wheel", "Scroll transcript; End jumps to bottom and resumes auto-follow"),
    ("Ctrl+C", "Worker tab: confirm exit. Chat: interrupt or press twice to quit"),
    ("Esc", "Cancel generation / close overlay / clear input"),
    ("/model · /effort · /perm", "Switch model, reasoning effort and execution permission mode"),
    ("/context [info|300k|max]", "Inspect context contents or set context window limit exposed by ACP backend"),
    ("/resume · /new", "Search & resume sessions by current folder or all (Tab switches scope)"),
    ("/theme · /bg", "14 built-in themes + custom JSON (/theme export|reload|dir) / transparent bg"),
    ("/lang [zh|en|toggle]", "Switch UI & tool label language (Chinese / English)"),
    ("/overview [on|off] · /width", "Right-side message overview with hover preview & click jump / change transcript width"),
    ("/wechat [on|off|login]", "WeChat QR login, toggle async bridge daemon, and inspect status"),
    ("/status · /usage", "Inspect session context status or check AGY / Codex account quota"),
    ("/copy [n|all] · /mouse", "Copy reply text / toggle mouse capture; drag-select auto-copies"),
    ("Mouse Drag / Click", "Drag body or sidebar to copy cleanly; click cards/links to expand or open"),
];

/// 返回当前界面语言对应的 `/help` 帮助列表。
pub const fn help_rows(lang: UiLang) -> &'static [(&'static str, &'static str)] {
    if is_en(lang) {
        HELP_ROWS_EN
    } else {
        HELP_ROWS_ZH
    }
}
