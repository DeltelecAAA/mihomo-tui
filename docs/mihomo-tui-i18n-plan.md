# mihomo-tui 多语言（i18n）计划书

> 目标：界面文案可扩展地支持多语言，**新增一种语言 = 新增一个 YAML 文件**，不碰 Rust 代码。
> 首批语言：`en`（基准）、`zh-CN`、`ja`。
> 原则：默认英文；缺键回退英文并记一次日志；测试默认语言恒为 `en`，既有断言零改动。

---

## 0. 结论先行

- **存储**：编译期嵌入的 YAML（`include_str!`），用已有的 `serde_yaml_ng` 解析，**零新增依赖**。
- **取词**：`t(key) -> &'static str`（启动时把字符串 `Box::leak` 成 `'static`，所以 `label()/title()/explain()` 等 50+ 个签名不用改）。
- **复数/插值**：只用项目需要的那点能力——命名占位符 `{n}` `{name}` + `one/other` 两档（中文/日文只填 `other`）。
- **检测**：`--lang` > `MIHOMO_TUI_LANG` > `settings.yaml` 的 `language` > `LC_ALL/LC_MESSAGES/LANG`（Unix）/ `GetUserDefaultUILanguage`（Windows，`windows-sys` 已启用 `Win32_Globalization`）> `en`。
- **顺序**：先拆「标识 / 显示」（H3），再上基建（H1），否则中文界面会把 `start_tab: 首页` 写进配置文件，下次启动解析失败。

---

## 1. 盘点（2025 当前代码）

| 项 | 数量 | 备注 |
|---|---:|---|
| 生产环境句子型字面量 | 643 | 排除 `#[cfg(test)]` 与 `tests/` |
| `format!` 调用 | 318（120 条含文案插值） | 需要命名占位符 |
| `self.warn/ok/error/fail(` | 101 | 用户 toast |
| 帮助页 | 7 节 / 55 行 | 静态表 |
| 页脚 `Hint` | 43 处构造 | 参与宽度预算，会被丢弃 |
| `SettingField` 的 label/name/explain | 27 / 27 / 25 | label 有 22 列上限 |
| `count_label` 复数调用 | 4 处 | node / connection / subscription / day |
| 测试里的英文断言 | 231 | 依赖默认英文 |
| 整帧钉死的测试 | `tests/frames.rs`、`tests/ansi_style.rs`、帮助页 | 逐字比对 |

---

## 2. 五个结构性障碍（真正的工作量）

| # | 问题 | 位置 | 处理 |
|---|---|---|---|
| 1 | `Mode::api_value()` 返回 `label()`，显示串即协议值 | `model.rs:33-44` | 拆 `Mode::id()` 与 `Mode::display()` |
| 2 | `start_tab` 存 `Tab::title()` 并用它反查 | `settings.rs:1203-1210` | 存稳定 id（`home`），读入时兼容旧值 |
| 3 | `settings.log_level` 存显示串，选项列表用显示串回查 | `settings.rs:826-867` | 同上，存 id |
| 4 | 静态表全是 `&'static str` | `hints.rs`、`settings.rs` | 改为「键 + 运行时取词」 |
| 5 | 宽度：CJK 双宽、德/俄文更长；`LABEL = 22` / `= 9` | `ui/settings.rs:21`、`ui/home.rs:32` | 每类标签备「短/长」两键；`pad()` 已按 cell 截断，不会撑破边框 |

另有两条「文案类」数据：`humanize_age`（`2m ago`）与固定日期 `%Y-%m-%d`。

---

## 3. 目录与键规范

```
src/i18n/
├── mod.rs        # Catalog、t/t_args/t_count、检测、set_lang
├── en.yaml       # 基准：键的权威来源
├── zh-CN.yaml
└── ja.yaml
```

键按「屏幕结构」分层，一名一义：

```yaml
tab.home: Home                 # 页签
hint.proxies.filter: filter    # 页脚提示（keys 不翻，只翻 label）
help.proxies.title: Proxies    # 帮助页小节
help.proxies.rows.j: ...       # 帮助页行（用序号或语义化键名）
field.mixed_port.short: mixed port   # 22 列卡片行
field.mixed_port.name: mixed port    # 弹窗标题
field.mixed_port.explain: |          # `i` 长文
  ...
count.node.one: "{n} node"
count.node.other: "{n} nodes"
age.minutes: "{n}m ago"
```

约定：英文用小写（`mixed port`）保持现有风格；中文无大小写；德文名词首字母大写——写在目录注释里给译者。

---

## 4. 分期

| 期 | 内容 | 规模 | 风险 | 验收 |
|---|---|---|---|---|
| **H3** | `Mode`/`LogLevel`/`Tab` 拆 id 与 display；`start_tab` 存 id 并兼容旧值 | ~120 行 | 高（碰持久化） | 旧 `settings.yaml` 可读；内核仍收到 `rule/global/direct` |
| **H1** | `i18n` 模块、`--lang`、`language` 设置行、`t()` 回退与键齐测试 | ~300 行 | 低 | 只有设置项与模块，英文界面逐字节不变 |
| **H2** | 静态表搬迁：页签、页脚提示、帮助页、设置 label/name/explain | ~700 行（多为 YAML） | 中（面广但机械） | `tests/frames.rs` 不需要改 |
| **H4** | 动态文案：101 处 toast + 插值 + 复数 + 时间/日期 | ~350 行 | 中 | 中文下「1 个节点 / 2 个节点」正确 |
| **H5** | 三语目录补全 + 60×16 / 100×26 逐屏走查 | ~700 行文本 | 中 | 页脚在 60 列仍保留关键键 |

合计约 2200 行，其中一半是 YAML 文本。

---

## 5. 本次落地范围（H3 + H1 + H2 + 复数/时间）

- H3：`Mode::id/display`、`LogLevel::id/display`、`Tab::id/title`、`start_tab` 双读单写。
- H1：`src/i18n/mod.rs`（`t`/`t_args`/`t_count`/`resolve`/`set_lang`/`available`）、`--lang`、`Settings::language`、设置页 `App · language` 行。
- H2：页签、页脚 43 条提示、帮助页 7 节 55 行、设置 27 个 `short` + 27 个 `name` + 25 段 `explain`、7 条输入提示。
- 复数与时间：`count_label` → `count.*`；`humanize_age` → `age.*`。
- 三个语言包同时写全，键集合由测试强制对齐。

**不在本次范围**：`controller.rs` 的 135 条 toast（H4 剩余部分）、`doctor.rs` 输出、`tracing` 日志（决定永久保持英文，便于 grep 与贴 issue）。

---

## 5.1 落地状态（已完成）

| 内容 | 状态 |
|---|---|
| `src/i18n/mod.rs`：`t` / `t_args` / `t_count` / `canonical` / `resolve` / `set_lang` / `display_name` | ✅ |
| 三个语言包 `en.yaml` / `zh-CN.yaml` / `ja.yaml`，**各 468 键**，由测试强制对齐 | ✅ |
| 页签、页脚 34 条提示、帮助页 7 节 62 行、设置 4 张卡片标题 + 27×2 标签 + 25 段解释 + 7 条输入提示 | ✅ |
| 主页（5 个面板标题、36 个行标签、状态词、动作词、路由行）、代理页、连接页、日志页、订阅页 | ✅ |
| 弹层：输入/确认/信息/模式选择/设置面板的页脚与标题，`(active)` 等 | ✅ |
| 复数 `count.*`、时间 `age.*`、状态 `status.*` / `core.*`、系统代理层级 `layer.*` | ✅ |
| **全部 81 条操作反馈（toast）**：内核启停、订阅增删改、设置保存、TUN、模式、连接、测速、系统代理 | ✅ |
| 标识/显示分离：`Tab::id/matches_name`、`Mode::id/display`、`CoreState::label` 翻译、`log_level` 存 id 只翻显示、`start_tab` 存 id 并兼容旧值 | ✅ |
| `--lang`、`MIHOMO_TUI_LANG`、`settings.yaml` 的 `language`、Windows `GetUserDefaultUILanguage`、Unix `LC_ALL/LANG` | ✅ |
| 设置页 `App · language` 行（列表选择，切换即时生效并写回） | ✅ |
| 测试：默认英文（`cfg(test)` 下语言是 thread-local，并行测试互不干扰）、键齐/键多余/占位符/空值/键存在性 | ✅ |

**永久保持英文（有意为之）**：`tracing` 日志（便于 grep、贴 issue）、`doctor` 的技术细节（路径、端口、内核版本）、`--help` 的参数名、`runtime/config.yaml` 的注释、内核日志与节点/订阅名（那是数据）。

---

## 6. 验收清单

```powershell
cd mihomo-tui
cargo test          # 全部绿；含 i18n 键齐、检测、复数、宽度回归
cargo clippy --all-targets
cargo fmt --check
```

人工走查（`--lang zh-CN` 与 `--lang ja`）：

1. 六个页签标题与页脚提示；
2. 帮助页（`?`）全文可达、不溢出 72 列；
3. 设置页四张卡的行标签不被截断成半个词，`i` 弹窗折行正常；
4. 60×16：页脚仍保留 `Enter` 与关键提示；
5. 切换语言后立即生效、重启后保持（写入 `settings.yaml`）。

---

## 7. 已知取舍

- **不引入 ICU**：只有 4 处复数，`one/other` 足够；俄语等需要 `few/many` 时再加键，不换框架。
- **不做 RTL**：布局假设左对齐、光标在左，支持阿拉伯/希伯来需要重做 `ui::text` 与 200+ 处拼接。
- **日志不翻**：`tracing` 与 `doctor` 的技术细节保持英文。
- **`settings.yaml` 的键与枚举永不本地化**：这正是 H3 的意义。
