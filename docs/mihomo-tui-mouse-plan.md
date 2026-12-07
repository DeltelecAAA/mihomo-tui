# mihomo-tui 鼠标适配方案

> 目标：让界面可以用鼠标点、滚、拖，并且因为接了鼠标而**不丢掉文字复制**。
> 结论先说：鼠标必须**可选**（默认关闭），命中测试用「绘制期登记矩形」，复制要自己做一套「只选文字」的选区。

---

## 0. 实施状态（2026-06 更新）

**M1 + M2 已落地**，M3 的滚轮部分也已落地，M4（拖选复制）未做：

| 已实现 | 说明 |
|---|---|
| 开关 | 设置页 `App · mouse`（默认关）+ `--mouse`（只这次）；启用/停用即时生效，退出与 panic 都恢复终端 |
| 事件 | `Event::Mouse { action, column, row }`，`action` 只有 `Click` / `DoubleClick` / `ScrollUp` / `ScrollDown`；双击窗口 400 ms，由按键线程判定 |
| 命中 | `app.hits` 在**绘制期**重建：页签、代理两栏、订阅、连接、日志、设置卡片与行 |
| 单击 | 只移动光标（页签例外：直接切页），绝不激活 |
| 双击 | 等价于该页的 `Enter`（选节点 / 应用订阅 / 连接详情 / 展开日志 / 打开设置项） |
| 滚轮 | ±3 行移动当前列表光标 |
| 弹层 | 有弹层时鼠标事件全部忽略——弹层背后不可误点 |

**未做**：滚动条、悬停高亮、拖选复制、右键菜单、滚轮滚动日志视图（当前是移动光标）。
弹层内部的选项列表与按钮也还没有命中区域（只支持键盘）。

## 0. 三个结论

1. **默认关闭，`--mouse` / 设置项开启。** `EnableMouseCapture` 一旦打开，终端原生的拖选、滚轮回看、右键菜单**同时失效**——这三点对终端用户是硬损失，不能默认剥夺。
2. **命中测试在绘制期登记**（`app.hits: Vec<(Rect, Target)>`），而不是在鼠标事件里反推布局。绘制代码最清楚每个东西画在哪，忘了登记的结果是"这里点不动"，而不是"点错地方"。
3. **鼠标一开，复制就得自己实现。** 这也正好解决上一轮的诉求：自定义选区按字形过滤，跳过边框、补位空格、盲文/块字符，复制出来的只有文字。

---

## 1. 开启鼠标的代价（必须让用户知情）

| 能力 | 关闭鼠标 | 开启鼠标 |
|---|---|---|
| 拖选文字 | 终端原生 | 由我们画选区、我们写剪贴板 |
| 滚轮 | 终端翻回看（scrollback） | 变成事件，只有界面内滚动 |
| 右键 | 终端菜单（复制/粘贴） | 变成事件 |
| 中键粘贴 | 终端负责 | 失效（除非我们实现） |
| tmux / screen | 直接可用 | 需要 `set -g mouse on` 才会转发 |
| SSH | 直接可用 | OSC 52 才能把剪贴板带回本地 |

因此：`Settings::mouse: bool`（默认 `false`）+ `--mouse` 覆盖 + 设置页 `App · mouse` 行，与 `language` 同样的三处入口。启动时 `tui.rs` 按它决定是否 `EnableMouseCapture`，退出与 panic 时对称关闭（与 `BracketedPaste` 同一个守卫写法）。

---

## 2. 事件与状态机接线

```rust
// protocol.rs
pub enum MouseKind {
    Down(MouseButton),      // 左/右/中
    Up,
    Drag,                   // 按住移动
    ScrollUp,
    ScrollDown,
    Moved,
}
Event::Mouse { kind: MouseKind, column: u16, row: u16, modifiers: KeyModifiers }
```

- `tui.rs` 的按键线程新增 `CrosstermEvent::Mouse` → `Event::Mouse`；`needs_frame` 默认 `true`（鼠标事件一定引起重绘）。
- `app.rs` 的 `update` 入口：**先看 overlay**（弹层有焦点时鼠标只作用于弹层），再按 `self.tab` 分发到 `on_*_mouse`。
- 双击：crossterm 不提供，自己判定——同一格（容差 1 格）`Down` 两次且间隔 < 400 ms 记为 `DoubleClick`；三击视为普通点击。
- 拖动选择：`Down` 记锚点，`Drag` 更新末端，`Up` 结束并触发复制；`Moved` 不带按键时只更新悬停（第一版不做悬停高亮）。

---

## 3. 命中测试：绘制期登记

### 3.1 结构

```rust
// app.rs
pub enum Target {
    Tab(Tab),
    Group(usize),           // 代理分组行
    Node(usize),            // 代理节点行
    Profile(usize),
    Connection(usize),
    LogLine(u64),           // 日志用 id，不随插入漂移
    SettingCard(SettingCard),
    SettingRow(SettingCard, usize),
    PanelRow(usize),
    Option(usize),
    Confirm,                // 确认框的按钮
    Dismiss,                // 弹层外部（关闭）
}
pub hits: Vec<(Rect, Target)>,
```

`ui::draw` 每帧开头 `app.hits.clear()`，各 `draw_*` 在**画完一块之后**把自己那块的矩形 push 进去。查找：

```rust
fn hit(&self, column: u16, row: u16) -> Option<&Target> {
    let point = Position { x: column, y: row };
    self.hits.iter().rev()          // 后画的在上层
        .find(|(rect, _)| rect.contains(point))
        .map(|(_, target)| target)
}
```

### 3.2 各区域的登记点（都已有现成几何）

| 区域 | 现成几何 | 登记位置 |
|---|---|---|
| 页签 | `visible_tab_window` 已算出可见区间与每个标签宽度 | `draw_tab_bar`：按标签宽度累加 x |
| 代理两栏 | `draw` 里已切出左右 `Rect` | 栏标题 1 行 + 列表 `inner` |
| 列表行 | `ListState::offset()` / `TableState::offset()` 在渲染后已更新 | 无需重复计算：`index = offset + (row - list.y)` |
| 设置卡片 | `build_page` 产出 `page.rects[4]`，滚动量在 `app.settings_tab.scroll` | 逐行 `Rect{ y: card.y + 1 + item - scroll }` |
| 二级面板 | `centered()` + `block.inner()` | 每行 1 行高 |
| 下拉/确认 | 各自 `Rect` 已算好 | 每个选项 1 行；`Confirm` 是按钮那一行 |

**为什么不用"事件期重算布局"**：`ui/settings.rs` 的卡片高度、`proxies` 的两栏断点、`tab_window` 的截断逻辑都在绘制路径里，事件期重算等于把布局写两遍，必然漂移。登记法的唯一代价是"漏登记 = 点不动"。

---

## 4. 交互规格

| 位置 | 左键单击 | 双击 | 滚轮 | 右键 |
|---|---|---|---|---|
| 页签 | 切换 | — | 切上一个/下一个页签 | — |
| 代理·分组栏 | 选中该分组（节点栏回到第一行） | 进入节点栏 | 移动光标 | 复制分组名 |
| 代理·节点栏 | 选中该节点 | 选中并应用（= `Enter`） | 移动光标 | 复制节点名 |
| 订阅 | 选中 | 应用该订阅 | 移动光标 | 复制 URL / 本地路径 |
| 连接 | 选中 | 详情 | **滚动视图**，不动光标 | 复制 `host:port` |
| 日志 | 选中 | 整行展开 | **滚动视图** | 复制整行文本 |
| 设置·卡片标题 | 聚焦该卡 | — | 上/下移动一行 | — |
| 设置·行 | 选中 | 打开（= `Enter`） | 上/下移动一行 | `i` 解释 |
| 下拉列表 | 选中并**立即应用** | — | 移动选项 | 关闭 |
| 面板行 | 选中 | 打开（= `Enter`） | 移动选项 | — |
| 确认框按钮 | 点击 = `Enter` | — | — | — |
| 弹层外部 | 只对 `Confirm`/`Input` 关闭；`Info`/`Help` 不关（防止滚动误点） | — | — | — |

设计原则：
- **滚轮在"读"的页面滚视图，在"选"的页面动光标。** 日志/连接是阅读，光标留在原地；代理/订阅/设置是选择，滚轮就是 `j/k`（并保持四行余量）。
- **单击只移动光标，不改状态。** 双击才等于 `Enter`——避免误点把节点切了、把订阅应用了。
- 右键 = "对这个东西做点什么"，第一版只给复制（正好复用第 5 节的复制通道）。

---

## 5. 拖选与复制（文字可复制性）

鼠标接管后，终端原生选区不再可用，所以自己实现：

1. **可选择性判定**：`Theme::is_chrome(symbol)` —— 边框（`│ ─ ┌ ┐ └ ┘ ├ ┤ ┬ ┴ ┼`）、盲文/块（`⣿ ⠋ ⣀ ⢸`）、竖条（`▏ ▌`）、`·`/`›` 光标符与 `>` 提示符都算"装饰"，选区跳过它们；纯空格跳过；每行首尾空白 trim。
2. **选区渲染**：用 `Modifier::BOLD` + 强调色（与现有选中一致，不引入反色），范围 = 锚点格到当前格的矩形。
3. **复制内容**：只取文字格，跳过装饰格与补位空格，行间 `\n`，空行丢弃。这样从一行 `│ 混合端口   7890 >      ?│` 复制出来就是 `混合端口 7890`。
4. **剪贴板**：优先 OSC 52（`ESC ] 52 ; c ; <base64> BEL`，无依赖、SSH 可用，由 `tui.rs` 在帧之间写 stdout），失败再走平台命令（`pbcopy` / `clip` / `wl-copy` / `xclip`）。
5. **不接鼠标也能复制**：`y` 复制光标所在行的纯文本（节点名、URL、`host:port`、日志行、设置值）。这条不依赖 M1，可以先做。

---

## 6. 分期

| 期 | 内容 | 规模 | 风险 |
|---|---|---|---|
| **M1** | `Event::Mouse`、`MouseKind`、开关（设置项 + `--lang` 式 CLI）、`MouseCapture` 守卫、双击判定 | ~150 行 | 低 |
| **M2** | `hits` 登记与查找、页签/列表/设置行/弹层选项的点击 | ~250 行 | 中（漏登记=点不动） |
| **M3** | 滚轮（分页语义）、右键复制、双击激活 | ~120 行 | 低 |
| **M4** | 拖选 + `is_chrome` 过滤 + OSC 52/平台剪贴板 | ~200 行 | 中（选区几何） |
| **M5** | 帮助页与 CHANGELOG、`mouse` 设置项文案、tmux/SSH 说明 | ~80 行 | 低 |

合计 ~800 行。**建议顺序 M1 → M2 → M3 → M4**：前三期就能"点得动、滚得动"，M4 才是复制。若只想先解决复制，直接做 `y`（约 80 行，不碰鼠标）。

---

## 7. 测试

| 测试 | 断言 |
|---|---|
| `every_registered_hit_is_inside_the_viewport` | 100×26 / 60×16 两档，`hits` 全部落在各自区域内 |
| `the_tab_bar_registers_one_hit_per_visible_tab` | 点击第 N 个标签 → `Tab::ALL[N]` |
| `clicking_a_node_row_selects_it_like_j` | 鼠标点第 3 行与按 3 次 `j` 产生同样的状态与 `Command` |
| `double_click_applies_like_enter` | 两次 `Down` → `SelectNode` 命令 |
| `the_wheel_moves_the_cursor_and_keeps_the_margin` | 滚 5 格后光标与 offset 符合四行余量规则 |
| `the_wheel_scrolls_logs_without_moving_the_cursor` | 日志页滚轮只改 `top` |
| `selection_skips_chrome_and_padding` | 给一段含 `│ ⠋ ›` 的 buffer，复制结果不含它们、行尾无空格 |
| `a_click_outside_a_confirm_dialog_closes_it` | `Dismiss` 命中 |

---

## 8. 风险与不做的事

- **终端差异**：Windows Terminal / kitty / foot / iTerm2 都支持；老 conhost 只支持点击与滚轮，拖拽上报不稳定。策略是"支持不了就退回键盘"，任何鼠标动作都有等价按键。
- **不做**：拖选自动滚动（拖动到边缘时页面自己滚）、鼠标悬停高亮、可拖动分隔条、滚轮横向、选区跨屏持久化。这些都会显著增加状态。
- **`Ctrl+C` 语义不变**：仍退出（不是复制）。复制走 `y` 与拖选结束时的自动复制。
- **鼠标模式与 tmux**：文档里写明需要 `set -g mouse on`，否则 tmux 会吞掉事件。

---

## 9. 建议

1. 先做 **`y` 整行复制**（80 行，零风险，立刻解决"复制到的都是边框"这个实际问题）。
2. 再做 **M1+M2+M3**（~520 行）：点得动、滚得动，且不碰复制语义。
3. **M4 放最后**：只有在确认大家真用鼠标选字时再做，因为它需要把"哪一格是装饰"写进主题层，并引入剪贴板通道。

