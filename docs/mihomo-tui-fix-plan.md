# mihomo-tui 修复计划

> 依据：[mihomo-tui-analysis.md](<mihomo-tui-analysis.md>) 第 6 章路线图。
> 编排原则：**风险递增、可独立验收**。每一批结束后项目都能 `cargo check --all-targets` 通过、`cargo test` 全绿，不存在"中间态不可编译"的批次。
> 记号：`P0/P1/P2` 为危害等级；`A/B/C` 为执行批次。

---

## 0. 总览

| 批次 | 主题 | 条目 | 影响面 | 预计改动量 | 状态 |
|---|---|---|---|---|---|
| **A** | 低风险清理与正确性 | A1–A7 | 提示文案 / 死代码 / 可访问性 / 快捷键 | ~120 行 | ✅ 已完成 |
| **B** | 稳定性与内存安全边界 | B1–B4 | 系统代理生命周期 / 配置一致性 / 异步阻塞 | ~200 行 | ✅ 已完成 |
| **C** | 架构与终端生命周期 | C1–C3 | 视口注入 / 信号处理 / 重绘策略 | ~250 行 | ✅ 已完成 |
| **E** | 交互与视觉细节（追加） | E1–E3 | 滚动余量 / 跨卡片导航 / 行尾标记 | ~150 行 | ✅ 已完成 |
| **D** | 功能与体验 | D1–D6 | 排序 / 粘贴 / 自动更新 / 本地导入等 | ~400 行 | ✅ 已完成 |
| **F** | 选中与输入可见性（追加） | F1–F4 | 选中信号 / 面板标签 / 下拉光标 / 编辑光标 | ~180 行 | ✅ 已完成 |
| **G** | 设置项解释（追加） | G1 | `i` 解释 + 行尾 `?` 标记 | ~120 行 | ✅ 已完成 |

实施细节与验证结果见文末 [第 8 节：本次实施记录](#8-本次实施记录)。

**不做什么**（明确排除，避免范围膨胀）：

- 不引入新依赖。所有修复用现有 crate（`tokio`、`ratatui`、`serde`）完成。
- 不改 `protocol::Command/Event` 的既有变体语义，只做新增（`Event::Resize`）。
- 不重写 `ui/` 为 `&App` 纯函数——`ListState`/`TableState` 必须 `&mut`，全面改造的收益不匹配风险。C1 只解决"渲染回写布局度量"这一个真实缺陷。
- 不动 `mihomo-tui/target/`、`dist/` 等构建产物（非本计划范围）。

---

## 批次 A：低风险清理与正确性（本次执行）

### A1 · 修正 6 处硬编码 Tab 编号 `[P2]`

**问题**：Tab 顺序为 Home(1)/Proxies(2)/Profiles(3)/Connections(4)/Logs(5)/Settings(6)，但控制器提示仍用旧编号（`1` 指 Profiles、`4` 指 Logs、`5` 指 Settings）。新手照提示按键会跳到无关页面。

**方案**：在 `protocol.rs` 的 `impl Tab` 中新增 `pub fn jump_key(self) -> usize { self.index() + 1 }`，把 6 处文案改为动态格式化。

**涉及文件**：`mihomo-tui/src/protocol.rs`、`mihomo-tui/src/controller.rs`

| 位置 | 现状 | 修改后 |
|---|---|---|
| `controller.rs:567` | `select a subscription first (\`1\`, then \`Enter\`)` | 用 `Tab::Profiles.jump_key()` |
| `controller.rs:577` | `change \`mixed port\` in Settings (5)` | `Tab::Settings.jump_key()` |
| `controller.rs:580` | `mixed port {port} is already in use — press 5 to change it` | 同上 |
| `controller.rs:587` | `change \`api address\` in Settings (5)` | 同上 |
| `controller.rs:625` | `press 5 and set \`core path\`` | 同上 |
| `controller.rs:1300-1302` | `press 4 to read its log` | `Tab::Logs.jump_key()` |

**验收**：新增单测 `hints_point_at_the_real_tabs`，断言 `Tab::Profiles.jump_key() == 3`、`Tab::Logs.jump_key() == 5`、`Tab::Settings.jump_key() == 6`，并断言 `jump_key()` 与 `title()` 的解析（`start_tab`）保持一致。

**风险**：极低。纯文案。

---

### A2 · 移除 Settings 根视图的 `Esc → 退出` 绑定 `[P2]`

**问题**：`mihomo-tui/src/app.rs:1626` 使 Settings 成为唯一"根视图按 `Esc` 弹退出确认"的页面，违反退出阶梯（`Esc` 只做"取消/关闭/清除/返回"，永不退出）。用户在二级弹窗连按两下 `Esc` 就会凭空弹出 Quit 框。

**方案**：删除 `KeyCode::Esc => self.request_quit()` 分支（落到 `_ =>` 无操作）。`q` / `Ctrl+C` 仍是退出路径，Settings 页脚同时展示 `q quit`。

**涉及文件**：`mihomo-tui/src/app.rs`

**验收**：新增单测 `esc_in_settings_root_does_nothing`——在 Settings 根视图按 `Esc`，断言 `overlay.is_none()` 且 `should_quit == false`、返回命令为空。同时保留既有测试 `q_quits_from_a_popup_but_esc_only_goes_back` 全绿。

**风险**：极低。需同步确认没有其他地方依赖"Settings 的 Esc = 退出"。

---

### A3 · `MIHOMO_TUI_TRACE_HTTP` 不再写 stderr `[P2]`

**问题**：`mihomo-tui/src/api.rs:63-65` 在 HTTP 追踪开关打开时 `eprintln!`，而 TUI 正占用 alternate screen，直接写 stderr 会打乱光标定位与字符渲染。

**方案**：改为 `tracing::debug!(%method, %url, "http")`，输出到 `logs/app.log`；文档已在 `MIHOMO_TUI_LOG` 过滤器下可控。

**涉及文件**：`mihomo-tui/src/api.rs`

**验收**：全文 grep `eprintln!` 只剩 `bin/` 或测试内的合理用法；`cargo check` 通过。

**风险**：极低。行为从"立即看到"变为"日志可见"，需在 CHANGELOG 提示一句。

---

### A4 · `Advanced` 卡片暴露 `ExportDiagnostics` `[P2]`

**问题**：`Command::ExportDiagnostics` 与 `Controller::export_diagnostics` 已完整实现（写 `diagnostics.txt`），但 UI 无入口，功能不可达。

**方案**：
1. `SettingField` 新增 `ExportDiagnostics` 变体（`FieldKind::Action`），归入 `SettingCard::Advanced`，排在 `EffectiveConfig` 之后。
2. `label()` = `"export diagnostics"`，`name()` = `"write a diagnostics report next to the config"`，`value()` = `"press Enter"`。
3. `app.rs::on_settings_field_action` 中返回 `vec![Command::ExportDiagnostics]`。
4. `apply_text()` 走只读分支返回 `Err("this row is read-only")`。

**涉及文件**：`mihomo-tui/src/settings.rs`、`mihomo-tui/src/app.rs`、`mihomo-tui/src/ui/settings.rs`（仅测试计数）

**验收**：`ui/settings.rs::every_card_and_field_is_reachable` 的字段计数从 25 改为 26；新增单测 `the_diagnostics_row_asks_the_controller`。

**风险**：低。注意 `SettingField` 是 `Copy` 枚举，新增变体需覆盖所有 `match`（编译器会强制检查）。

---

### A5 · 清理死代码与失真注释 `[P2]`

**问题**：
- `Settings::fields()`（`settings.rs:331`）无调用者——真正被用的是 `SettingCard::fields()`。
- `SettingCard::neighbour()` / `SettingCard::vertical()`（`settings.rs:422-446`）无调用者——卡片实际是单列，`SettingsState::move_card` 自己算索引。
- `ui/settings.rs` 头注释与 `settings.rs:831` 的注释声称"开关/选项都在二级弹窗里改，卡片上永不便捷"，与 `app.rs:1689-1698` 的实际行为（`Toggle` 原地翻转、`Choice` 原地展开）矛盾。

**方案**：删除上述 3 个未用函数；把两处注释改写为实际设计——"卡片只显示状态；`Enter` 在卡片上原地翻转 Toggle / 展开 Choice 下拉；只有分组设置（DNS/TUN/代理/端口）打开二级弹窗；文本设置打开输入对话框"。

**涉及文件**：`mihomo-tui/src/settings.rs`、`mihomo-tui/src/ui/settings.rs`

**验收**：`cargo check --all-targets` 无 `never used` 警告；`ui/settings.rs` 既有单测全绿（它们不依赖被删函数）。

**风险**：极低。

**明确不做**：`ProfileKind::Local` 是 `pub` 枚举变体，且 D4 要实现本地导入，因此**保留**而非删除。

---

### A6 · Settings 单色模式的卡片焦点 `[P2]`

**问题**：`ui/settings.rs:192-198` 用"仅边框颜色"表示选中卡片。`NO_COLOR` / `--no-color` 下 `border_active()` 与 `border()` 都退化为 `Style::new()`，四张卡片的边框与标题完全一致，焦点不可辨。

**方案**：保留边框颜色作为彩色强化，**新增非色彩线索**——非聚焦卡片的标题降为 `theme.dim()`（当前一律 `accent_bold`），聚焦卡片标题保持 `accent_bold`。选择标题而非边框字重，是因为 `Block` 的边框字重需要 `border::Set` 换字符集，改动面更大且 ASCII 下无可用的"粗"字符。

**涉及文件**：`mihomo-tui/src/ui/settings.rs`

**验收**：新增单测 `the_selected_card_is_marked_without_colour`——用 `Theme::new(false, true)` 渲染，断言选中卡片标题的 `Modifier::BOLD` 存在、非选中卡片标题带 `Modifier::DIM` 且无 BOLD。既有 `the_selected_card_is_marked_by_its_border_only` 更名为 `..._by_its_border_and_title`。

**风险**：低。只动标题样式。

---

### A7 · `M` 键打开模式选择器 `[P2]`

**问题**：`Overlay::ModePicker` 有绘制（`ui/overlay.rs:23`）、有按键处理（`app.rs:1966`）、有页脚提示与单测，但**生产代码无任何入口**——`m` 直接循环切换。

**方案**：全局键新增 `KeyCode::Char('M') => Some(vec![Command::...])` 不适用（overlay 由 App 自己开）：直接 `self.overlay = Some(Overlay::ModePicker { cursor: self.mode.index() })`，返回空命令。保留 `m` 的循环行为以兼容既有肌肉记忆。`Mode` 新增 `pub fn index(self) -> usize`（`ALL` 中的位置）。

**涉及文件**：`mihomo-tui/src/app.rs`、`mihomo-tui/src/model.rs`、`mihomo-tui/src/ui/hints.rs`（帮助表补一行）

**验收**：新增单测 `shift_m_opens_the_mode_picker`——按 `M` 后 `overlay` 为 `ModePicker{cursor == 当前模式索引}`；`j` + `Enter` 产出 `Command::SetMode`。既有 `mode_key_cycles` 保持全绿。

**风险**：低。注意 `M` 与 `m` 在 `KeyCode` 中是不同的 `Char`，crossterm 已区分大小写。

---

## 批次 B：稳定性与内存安全边界（本次执行）

### B1 · `stop_core` 联动系统代理 `[P0]`

**问题**：`Controller::stop_core`（`controller.rs:705`）完全不处理系统代理。会话内按 `s` 停内核后，系统代理仍指向 `127.0.0.1:{mixed_port}`，而监听已消失 → 浏览器全部 `ERR_PROXY_CONNECTION_FAILED`。

**方案**：`stop_core` 在真正停止之前调用一个新的私有方法 `restore_system_proxy_if_pointing_at_us()`：

1. `system_proxy::query(&paths)` 得到 `Option<ProxyState>`；
2. 若 `ProxyState.server` 的 `host:port` 与 `127.0.0.1:{settings.mixed_port}` 等价（host 接受 `127.0.0.1` / `localhost`），则 `system_proxy::disable()`；
3. 无论成功失败都 `push_system_proxy()` 让 UI 立即反映真实状态；失败只 `warn`，不阻断停内核。

**顺序**：先关代理再停内核——反序会留出一个"代理指向死端口"的窗口。

**涉及文件**：`mihomo-tui/src/controller.rs`

**验收**：抽出纯函数 `points_at(server: &str, host: &str, port: u16) -> bool` 并单测（`127.0.0.1:7890`、`localhost:7890`、`[::1]:7890` 命中；`127.0.0.1:7891`、`10.0.0.2:7890` 不命中；空串、无端口不命中）。

**风险**：中。若用户的系统代理本来指向同一端口却是**另一个**程序提供的，会被误关。缓解：仅在本会话确实启用过（`sysproxy_owned`）或代理 server 精确等于本机 mixed 端点时动作；且这是"关掉一个即将失效的代理"，最坏情况是用户手动重开。

---

### B2 · 系统代理归属跨会话持久化 `[P0]`

**问题**：`sysproxy_owned` 是纯内存标志（`controller.rs:110`），只在 `set_system_proxy(true)` 置真。会话 A 开代理并"保留内核退出"→ 会话 B 的 `sysproxy_owned == false`，B 停内核时 B1 的联动虽然能覆盖"端口匹配"情形，但无法区分"这个代理是 mihomo-tui 装的"还是"用户自己装的"，也会丢失"退出时该不该还原"的语义。

**方案**：`CoreLock` 新增字段

```rust
#[serde(default)]
pub sysproxy_owned: bool,
```

- `start_core` / `daemon` 写锁时填 `false`（内核刚起，代理尚未由我们开启）；
- `set_system_proxy(enabled=true)` 成功后，若存在 `self.lock`，就地更新 `lock.sysproxy_owned = true` 并 `save()`；
- `attach` 领养内核后读到 `sysproxy_owned == true` 时，恢复 `self.sysproxy_owned`，使退出清理逻辑继续生效；
- 退出路径 `run()` 的清理条件改为 `self.sysproxy_owned || lock.sysproxy_owned`。

**涉及文件**：`mihomo-tui/src/ownership.rs`、`mihomo-tui/src/controller.rs`、`mihomo-tui/src/daemon.rs`

**验收**：`ownership.rs` 单测补一条 `a_record_round_trips_the_sysproxy_flag`；旧版 `core.json`（无该字段）能被反序列化为 `false`（`#[serde(default)]` 保证，加一条显式单测）。

**风险**：低—中。字段是新增的且带默认值，向后兼容。

---

### B3 · 改核心设置后禁止不一致热重载 `[P0]`

**问题**：`save_settings` 检测到 `core_changed` 只提示"按 s 重启"（`controller.rs:1134-1140`），但随后 `set_tun`（`controller.rs:1188`）、`apply_profile`（`controller.rs:779`）、`regenerate_after_update`（`controller.rs:1516`）都会用新的 settings 重新生成 `config.yaml` 并 `PUT /configs` 热重载。热重载**不会**改变 mihomo 已绑定的 `external-controller` 与已监听的 inbound → 磁盘声明新端口/新 secret，运行中的内核仍是旧的。

**方案**：引入 `pending_restart: bool` 字段（比复用 `runtime_stale` 更准确——后者语义是"磁盘比运行中新"）。

1. `save_settings` 中 `core_changed && status.state.is_active()` → `self.pending_restart = true`，并 `push_status()` 让 UI 提示；
2. `rewrite_runtime_config()` 与 `regenerate_after_update()` 在 `pending_restart` 为真时 **拒绝热重载**，改为 `self.warn("settings changed — press S to restart the core before reloading")` 并返回，避免把不一致写进运行态；
3. `Work::CoreStarted` 成功回调里 `pending_restart = false`（新内核已按新配置启动）；
4. `stop_core` 也清零。

**涉及文件**：`mihomo-tui/src/controller.rs`

**验收**：抽纯函数 `can_hot_reload(pending_restart: bool, api_ready: bool) -> bool` 并单测；控制器层不新增集成测试（依赖真实内核），但保证 `cargo test` 全绿。

**风险**：中。行为变化是"某些操作被拒绝执行"，需保证提示足够明确，且 `S`（重启）是唯一出路——这与 UI 现有提示一致。

---

### B4 · 异步任务内的同步 sleep 改异步 `[P1]`

**问题**：`ports::wait_free`（`ports.rs:18`）与 `ownership::wait_gone`（`ownership.rs:134`）内部用 `std::thread::sleep`，被 `Controller` 在 tokio 任务中直接调用（`controller.rs:573` 最长 4s、`controller.rs:729` 最长 6s），阻塞 worker 线程并卡住整个 `select!` 循环（期间不接收 UI 的 `Command`、不做 `on_tick`）。

**方案**：
1. `ports::wait_free` → `pub async fn wait_free(port, timeout) -> bool`，内部 `tokio::time::sleep`；
2. 保留同步版本供 `daemon` 之外的同步上下文使用？不保留——直接全部改异步，`daemon.rs:71` 本就在 async 函数内；
3. `ownership::wait_gone` → `pub async fn wait_gone(...)`，内部 `tokio::time::sleep`；调用点 `controller.rs:729` 加 `.await`；
4. `ownership.rs` 内部测试 `terminates_a_process_we_started` 改成 `#[tokio::test]` 并 `.await`（`tokio` 已在 dev-deps 中，且 `features` 含 `time`、`rt-multi-thread`、`macros`）。

**涉及文件**：`mihomo-tui/src/ports.rs`、`mihomo-tui/src/ownership.rs`、`mihomo-tui/src/controller.rs`、`mihomo-tui/src/daemon.rs`

**验收**：`ports.rs` 的 `the_probe_does_not_keep_the_port` 改 `#[tokio::test]`；`cargo test` 全绿；`grep "thread::sleep"` 只剩 `paths::write_atomic` 的 rename 退避（同步上下文，属可接受）。

**风险**：低。纯机械改造，编译器强制所有调用点更新。

---

## 批次 C：架构与终端生命周期（本次执行）

### C1 · 视口度量由 `Event::Resize` 注入 `[P1]`

**问题**：`ui::draw(&mut App)` 在渲染时回写 `logs.screen_width/screen_height`、`logs.viewport_height`、`home_scroll`、`settings_tab.scroll`、`proxies.wide`。按键语义因此依赖"上一帧渲染的尺寸"：某帧未渲染就先处理按键（如刚打开的 `Info` 弹窗翻页、单测未先 draw），`info_scroll_metrics` 会拿默认 80×24 算页高，PgDn 步长错误。

**方案（最小化）**：不追求 `draw(&App)`（`ListState` 必须 `&mut`）。改为：

1. `Event` 新增 `Resize { width: u16, height: u16 }`；
2. `tui.rs` 启动时与每次收到 `CrosstermEvent::Resize` 时发送该事件（当前是把 Resize 翻译成 `Tick`，信息全丢）；
3. `App` 新增 `viewport: (u16, u16)`，`update` 收到 `Resize` 时更新，并把 `logs.viewport_height`/`proxies.wide` 的**计算**移到 `update`；
4. `Info` 弹窗的 `info_scroll_metrics` 改读 `app.viewport`；
5. 渲染侧删除对 `logs.screen_width/screen_height` 的写入；`home_scroll` 与 `settings_tab.scroll` 的 clamp 仍留在渲染（依赖实际排版高度），但在注释中标注为"唯一允许的渲染期修正"。

**验收**：新增单测——构造 App 后不 draw，直接按 `PgDn` 打开 Info 弹窗并断言滚动量基于注入的 viewport。

**风险**：中。涉及 `App` 字段与 `ui/logs.rs`、`ui/proxies.rs`、`app.rs` 三处协同。

### C2 · Unix 信号走统一清理 `[P1]`

`tui.rs` 的 `select!` 增加 `tokio::signal::unix::signal(SIGTERM/SIGHUP)` 分支，转为 `Command::Quit { stop_core }` 并 `break`，保证 `ratatui::restore()` 与 `ConsoleMode::drop` 执行。Windows 侧只保留 `ctrl_c`（crossterm 已在 raw mode 下把它变成按键事件）。

### C3 · 重绘策略收敛 `[P2]`

`Event::Traffic` 仅在 `tab == Home || tab == Connections` 时标记 dirty；`events.recv()` 后先 `while let Ok(ev) = events.try_recv()` 批量排空，再绘制一帧。

---

## 批次 E：交互与视觉细节（本次执行）

### E1 · 滚动视图保留四行上下文 `[P2]`

**问题**：所有带光标的视图都只在"光标即将离开视野"时才滚动（`settings::follow`、`LogsState::reconcile`、`List`/`Table` 的默认行为），光标因此经常停在视口最上一行或最下一行——看不到下面还有没有内容，也不知道自己离末尾多远。

**方案**：

- 新增常量 `app::SCROLL_MARGIN = 4` 作为唯一来源；
- **List**（代理分组 / 节点）：直接用 ratatui 的 `.scroll_padding(4)`；
- **Table**（订阅 / 连接）：`Table` 没有 `scroll_padding`，新增 `ui::keep_margin(&mut TableState, rows, viewport)` 在渲染前放置 offset（行数 / 视口行数由绘制方给出，表头行不计入）；
- **Logs**（自绘）：`reconcile` 增加 `cursor_moved` 参数——只有用户移动光标时才要求余量；数据追加时余量为 0，退回"仅在光标将移出视口时滚动"，保证暂停阅读时新行不会把画面顶走；
- **Settings**（自绘整页）：`follow()` 改为以 `anchor-margin .. anchor+height+margin` 为目标区间。

**触底让位**：四处都把结果 clamp 到数据末尾，所以到顶 / 到底时余量自动收缩为 0，不会滚出空白。视口过矮时余量按 `(viewport - block) / 2` 缩小，避免把目标挤出视野。

### E2 · `j`/`k` 走出卡片时进入下一张卡片 `[P2]`

**问题**：`SettingsState::move_item` 用 `clamp` 停在卡片首尾行，用户在最后一行继续按 `j` 毫无反应，必须再按 `l` 才知道还有下一张卡——而页面上四张卡是纵向连续排布的，看起来就是"一列"。

**方案**：越过末行时按方向进入相邻卡片（向下落到新卡首行、向上落到新卡末行），跳过空卡；只有整页的第一行/最后一行才真正停住。

### E3 · 行尾 `>` 紧跟数值 `[P2]`

**问题**：`>` 被固定在卡片最右侧一列，与它标注的行内容隔着一整列空白，窄终端下几乎注意不到；而且它与页面上下滚动提示 `↑`/`↓` 抢同一条右边线。

**方案**：`>` 改为紧跟在数值之后（中间一个空格），数值列因此让出两格；行尾补一个等宽空白 span，使选中行的高亮仍是一整条。这样标记属于它标注的那一行，也不会再和右边线的滚动提示混淆。

---

## 批次 D：功能与体验（本次执行）

| 编号 | 条目 | 要点 | 等级 |
|---|---|---|---|
| D1 | 节点排序 | `o` 切换：原始 / 延迟升序（未测速与超时置底）/ 名称；排序只作用于 `visible_nodes()`，不改 catalog | P2 |
| D2 | 定位当前节点 | `.` 或 `Space` 跳到 `group.now` 行 | P2 |
| D3 | 括号粘贴 | `EnableBracketedPaste` + 处理 `CrosstermEvent::Paste`；退出与 panic hook 中对称 `DisableBracketedPaste`（`ratatui::restore()` 不管这个） | P2 |
| D4 | 本地 YAML 导入 | `AddSubscription` 接受绝对路径；`ProfileStore::create_local` 落地 `ProfileKind::Local` | P1 |
| D5 | 订阅自动更新 | `on_tick` 与 `daemon::supervise` 按 `updated_at + interval_hours*3600` 触发；失败静默降级为日志 | P1 |
| D6 | `ipv6` 跟随订阅 | `bool` → `Option<bool>`，`None` 时不写该键（当前默认 `false` 会静默关掉订阅里的 IPv6） | P1 |

### D 批的三处偏差（实现时按实际代码调整）

1. **D3 的对称清理用 `Drop` 而不是 panic hook**：`run()` 里的 `BracketedPaste` 守卫在正常返回和 unwind 时都会 drop，比再装一个 hook 少一处状态；`ratatui::init()` 的 hook 先恢复终端，随后守卫写 `ESC[?2004l` 在 cooked 模式下也是无害的控制序列。
2. **D5 在 TUI 侧多了一层节流**：`ProfilesState::last_auto_check`（60 秒一次）与 `auto_attempts`（失败后按订阅声明的间隔重试，而不是每分钟）。没有这两层，一个挂掉的机场会每分钟弹一次错误提示。
3. **D4 的"路径"判定放在两处**：界面只挡"既不像 URL 也不像路径"的输入（`looks_like_path`），真正的读取、校验、拒绝都由 controller 做——界面不做文件系统判断。

---

## 验收与回归

每个批次结束执行：

```powershell
cd mihomo-tui
cargo check --all-targets --message-format=short
cargo test                       # 单测 + frames + ansi_style
cargo clippy --all-targets -- -D warnings   # 若环境已有 clippy
```

真内核 E2E 需要显式开关，不作为本计划的必过项：

```powershell
$env:MIHOMO_TUI_CORE = "<path>\mihomo.exe"; cargo test --test core_e2e -- --nocapture
```

**回归关注点**：`tests/frames.rs` 与 `tests/ansi_style.rs` 是 UI 改动的哨兵——A6 改动标题样式后，`ansi_style` 的"不得出现 SGR 2"断言在彩色模式下不受影响（`dim()` 在彩色模式只改前景色），但需要确认单色模式测试仍然通过。

---

## 变更记录

| 批次 | 完成项 | 验证 |
|---|---|---|
| A | A1–A7 | `cargo check --all-targets` 通过；`cargo test` 285 通过 |
| B | B1–B4 | 同上；`cargo clippy --all-targets` 无告警；`cargo fmt --check` 干净 |
| C | C1–C3 | `cargo test` 291 通过；clippy / fmt 干净；`frames.rs`、`ansi_style.rs` 回归全绿 |
| D | — | 待排期 |

---

## 8. 本次实施记录

### 8.1 前置：工作区 AC 权限修复

`cargo check` 一开始直接失败：

```
error: failed to open: D:\Program\aaa\mihomo-tui\target\debug\.cargo-build-lock
Caused by: 拒绝访问。 (os error 5)
```

`target\debug` 与 `target` 两个目录缺少当前用户的 `WRITE_OWNER`，导致任何进程都无法在其中创建文件。用 `diagnose-windows-sandbox-acl` 的单一命令（未提权）为这两个目录补上当前用户的完全控制条目并复核通过；备份与恢复脚本留在 `acl-recovery/`（`acl-backup-*.json` 与其 `.ps1`），需要时可原样回滚。文件内容与所有者均未改动。

### 8.2 逐条实施

| 条目 | 实施内容 | 文件 |
|---|---|---|
| **A1** | 新增 `Tab::jump_key()`（`index + 1`），6 处硬编码编号改为动态格式化；新增单测 `jump_keys_match_the_rendered_tab_order` | `src/protocol.rs`、`src/controller.rs` |
| **A2** | 删除 `on_settings_key` 的 `KeyCode::Esc => self.request_quit()`；改为落到 `_ =>` 无操作，并注释说明原因 | `src/app.rs` |
| **A3** | `eprintln!` 改为 `tracing::debug!(%method, %url, "http")` | `src/api.rs` |
| **A4** | `SettingField` 新增 `ExportDiagnostics`（`FieldKind::Action`），归入 `Advanced` 卡片，排在 `runtime config` 之后；`on_settings_field_action` 返回 `Command::ExportDiagnostics`；`apply_text` 归入只读分支 | `src/settings.rs`、`src/app.rs` |
| **A5** | 删除未使用的 `Settings::fields()`、`SettingCard::neighbour()`、`SettingCard::vertical()`；重写 `ui/settings.rs` 头注释与 `SettingField::panel()` 文档，使其与实际交互（原地翻转 / 原地下拉 / 分组弹窗 / 文本对话框）一致 | `src/settings.rs`、`src/ui/settings.rs` |
| **A6** | 卡片标题新增非色彩线索：聚焦卡片 `accent_bold()`，非聚焦卡片 `dim()`；单色终端下即为 `BOLD` vs `DIM` | `src/ui/settings.rs` |
| **A7** | 新增 `Mode::index()`；全局键 `M` 打开 `Overlay::ModePicker`（光标落在当前模式），保留 `m` 循环；帮助表补 `M` 与 Settings 段的 `h l` | `src/model.rs`、`src/app.rs`、`src/ui/hints.rs` |
| **B1** | `stop_core` 在关闭监听之前调用新的 `release_system_proxy()`：查询系统代理，仅当指向本机 `mixed_port` 环回端点时才关闭，并推送状态、提示用户；抽出纯函数 `is_our_inbound(server, port)` | `src/controller.rs` |
| **B2** | `CoreLock` 新增 `#[serde(default)] sysproxy_owned`；新增 `record_sysproxy_owned()` 同步内存标志与磁盘记录；`attach()` 领养内核时从记录恢复归属；`daemon` 写锁时固定为 `false` | `src/ownership.rs`、`src/controller.rs`、`src/daemon.rs` |
| **B3** | 新增 `pending_restart` 字段与纯函数 `hot_reload_allowed(pending, active)`；`save_settings` 在 `core_changed && 核心运行中` 时置位并提示 `S` 重启；`apply_profile`、`reload_core`、`regenerate_after_update`、`set_tun` 在置位期间**拒绝写入/热重载**并给出可执行提示；内核成功启动与停止时清零 | `src/controller.rs` |
| **B4** | `ports::wait_free` 与 `ownership::wait_gone` 改为 `async fn`，内部 `tokio::time::sleep`；同步调用点（`controller`、`daemon`）加 `.await`；`ownership` 既有测试改 `#[tokio::test]` | `src/ports.rs`、`src/ownership.rs`、`src/controller.rs`、`src/daemon.rs` |
| **C1** | `Event` 新增 `Resize { width, height }`；`App` 新增 `viewport`，`update` 收到后同时推导 `proxies.wide`；删除 `LogsState::screen_width/screen_height` 与 `ui::draw` 里的回写；`Info` 弹窗改用 `app.viewport` 计算页高；`tui.rs` 在首帧前与每次尺寸变化（含 tick 轮询兜底）发送该事件 | `src/protocol.rs`、`src/app.rs`、`src/ui/mod.rs`、`src/tui.rs` |
| **C2** | 新增 `wait_for_stop()`（Unix 监听 `SIGTERM`/`SIGHUP`，其它平台永不完成），在 `event_loop` 的 `select!` 中以 `tokio::pin!` 复用一个 future，触发时发送 `Command::Quit` 并跳出循环，保证 `ratatui::restore()` 与 `ConsoleMode::drop` 执行 | `src/tui.rs` |
| **C3** | 新增 `needs_frame(event, tab)`：`Traffic` 只在 Home、`Connections` 只在 Connections、`Catalog` 只在 Home/Proxies、`Log` 只在 Logs 触发重绘，其余事件一律重绘；事件到达后先 `try_recv` 排空队列再绘制一帧；抽出 `apply()` 统一「送入状态机 + 转发命令」 | `src/tui.rs` |

### 8.3 新增回归测试

| 测试 | 覆盖 |
|---|---|
| `protocol::tests::jump_keys_match_the_rendered_tab_order` | 每个 Tab 的提示编号与顶栏顺序一致 |
| `app::tests::esc_in_the_settings_root_never_quits` | Settings 根视图 `Esc` 不弹退出框、不置 `should_quit`，`q` 仍可退出 |
| `app::tests::shift_m_opens_the_mode_picker_and_keeps_m_cycling` | `M` 打开选择器并落在当前模式、`Esc` 取消、`Enter` 产出 `SetMode`、`m` 仍循环 |
| `app::tests::the_diagnostics_row_asks_the_controller` | `Advanced` 的 diagnostics 行产出 `Command::ExportDiagnostics` |
| `ui::settings::tests::the_focused_card_stays_findable_without_colour` | 单色主题下聚焦卡片标题 `BOLD`、非聚焦 `DIM`、无前景色 |
| `ui::settings::tests::the_selected_card_is_marked_by_its_border_and_title` | 彩色主题仍以边框色 + 标题字重双重标记 |
| `ports::tests::waiting_gives_a_just_released_port_a_moment` | 占用中的端口超时返回 `false`，释放后返回 `true` |
| `ownership::tests::an_older_record_without_the_proxy_flag_still_loads` | 旧版 `core.json`（无新字段）仍可解析，默认 `false` |
| `ownership::tests::a_record_round_trips_through_disk` | `sysproxy_owned` 随记录持久化 |
| `controller::tests::a_pending_restart_blocks_a_hot_reload_only_while_the_core_runs` | `hot_reload_allowed` 的四种组合 |
| `controller::tests::only_our_own_loopback_inbound_is_recognised` | `is_our_inbound` 的正例（`127.0.0.1`/`localhost`/`[::1]`/大小写/空格）与反例（异端口、异主机、无端口、非数字端口） |
| `app::tests::the_viewport_comes_from_events_not_from_the_last_frame` | `Resize` 更新 `viewport` 并由宽度推导 `proxies.wide` |
| `app::tests::a_popup_pages_by_the_reported_viewport_before_any_frame` | 未绘制任何帧时，`Info` 弹窗的 `PageDown` 按注入的 80×12 计算页高（6 行），并止于最后一行 |
| `tui::tests::traffic_only_repaints_the_page_that_shows_it` | 1 Hz 流量事件不再重绘其余 5 个页面 |
| `tui::tests::a_replayed_log_does_not_repaint_other_pages` | 内核日志回放不重绘无关页面 |
| `tui::tests::a_catalog_matters_where_it_is_read` | `Catalog` 重绘 Home（GLOBAL 路由行）与 Proxies |
| `tui::tests::everything_the_user_causes_repaints` | 按键 / 尺寸 / 通知必定重绘 |

### 8.4 验证命令与结果

```text
cargo check --all-targets --message-format=short   → Finished，无 error / warning
cargo test                                         → 291 + 4 + 1 + 29 全绿
cargo clippy --all-targets                         → 无 warning
cargo fmt --check                                  → 干净
```

C 批的回归重点 `tests/frames.rs`（多尺寸帧断言）与 `tests/ansi_style.rs`（真实 ANSI 流）全部通过：`Resize` 注入没有改变任何绘制路径，`needs_frame` 只是跳过"没有可见变化"的重绘。

一处测试约定随 C1 变化：`ui/logs.rs` 的两个渲染辅助函数现在先发送 `Event::Resize{width, height}` 再绘制——「以某尺寸渲染」等价于「终端就是该尺寸」，页高来自事件而非上一帧。

真内核 E2E（`tests/core_e2e.rs`）需 `MIHOMO_TUI_CORE` 指向 mihomo 二进制，本次未启用（该测试在未设置时自动 skip，已计入上表的 0 tests 组）。

### 8.5 行为变化（需进 CHANGELOG）

1. **Settings 页 `Esc` 不再退出**：退出统一走 `q` / `Ctrl+C`。
2. **`M` 新增**：打开模式选择器；`m` 行为不变。
3. **Settings → Advanced 新增 `diagnostics` 行**：写出 `diagnostics.txt` 并提示路径。
4. **停内核会关闭指向它的系统代理**：若系统代理指向别的地址则不动。
5. **改了监听地址 / 端口 / secret 后热重载会被拒绝**：提示先按 `S` 重启（此前会静默产出"文件与进程不一致"的状态）。
6. **`MIHOMO_TUI_TRACE_HTTP`** 的 HTTP 追踪改为写 `logs/app.log`（`MIHOMO_TUI_LOG=debug` 可见），不再污染终端。
7. **`SIGTERM` / `SIGHUP` 优雅退出**：恢复终端（raw mode / alternate screen / 代码页）后退出，不再把终端留在异常状态。
8. **重绘范围收窄**：停留在 Profiles / Settings / Logs 等页面时，每秒的流量事件与内核日志不再触发整屏重绘；突发事件合并为一帧。

### 8.6 第二轮：交互与视觉细节（批次 E）

发现于 A+B+C 落地后的实操反馈，三项都是"能用但不顺手"的问题，改动集中在状态机与两处绘制。

| 项 | 改动 | 文件 |
|---|---|---|
| **E1** | 新增 `app::SCROLL_MARGIN = 4`；代理两个 `List` 加 `.scroll_padding(4)`；新增 `ui::keep_margin()` 给订阅/连接两个 `Table` 放置 offset（表头行已扣除）；`LogsState::reconcile` 增加 `cursor_moved` 参数，数据追加时余量为 0（暂停阅读不被顶走）；`settings::follow` 目标区间改为 `anchor-margin .. anchor+height+margin` | `src/app.rs`、`src/ui/mod.rs`、`src/ui/proxies.rs`、`src/ui/profiles.rs`、`src/ui/connections.rs`、`src/ui/logs.rs`、`src/ui/settings.rs` |
| **E2** | `SettingsState::move_item` 越过末行时按方向进入相邻卡片（向下到新卡首行、向上到新卡末行），跳过空卡；整页首尾才停住 | `src/app.rs` |
| **E3** | 卡片行改为「光标 / 名称 / 值 / `>`」紧排，`>` 与数值之间只留一格；数值列让出两格；行尾补空白 span 保证选中行高亮仍是整条 | `src/ui/settings.rs` |

**新增/调整的测试**：

| 测试 | 断言 |
|---|---|
| `ui::tests::a_scrolling_table_keeps_four_rows_around_the_cursor` | 表在中段留 4 行、到底让位、短列表不滚动 |
| `ui::tests::a_cursor_inside_the_margin_does_not_move_the_table` | 余量内的单行移动不推动页面 |
| `ui::settings::tests::following_keeps_four_rows_of_context` | `follow` 的余量、上/下边界、矮视口收缩 |
| `ui::settings::tests::the_marker_sits_next_to_the_value` | `>` 与数值只隔一个空格 |
| `app::tests::walking_past_the_last_row_enters_the_next_card` | 跨卡片续行，以及反向落点 |
| `app::tests::the_first_and_last_row_are_the_ends_of_the_page` | 整页首尾才停住 |
| `ui::logs::tests::pages_move_by_the_visible_height_and_keep_their_rows` | 翻页保留余量，且第二页起恢复整页步长 |
| `ui::logs::tests::scrolling_back_pauses_follow` | 暂停后新行不移动画面（回归保护） |

**验证**：`cargo test` 296 通过（+5 条新测试、4 条既有断言按新语义更新）、`cargo clippy --all-targets` 无告警、`cargo fmt --check` 干净。

**一处刻意的取舍**：日志页 `reconcile` 只在"用户移动了光标"时施加余量。若每帧都算，暂停阅读时新到的行会把画面顶走——那正是 E1 要避免的"滚动在光标下发生"。

### 8.7 第三轮：功能与体验（批次 D）

| 项 | 改动 | 文件 |
|---|---|---|
| **D1** | 新增 `NodeSort { Listed, Delay, Name }` 与 `ProxiesState::sort`；`visible_nodes()` 在过滤后排序，延迟排序把"未测速 / 超时"合为 `u64::MAX` 置底并按名字破平；`o` 切档时按**节点名**把光标落回同一行；节点栏标题仅在非 `Listed` 时追加 `· delay` / `· name` | `src/app.rs`、`src/ui/proxies.rs` |
| **D2** | `.` 与 `Space` 都把光标放到 `group.now` 行（同时把焦点切到节点栏）；找不到（被过滤掉）时什么都不做 | `src/app.rs` |
| **D3** | `BracketedPaste` 守卫：进入时 `EnableBracketedPaste`，drop 时 `DisableBracketedPaste`；按键线程新增 `CrosstermEvent::Paste → Event::Paste`；`App::on_paste` 只把文本插进"当前有光标的输入"（弹窗 / 面板编辑行 / 三个搜索框），**不重放为按键**，换行与控制符压成空格并截断 1024 字符 | `src/tui.rs`、`src/protocol.rs`、`src/app.rs` |
| **D4** | `ProfileKind::Local` 落地：`Profile.source` 记录来源、`ProfileStore::create_local/update_local`；`AddSubscription` 现在是"URL 或路径"，非 URL 走 `import_local`（`absolutize` 展开 `~`、校验 YAML、复制进 `profiles/`）；`u` / `U` 对本地档改为**重读源文件**；弹窗提示与空状态文案同步 | `src/profile.rs`、`src/controller.rs`、`src/paths.rs`、`src/app.rs`、`src/subscription.rs`、`src/ui/profiles.rs` |
| **D5** | `Profile::due_at/is_due`（仅 Remote、有 `interval_hours`）；TUI 在 `Event::Tick` 里每分钟查一次、一次只发一个 `UpdateProfile`，并用 `auto_attempts` 把失败重试压到"下一个间隔"；daemon 在 `supervise` 的 select 里加 10 分钟 ticker，命中后下载 → 落盘 → 重新生成 runtime config → `api.reload`，失败只写日志 | `src/profile.rs`、`src/app.rs`、`src/daemon.rs`、`src/controller.rs` |
| **D6** | `Settings::ipv6` 改为 `Option<bool>`（`None` 不写键、不序列化）；切换在 `follow → on → off` 之间轮转，卡片显示 `follow`；`apply_text` 接受 `follow/profile/auto/-/空` | `src/settings.rs`、`src/runtime_config.rs` |

**新增/调整的测试**：

| 测试 | 断言 |
|---|---|
| `app::tests::the_node_list_cycles_through_three_orders` | 三档顺序都不同于原始顺序（测试数据刻意构造） |
| `app::tests::reordering_keeps_the_cursor_on_the_same_node` | 切档后高亮仍在同一节点上 |
| `app::tests::dot_returns_to_the_node_in_use` | `.` 与 `Space` 都回到 `now` 行 |
| `app::tests::pasting_a_url_fills_the_dialog_without_submitting_it` | 粘贴含 `\r\n` 的 URL 不提交，值被 trim |
| `app::tests::a_paste_needs_an_input_to_land_in` | 无输入时丢弃；搜索框里插入并重新过滤 |
| `app::tests::the_add_dialog_accepts_a_path_to_a_yaml_file` | 路径原样进 `AddSubscription` |
| `app::tests::a_bare_word_is_neither_a_url_nor_a_path` | 两者都不是时给错误提示且弹窗不关闭 |
| `app::tests::a_tick_updates_the_subscription_whose_interval_elapsed` | 只更新到期的那一个，且同一分钟内不重复 |
| `app::tests::an_in_flight_download_is_not_started_again` | `pending` 中的档不重复触发 |
| `app::tests::the_ipv6_switch_cycles_through_follow_on_off` | 三态轮转，回到 `None` 时卡片显示 `follow` |
| `profile::tests::a_local_profile_copies_the_file_and_re_reads_its_source` | `kind/source/host/refresh_source`、重新导入、非法文件被拒 |
| `profile::tests::a_local_import_is_still_validated` | 坏 YAML 不入库 |
| `profile::tests::the_source_is_not_written_for_remote_profiles` | 索引里不出现 `source`，远端从 URL 刷新 |
| `profile::tests::only_remote_profiles_with_an_interval_become_due` | 到期边界、无间隔、本地档（即便文件写了间隔）都不触发 |
| `paths::tests::a_leading_tilde_is_the_home_directory` | `~/x` 展开；`backup~1.yaml` 不动 |
| `runtime_config::tests::an_unset_ipv6_switch_leaves_the_profile_alone` | `None` 时订阅里的 `ipv6: true` 原样保留 |

**验证**：`cargo test` 312 + 4 + 1 + 29 全绿（+16 条）、`cargo clippy --all-targets` 无告警、`cargo fmt --check` 干净；92×20 的帧渲染人工核对过三档排序标题、`o sort` 页脚提示、本地档行、粘贴后的添加弹窗。

**两处顺带的修正**：

- 页脚布局改为**先给流量读数留位**，再排按键提示——此前加两个提示会把订阅流量挤出 120 列（`ui::footer` 的回归测试暴露了这点）。数据优先于装饰。
- `Settings` 的 `ipv6` 行在卡片上显示 `follow` 而不是 `off`，避免"跟着订阅"被读成"关掉了"。

### 8.8 第四轮：选中与输入可见性（批次 F）

来自截图反馈的四个现象，其中两个是 bug：面板下拉**没有画光标**，面板内编辑**不移动终端光标**。

| 项 | 症状 | 根因 | 修法 |
|---|---|---|---|
| **F1** | 二级菜单行名发暗 | 面板行名用 `theme.dim()`（DarkGray），卡片页用 `accent` | 统一为 `accent`；`dim` 只留给时间戳、`(profile)` 这类次要值 |
| **F2** | 选中行不明显（全界面） | `selection()` 只有 `BOLD`，而 `highlight_style` / `row_highlight_style` 是渲染后整行 patch，为了不盖掉语义色只敢加粗 | `selection()` = 强调色 + 加粗（单色终端退化为加粗）；新增 `emphasis()`（仅加粗）给带语义色的单元格；光标符移到行内，由行自己决定颜色 |
| **F3** | 二级菜单下拉光标消失 | 面板那份列表只给选中项加粗，**没有画 `›`** | 抽出 `ui::option_list()`，设置页内联列表与面板列表共用；面板下拉对齐到值列、宽度取最长项、边框用非强调色 |
| **F4** | 需要输入的栏目输入引导不足 | 面板编辑时不设置终端光标；页脚只说 `Enter change`；`‹ ›` 提示被裁在卡片外 | 编辑时调用 `set_cursor_position`（与输入弹窗同一套 `input_window`）；页脚按行类型给 `Enter edit / pick / toggle`，编辑时 `Enter save · Esc cancel`；为提示预留列宽 |

**关键取舍：哪些地方允许"整行上色"**

`row_highlight_style` 是渲染后 patch，一旦上色就把延迟绿、配额红、日志级别色一并覆盖。所以改成**按 span 决定**：

| 位置 | 选中行 | 理由 |
|---|---|---|
| 设置卡片行、二级面板行 | 整行强调色 + 加粗 | 表单里没有语义色，可以放心刷成一条 |
| 节点 / 分组列表 | 光标符与名称强调，类型与延迟只加粗 | 延迟分档是信息 |
| 订阅表、连接表 | 名称/主机强调，其余只加粗 | 配额告警、字节数颜色是信息 |
| 日志行 | 光标符强调，时间/级别/消息只加粗 | 级别色是信息 |

**新增/调整的测试**：

| 测试 | 断言 |
|---|---|
| `theme::tests::selected_rows_are_accent_weight_without_reverse_or_a_background` | 有强调色、加粗、无背景、无 REVERSED；单色下无前景色 |
| `theme::tests::emphasis_never_paints_over_a_semantic_colour` | `latency().patch(emphasis())` 仍是绿色 |
| `ui::overlay::tests::panel_labels_are_readable_not_greyed_out` | 面板行名用强调色而非暗灰（显式主题，不依赖运行环境） |
| `ui::overlay::tests::the_selected_panel_row_shows_its_cursor_and_what_enter_does` | `› mode` + `‹ ›` + `Enter pick` / `Enter edit` / `Enter toggle` |
| `ui::overlay::tests::the_open_option_list_has_a_visible_cursor` | 下拉里 `› redir-host`，未选中项保留光标列 |
| `ui::overlay::tests::editing_a_panel_row_puts_the_terminal_cursor_in_the_value` | 编辑态 `cursor_visible()` 为真，且光标落在被编辑的那一行 |
| `ui::proxies::tests::only_the_focused_pane_has_an_active_border_and_cursor_marker` | 更新为"行内光标 + 语义色不变"的新契约 |

**验证**：`cargo test` 317 + 4 + 1 + 29 全绿（+5 条）、`cargo clippy --all-targets` 无告警、`cargo fmt --check` 干净；100×26 的设置页/面板/下拉/编辑态逐格核对过前景色与修饰符。

**一处刻意的克制**：没有用 `REVERSED`，也没有画背景色。反色会把语义色一起反转（浅色终端上整行变白底黑字），背景色则无法预知终端底色；强调色 + 字重 + 字形三者在任何终端上都成立。

### 8.9 第五轮：设置项解释（批次 G）

设置项的标签只有 12 列，`via core`、`delay`、`dns override` 这类名字说不清"值写到哪里、改了什么、默认有什么代价"。加一层按需解释：

| 项 | 做法 |
|---|---|
| **G1** | `SettingField::explain()` 返回 `Option<&'static str>`（26 项里 25 项有文本，`version` 自明）；设置页按 `i` 打开现有的 `Overlay::Info`（可滚动），正文先给 `current: <值>` 再给解释；有解释的行在**选中时**行尾显示暗色 `?`，页脚同时出现 `i explain` |

**几个设计取舍**：

- **标记只出现在选中行**。一开始做成常驻列，结果 26 行里 24 行都有 `?` —— 满屏标记等于没标记。现在退化为"光标停在有解释的行上时出现"，比常驻少 2 列占用，且信息量正好（能不能按 `i` 就是当前这一行的事）。
- **标记列仍然预留**：`help = 2` 从行宽里扣掉，所以光标上下移动时数值不会左右跳。
- **`i` 复用信息弹窗**而不是新造一个：滚动、页码、`Esc` 关闭都是现成的；正文里 `\n\n` 分段，`info_rows` 顺手从"按单元格硬折"改成**按词折行**（散文硬折会断在词中间，YAML 行短，不受影响）。
- **页脚顺序调整**为 `Enter open / i explain / h/l card / j/k row`：60 列时被挤掉的是 `j/k row`，而不是新增的 `i`。
- 文本里不再用反引号包代码词——这个弹窗不渲染 markdown，`'dns:'` 这样的单引号在纯文本里也读得通。

**新增测试**：

| 测试 | 断言 |
|---|---|
| `app::tests::i_explains_the_row_under_the_cursor` | 打开 `Info`、标题是字段全名、正文以 `current: off` 开头、`Esc` 关闭且不改光标 |
| `app::tests::a_row_without_an_explanation_keeps_i_silent` | `version` 上按 `i` 什么都不发生 |
| `app::tests::the_footer_advertises_i_only_for_explained_rows` | 页脚 `i` 提示随行切换出现/消失 |
| `ui::settings::tests::the_help_marker_follows_the_cursor_and_its_explanation` | 全页只有一个 `?`，且在被选中的那一行；`version` 行没有 |
| `ui::overlay::tests::long_prose_wraps_between_words` | 长句按词折行、不超宽、短行原样保留 |

**验证**：`cargo test` 322 + 4 + 1 + 29 全绿（+5 条）、`cargo clippy --all-targets` 无告警、`cargo fmt --check` 干净；100×26 与 60×18 两档帧渲染核对过 `?` 标记、页脚提示与弹窗折行。

**未做（留给下一批）**：二级面板里的行（`fake-ip filter`、`tproxy port` 等）还没有解释文本——`PanelRow` 加一个 `explain` 字段即可，25 段文字工作量，等确认这个交互手感再补。

