# mihomo-tui 主流 TUI 鼠标交互设计方案

## 1. 主流 TUI 项目横向对标

| 项目 | 鼠标默认策略 | 命中测试与焦点模型 | 滚轮语义 | 复制与剪贴板 | 值得借鉴的设计 |
|---|---|---|---|---|---|
| **lazygit** | 默认开启，可配置关闭 | 面板级点击切换焦点 + 列表行单击选中 + 弹层按钮点击/外部关闭 | 滚轮跟随鼠标悬停面板（无需先点击切焦点） | `y` / `Ctrl+O` 复制纯文本；Shift+拖选走终端原生 | 悬停即滚（hover-to-scroll）、弹层分层隔离、`y` 键无边框复制 |
| **yazi** | `mouse_events` 数组按事件粒度配置（`click`/`scroll`/`drag`/`move`） | 帧内布局区命中；`scrolloff` 保持上下上下文余量 | 滚轮移动光标并尊重 `scrolloff`；防抖合并高频滚轮 | 优先 OSC 52 + 平台剪贴板回退 | 细粒度开关、4 行上下文余量、双击防抖容差 |
| **btop** | 默认开启，带顶部按钮与可点击标签 | 绘制期记录控件矩形，顶部 tab / 排序列 / 弹窗选项均可点 | 列表滚轮移动；设置弹窗滚轮翻项 | 仅键盘/终端 Shift 选择 | 顶栏可点可滚、紧凑控件命中区与边框零冲突 |
| **k9s** | 以键盘为核心，鼠标默认关闭（保留终端原生拖选） | 可选开启，避免与终端复制/tmux 冲突 | 视口滚动为主 | 保留终端原生拖选 + 快捷键复制资源名 | 默认不劫持终端选区，显式 opt-in 保护终端重度用户 |
| **ratatui-kit / ratatui-interact** | 条件注册（仅在开启捕获时生效） | **绘制期帧戳矩形 + 逆序 z-order 命中**；弹层清空或遮罩底层命中 | 嵌套滚动视图不向外穿透 | 独立 Copy Mode / OSC 52 | 零双份布局代码，后画覆盖先画，弹层严格阻断底层点击 |

---

## 2. mihomo-tui 的设计原则

1. **Opt-in 保护终端原生能力**：保持默认关闭（`settings.yaml: mouse: false`），通过设置页 `App · mouse` 或 `--mouse` 随时开关；开启与退出/panic 时成对发送 `EnableMouseCapture` / `DisableMouseCapture`。
2. **单一布局真源（Draw-Time Hit Registry）**：每帧在 `ui::draw` 清空 `app.hits`，由各页面与弹层在绘制完成后登记 `(Rect, Hit)`，查找按 `hits.iter().rev()` 逆序匹配（后画的上层组件优先）。
3. **单击选中、双击激活（防误触）**：列表项单击只移动光标，双击等价 `Enter`；唯有顶栏页签、下拉选项和确认框按钮支持单击即生效。
4. **弹层严格隔离（Modal Pointer Ownership）**：`overlay::draw` 开头直接 `app.hits.clear()`，底层页面命中区全部失效，彻底杜绝"点穿弹层"。
5. **键盘等价性**：所有鼠标动作均有键盘快捷键对应，任何不支持鼠标的终端或老旧 conhost 均可 100% 完整操作。

---

## 3. 完整交互矩阵（已落地）

| 区域 / 场景 | 左键单击 | 左键双击（±1 格防抖，400ms） | 鼠标滚轮 |
|---|---|---|---|
| **顶栏页签 (`Hit::Tab`)** | 立即切换页签 | — | 悬停顶栏滚动切换上一/下一页签 |
| **Home 页** | — | — | 滚动 `home_scroll`（适配窄屏堆叠布局） |
| **Proxies 分组/节点 (`Hit::Group` / `Hit::Node`)** | 切焦点并选中行 | 分组进入节点栏；节点立即应用 | **悬停即滚**：自动切到悬停栏位并滚动 ±3 行 |
| **Profiles 订阅表 (`Hit::Profile`)** | 选中订阅 | 应用该订阅 | 移动光标 ±3 行 |
| **Connections 连接表 (`Hit::Connection`)** | 选中连接（已跳过表头行） | 打开连接详情 | 移动光标 ±3 行 |
| **Logs 日志 (`Hit::LogLine`)** | 选中日志行并暂停跟随 | 展开整行详情 | 上下移动日志视图 |
| **Settings 卡片/行 (`Hit::SettingCard` / `Hit::SettingRow`)** | 同步切换卡片与行，并关闭未提交下拉 | 打开编辑框 / 二级面板 / 切换开关 | 移动行；下拉展开时滚动下拉选项 |
| **Settings / Panel 内联下拉 (`Hit::ChoiceOption`)** | 立即选中并保存 | 同单击 | 滚动高亮选项 |
| **ModePicker 弹层 (`Hit::ModeOption`)** | 选中模式；点外部关闭 | 选中并立即切换模式 | 循环上下移动模式光标 |
| **Confirm 弹层 (`Hit::ConfirmAccept` / `Hit::ConfirmCancel`)** | 点确认执行；点取消或外部关闭 | 同单击 | 忽略 |
| **Panel 二级设置弹层 (`Hit::PanelRow`)** | 选中行；非编辑态点外部关闭 | 触发该行 `Enter`（翻转/编辑/展开下拉） | 上下移动面板行（或下拉项） |
| **Help / Info 长文本弹层 (`Hit::ModalFrame`)** | 点外部不关闭（防止滚轮阅读误触） | — | 平滑滚屏 ±3 行，自动钳制在 `max_scroll` |

---

## 4. M4 剪贴板复制与无边框拖选（已实现）

- **`y` 键无边框纯文本复制（零依赖）**：在任意主页面或 `Overlay::Info` 弹层按 `y` 提取当前聚焦项的干净文本（Home 出口 IP / API 地址、Proxies 节点或策略组名、Profiles 订阅 URL 或名称、Connections `host:port`、Logs 日志正文、Settings 非敏感配置值），**显式跳过脱敏的 `SettingField::Secret`**。通过零依赖 RFC 4648 Base64 编码生成 **OSC 52**（`\x1b]52;c;<base64>\x07`，在 `TMUX` 环境下自动启用 DCS passthrough，并设 64 KiB 安全上限）写入终端，同时异步回退 `pbcopy` / `clip` / `wl-copy` / `xclip` / `xsel`。
- **右键直选复制（`MouseAction::RightClick`）**：右键点击任意列表行时自动选中该行并触发无边框纯文本复制；在 `Overlay::Info` 中右键直接复制正文。
- **自定义无边框拖拽框选（`MouseAction::Drag` / `Up` + `Theme::is_chrome` + `ui::extract_selection`）**：左键拖拽实时高亮选区并跳过盒线（`U+2500..U+257F`）、块元素（`U+2580..U+259F`）、盲文折线/旋转图标（`U+2800..U+28FF`）及光标符号（`›` / `•` / `·`）；松开左键自动提取干净多行文本写入剪贴板并弹出 `msg.copied` 提示。
