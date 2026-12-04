# mihomo-tui 项目分析报告

> 范围：`D:\Program\aaa\mihomo-tui`（crate `mihomo-tui` v0.1.0，Rust edition 2024，ratatui 0.30）
> 方法：全量阅读 `src/` 49 个模块 + `tests/` 3 个集成测试文件；与工作区内 `clashtui-review`（JohanChane/clashtui v0.3.2）、`clash-verge-rev`（v2.6.0）做横向对照。未编译、未运行，结论均来自源码。
> 视角：代码结构与架构 · 业务逻辑与内核生命周期 · TUI 界面与交互设计。

---

## 0. 结论摘要

`mihomo-tui` 是一个完成度相当高的现代 Rust 终端应用，明显超出"个人练手 TUI"的水准：

- **架构层面**是教科书式的 MVU（Model–View–Update）单向数据流：UI 线程不做任何 I/O，后台 `Controller` 承担全部副作用，二者仅通过两条 `mpsc` 通道通信。这一点直接超越了 `clashtui`（后台轮询散落在各 Tab 里）。
- **业务层面**吸收了 `clash-verge-rev` 桌面端沉淀下来的关键机制：配置"只接管控制面、保留订阅数据面"的覆写策略、TUN 开启时 DNS 兜底注入、`pid + 进程创建时间` 防复用的内核领养（adopt）、GeoData 镜像预下载、系统代理守护。
- **UI 层面**遵守终端设计的三条硬约束：单层边框、语义色 token、`NO_COLOR` 下用游标符号 + 粗体而非反色承载焦点；60×16 极限尺寸有真实的降级路径而非"摆烂页"。
- **测试层面**是罕见的完整金字塔：状态机单测 → 多尺寸/多状态帧断言 → 真实 ANSI 转义流校验 → 带本地 Mock Server 的真内核 E2E。

需要修的问题集中在三类：**渲染函数反向写回状态**（架构纯度）、**Tokio 异步任务内的同步 sleep 阻塞**（稳定性）、以及若干**跨会话的状态机盲区**（停止内核后系统代理仍在、改端口后热重载导致配置与运行态分裂）。UI 侧最值得立刻修的是 Settings 页 `Esc` 违反退出阶梯，以及单色模式下设置卡片焦点不可见。

| 维度 | 评分 | 一句话判据 |
|---|---|---|
| 架构分层 | ★★★★★ | 唯一的破例是 `ui::draw(&mut App)` 回写布局度量 |
| 业务正确性 | ★★★★☆ | 内核与系统代理的跨会话生命周期存在断网风险 |
| 终端 UI 设计 | ★★★★★ | 焦点线索、色彩语义、CJK 宽度处理均符合规范 |
| 可访问性 | ★★★★☆ | `NO_COLOR`/`--ascii` 覆盖完整，仅设置页焦点缺非色彩线索 |
| 测试充分性 | ★★★★★ | 帧断言 + ANSI 断言 + 真内核 E2E，三层齐备 |
| 可维护性 | ★★★★☆ | 注释质量高，但存在死代码与注释失真 |

---

## 1. 项目概览

### 1.1 定位

一个面向 **mihomo（Clash.Meta）内核**的类 Clash 终端客户端：订阅管理、内核启停、节点选择与测速、连接查看、系统代理与 TUN 开关。与 `clashtui` 最大的路线差异是——它**自己托管内核进程**，而不是依赖 systemd/nssm 之类的服务管理器，因此必须自己解决"内核比 TUI 活得久"这一整类问题。

### 1.2 规模

- 单 crate，`lib.rs` 声明 25 个公开模块（`mihomo-tui/src/lib.rs`）。
- 两个 bin：`mihomo-tui`（控制台）与 `mihomo-tui-daemon`（`windows_subsystem = "windows"` 的无窗口同构二进制）。
- 依赖极克制：`ratatui`、`tokio`、`reqwest`(rustls)、`serde`/`serde_yaml_ng`、`tracing`、`clap`；Windows 侧仅 `windows-sys` + `winreg`。**没有** async-trait、没有动态插件、没有自建 HTTP server。

### 1.3 数据布局（`mihomo-tui/src/paths.rs`）

```
<root>/
  settings.yaml         用户设置（端口、secret、core 路径、TUN/DNS/代理细节）
  profiles.yaml         订阅索引（name/url/traffic/updated_at/interval_hours）
  profiles/<uid>.yaml   每个订阅的原始 YAML
  runtime/config.yaml   由订阅 + 设置生成、交给内核的配置
  runtime/core.json     内核归属记录（pid + started_at + config_sha）
  runtime/              内核工作目录（-d）：cache.db、geoip.metadb …
  logs/app.log          应用日志
  logs/core.log         内核 stdout/stderr（detached 后唯一的输出通道）
```

单根目录设计便于"备份 / 检视 / 整体删除"，是相对 `clashtui` 分散到 `~/.config` 与 `data/` 的明显改进。

---

## 2. 代码结构分析

### 2.1 分层

```
┌─────────────────────────────────────────────────────────────────────┐
│ 表现层   main.rs / bin/mihomo-tui-daemon.rs                         │
│          cli.rs（clap + 启动顺序）                                  │
├─────────────────────────────────────────────────────────────────────┤
│ 状态机   app.rs（App::update: Event → Vec<Command>）                │
│          input.rs（TextInput，按 char 索引，CJK 安全）              │
│ 渲染     ui/（mod, home, proxies, profiles, connections, logs,      │
│          settings, overlay, toast, search, hints, footer, text,     │
│          theme）——纯函数式绘制                                      │
│ 事件循环 tui.rs（ticker + 键盘读取线程 + Terminal 生命周期）        │
├─────────────────────────────────────────────────────────────────────┤
│ 协议     protocol.rs（Command / Event / Tab / CoreStatus / Toast）  │
├─────────────────────────────────────────────────────────────────────┤
│ 业务编排 controller.rs（唯一持有副作用的状态机外壳）                │
│          runtime_config.rs · subscription.rs · geodata.rs          │
│          ipinfo.rs · doctor.rs · daemon.rs · core_log.rs           │
├─────────────────────────────────────────────────────────────────────┤
│ 领域模型 model.rs（Proxy/Catalog/Connection/LogLine/Traffic/Mode）  │
│          profile.rs（ProfileStore）· settings.rs（Settings + 字段元数据）│
├─────────────────────────────────────────────────────────────────────┤
│ 基础设施 api.rs · core_process.rs · ownership.rs · system_proxy.rs  │
│          autostart.rs · privilege.rs · ports.rs · paths.rs         │
│          logging.rs · win_job.rs                                   │
└─────────────────────────────────────────────────────────────────────┘
```

**依赖方向是严格单向的**：`ui` 只读 `App`；`App` 只产出 `Command`；`Controller` 吃 `Command` 吐 `Event`；基础设施层不知道上层存在。除一处例外（见 2.3 #1），没有回边。

### 2.2 结构优点

1. **I/O 与渲染彻底解耦**。`ui/` 中除 `std::env::var_os("MIHOMO_TUI_NO_DIM")` 之外没有任何系统调用；`app.rs` 中除 `Instant::now()` 之外没有取时间/取文件。这意味着整个交互逻辑可以用合成事件流驱动测试——`tests/frames.rs` 正是这么做的。
2. **平台差异被局部化**。所有 `#[cfg(windows)]` / `#[cfg(unix)]` 都收敛在 `imp` 子模块或单函数里（`ownership.rs`、`system_proxy.rs`、`autostart.rs`、`privilege.rs`、`core_process.rs`），上层无感。
3. **"面板即数据"的扩展方式**。`settings.rs` 把二级弹窗描述成 `static PanelRow` 数组（`DNS_PANEL`、`TUN_PANEL`、`PROXY_PANEL`、`PORTS_PANEL`），每行是 `get/set` 函数指针。加一个开关 = 在静态数组里加一条，绘制、编辑、校验、持久化全部自动跟随（`mihomo-tui/src/settings.rs`）。这是本项目最有借鉴价值的模式。
4. **`Tab` 是唯一真源**。`protocol::Tab::ALL` 驱动顶栏渲染、`1..6` 快捷键、循环切换、帮助分节、以及 `start_tab` 设置项解析，不存在第二份表。`ui/hints.rs` 的 `HELP` 与 footer 也共用一张表，保证"`?` 帮助里写的键一定出现在页脚"。
5. **原子写 + 重试**。`paths::write_atomic` 先写临时文件再 rename，并针对 Windows"目标被占用时 rename 失败"做了 10 次/20ms 退避（`mihomo-tui/src/paths.rs`）。所有持久化（settings / profiles / runtime config / core.json）都走这一条路径。

### 2.3 结构问题清单

| # | 问题 | 位置 | 影响 | 建议 |
|---|---|---|---|---|
| 1 | **渲染反向写回 `App`**：`ui::draw(frame, app: &mut App)` 在绘制过程中修改 `logs.screen_width/screen_height`、`logs.viewport_height`、`home_scroll`、`settings_tab.scroll`、`proxies.wide` | `mihomo-tui/src/ui/mod.rs`、`ui/logs.rs`、`ui/home.rs`、`ui/settings.rs`、`ui/proxies.rs` | 按键语义依赖"上一帧渲染的尺寸"。若某帧未渲染就直接处理按键（例如刚打开的 `Info` 弹窗翻页、或单测中未先 draw），`info_scroll_metrics` 会拿默认 80×24 算页高，导致 PgDn 步长错误 | 让 `tui.rs` 把终端尺寸作为 `Event::Resize(w,h)` 注入 `update`，`App` 自己持有 `viewport`；`draw` 改签名接收 `&App`，`ListState`/`TableState` 用 `Cell` 或拆到独立 `ViewState` |
| 2 | **全局静态可变状态**：`static EXTRA_BYPASS: OnceLock<RwLock<Vec<String>>>`，`enable()` 前必须先调 `set_extra_bypass()` | `mihomo-tui/src/system_proxy.rs:68-83`，调用点 `controller.rs:368`、`controller.rs:1250` | 隐式耦合：遗漏一次调用，绕过列表就静默丢失；并行测试互相污染 | 改为显式参数 `enable(host, port, bypass: &[String], paths)` |
| 3 | **死代码 / 注释失真** | ① `Settings::fields()`、`SettingCard::neighbour()/vertical()` 无调用者（`mihomo-tui/src/settings.rs`）② `Overlay::ModePicker` 有绘制、有按键、有单测，但**生产代码里没有任何入口能打开它**（`app.rs:323`、`overlay.rs:23`、`ui/hints.rs:364` 仅测试构造）③ `ProfileKind::Local` 定义了但从未被构造（`profile.rs:16-20`） | `ui/settings.rs` 头注释与 `settings.rs:831` 仍写着"所有开关/选项都在二级弹窗里改，卡片上永不便捷"，而实际代码（`app.rs:1689-1698`）对 `Toggle` 是原地翻转、对 `Choice` 是原地展开下拉 | 删除未用 API；`ModePicker` 要么绑一个键（如 `M`）要么移除；把 Settings 注释改成"开关与选项原地调整，分组设置进弹窗" |
| 4 | **跨平台一致性缺口**：`tui.rs` 只在 Windows 切 UTF-8 代码页；Unix 侧未处理 `SIGTERM`/`SIGHUP` | `mihomo-tui/src/tui.rs` | 收到 `SIGTERM` 时进程直接死，`ratatui::restore()` 不执行 → 终端停在 alternate screen + raw mode | 在 `event_loop` 的 `select!` 中加信号分支，转为 `Command::Quit` 走统一清理 |
| 5 | **构建产物入库** | 仓库内可见 `mihomo-tui/target/`（15780 个文件）、`dist/`、`.dev/core/mihomo.exe` 等二进制 | 仓库体积、搜索污染 | 确认 `.gitignore` 覆盖 `target/`、`dist/`、`*.exe` |

---

## 3. 业务逻辑分析

### 3.1 主流程

```
订阅 URL ──fetch──> Fetch{body, traffic, home, interval_hours, suggested_name}
                        │ validate_body（拒 HTML / 拒 base64 节点列表 / 拒非 Clash YAML）
                        ▼
              profiles/<uid>.yaml + profiles.yaml（索引）
                        │ 选中 uid
                        ▼
        runtime_config::build(profile_yaml, settings, name)
                        │ 只覆写控制面：mixed-port / external-controller / secret /
                        │ mode / log-level / allow-lan / ipv6 / 端口 / TUN / DNS
                        │ 其余（proxies、proxy-groups、rules、自定义键）逐字保留
                        ▼
              runtime/config.yaml
                        │
        ┌───────────────┴────────────────┐
        │ 首启：geodata 预检缺失库        │ 运行中：PUT /configs?force=true 热重载
        ▼                                ▼
   CoreProcess::spawn(-d runtime)     api.reload(path)
   脱离控制台、日志进 logs/core.log
        │ wait_ready（12s 内 /version 可达）
        ▼
   CoreLock{pid, started_at, api, secret, config_sha} → runtime/core.json
```

**内核领养**：下次启动读 `core.json`，用 `process_start_time(pid)` 与记录值比对（`ownership.rs:113`，容差 ±2s），一致才算"还是那个进程"；接着 `api.probe()` 成功就直接 attach，并回填 `core_log::tail` 的最近 96 KB 日志（`core_log.rs:20`）。`config_sha` 不一致则 UI 显示 `runtime_stale`，提示按 `S` 重启。

**daemon 模式**：`mihomo-tui daemon` 是前台进程，把监督权交给 systemd / launchd / Task Scheduler，自己只做"生成配置 → 起内核 → 等就绪 → 写锁 → 轮询"。退出码分三档：`0` 正常、`1` 内核自己挂了、`78`（`EX_CONFIG`）配置不可用——配合 systemd 的 `RestartPreventExitStatus=78` 避免无意义重启风暴（`daemon.rs`）。Windows 下额外用 Job Object 的 `KILL_ON_JOB_CLOSE` 兜住"Task Scheduler 用 `TerminateProcess` 结束任务但不管子进程"的坑（`win_job.rs`）。这是全项目最见功力的一段设计。

### 3.2 业务亮点

1. **配置覆写策略正确**。`runtime_config.rs:15-57` 只写控制面键，其余原样保留——包括本程序不认识的键（有单测 `profile_data_survives` 断言 `custom-key.nested` 存活）。对比 `clashtui` 的"整体重建 ClashConfig"，这种做法不会破坏订阅作者的 TUN/DNS/sniffer 配置。
2. **TUN 断网兜底**。开 TUN 会劫持 `any:53`，若订阅里 `dns.enable: false`，整机立刻失去解析。`apply_dns`（`runtime_config.rs:257-272`）在"无 override + 无启用 DNS + TUN 开启"三者同时成立时注入一份可用 DNS，并有单测覆盖。
3. **端口预检**。`ports::is_free` 用真实 bind 探测，把内核那种 `listen tcp 127.0.0.1:7890: bind: address already in use` 的晦涩退出，前置成"mixed port 被占用，去设置里改"（`controller.rs:572-591`）。
4. **GeoData 预下载**。`geodata::analyze` 递归扫描 YAML（含 `sub-rules`、逻辑规则），识别 `GEOIP,`/`GEOSITE,`/`IP-ASN,` 前缀，只在缺失时按 jsDelivr → gcore → cdn → GitHub 顺序下载，并做 `<64KB 视为错误页` 的尺寸校验（`geodata.rs`）。这解决了"墙内起内核卡在 GitHub 下载 MMDB"的经典失败。
5. **`probe` 语义区分**。`Api::probe` 只有 `/version` 返回 2xx 才算活；单独提供 `rejected_secret()` 识别 401，从而把"端口上蹲着别的程序"与"内核起来了但 secret 不匹配"区分成两条不同提示（`api.rs:294-313`、`controller.rs:234-248`）。这在竞品里普遍是混在一起报"连接失败"。
6. **日志跟随的健壮性**。`core_log::tail` 检测到文件长度变小即认为内核重启/日志轮转，重置 offset；对超长无换行行设 256 KB 上限；backfill 时丢弃首个残行（`core_log.rs`）。
7. **系统代理守护**。`guard_system_proxy` 按 `guard_seconds`（下限 5s）轮询，发现被别的程序改掉就改回来，且只在本会话开启过时才动作，不会与用户手动关闭的意图打架（`controller.rs:356-382`）。

### 3.3 业务缺陷（按危害排序）

#### P0｜改端口后热重载，导致"配置与运行态分裂"

**证据链**：`save_settings` 在 `api_changed || core_changed` 时**只保存不应用**，仅提示"按 s 重启"（`controller.rs:1126-1149`）。但后续任何一次 `runtime_config::write` + `api.reload` 都会用**新的** `self.settings` 重新生成配置并热重载：

- `set_tun` → `rewrite_runtime_config()`（`controller.rs:1188`）
- `apply_profile` → `runtime_config::write` + `reload_core`（`controller.rs:779-801`）
- `regenerate_after_update`（`controller.rs:1516-1529`）

而 `PUT /configs` 热重载**不改变** mihomo 的 `external-controller` 绑定与已监听的 inbound。于是出现：磁盘上的 `config.yaml` 声称 `mixed-port: 7891 / secret: NEW`，运行中的内核仍监听 `7890` 并用 `OLD`；新打开的子进程/守护逻辑按 7891 去连，全盘失联。

**修复**：`core_changed && core.is_some()` 时置 `runtime_stale = true` 并推 UI，或直接弹确认框建议重启；同时在这些 `rewrite_runtime_config` 调用点前置检查 `runtime_stale`，拒绝在不一致状态下热重载。

#### P0｜停止内核后系统代理仍在，导致整机断网

**证据链**：`sysproxy_owned` 是纯内存标志（`controller.rs:110`），只在 `set_system_proxy(true)` 时置真（`controller.rs:1259`）。清理逻辑只挂在 `Controller::run` 的退出分支（`controller.rs:184`），且判定条件是 `!leave_core_running && sysproxy_owned`。

两个漏口：

1. **会话内**按 `s` 停止内核 → `stop_core()`（`controller.rs:705`）**完全没碰系统代理**。此刻系统代理仍指向 `127.0.0.1:7890`，而监听已消失 → 浏览器全部 `ERR_PROXY_CONNECTION_FAILED`。
2. **跨会话**：会话 A 开了系统代理并"保留内核退出"；会话 B 打开后 `sysproxy_owned == false`，此时按 `s` 停内核或退出停内核，代理均不会被清理，但内核被 B 停了 → 机器断网且无任何提示。

**修复**：不要靠内存标志。`stop_core` 前先 `system_proxy::query()`，若当前代理指向 `127.0.0.1:{mixed_port}`（或把 `sysproxy_owned` 持久化进 `core.json`），则自动 `disable()` 或至少弹警告。

#### P1｜`interval_hours` 只存不用：订阅不会自动更新

`subscription::parse_update_interval` 解析了 `profile-update-interval`，`ProfileStore` 也持久化了（`profile.rs:33`、`197`、`221`），但 `on_tick`（`controller.rs:1280-1326`）与 `daemon::supervise` 里**没有任何按周期触发的逻辑**。用户设了 24h 自动更新，实际永远不会发生（图标/字段却显示得好好的）。

**修复**：`on_tick` 每 N 个 tick 扫一遍 `updated_at + interval_hours*3600 < now` 的远程订阅，静默走 `update_profile`；daemon 侧同样加。

#### P1｜`ProfileKind::Local` 是空壳：无法导入本地 YAML

`profile.rs:16-20` 定义了 `Local` 变体，但全仓库没有任何构造点；`AddSubscription` 在 UI 层硬校验 `http://` / `https://`（`app.rs:2051`），`subscription::fetch` 也只接受这两种 scheme。结果是"我只想把现成的 `config.yaml` 加进来"这一最常见的迁移动作无法完成。

**修复**：`AddSubscription` 允许绝对文件路径（或 `file://`），命中已存在文件时走 `create_local`（复制进 `profiles/<uid>.yaml`，`kind: Local`，`url: None`），`host()` 显示为本地路径的父目录。

#### P2｜提示文案里的 Tab 编号全部过期（硬编码）

Tab 顺序是 Home(1) / Proxies(2) / Profiles(3) / Connections(4) / Logs(5) / Settings(6)，但控制器里写的是旧布局：

| 位置 | 现文案 | 实际应为 |
|---|---|---|
| `controller.rs:567` | `select a subscription first (1, then Enter)` | Profiles = **3** |
| `controller.rs:577` | `change mixed port in Settings (5)` | Settings = **6** |
| `controller.rs:580` | `press 5 to change it` | **6** |
| `controller.rs:587` | `change api address in Settings (5)` | **6** |
| `controller.rs:625` | `press 5 and set core path` | **6** |
| `controller.rs:1300-1302` | `press 4 to read its log` | Logs = **5** |

新手照着提示按键会跳到完全无关的页面，是很伤体验的一类小 bug。

**修复**：统一用 `Tab::X.index() + 1` 格式化，或在 `protocol.rs` 加 `Tab::jump_key()`。

#### P2｜`ExportDiagnostics` 实现了但没有入口

`Command::ExportDiagnostics` 存在（`protocol.rs:111`）、`Controller::export_diagnostics` 完整实现（`controller.rs:320-350`），但 `app.rs` 里从未构造这个命令，`SettingCard::Advanced` 里也没有对应行。功能等于隐藏。

**修复**：在 `Advanced` 卡片加一个 `SettingField::ExportDiagnostics`（`FieldKind::Action`），`on_settings_field_action` 里返回该命令。

#### P2｜`MIHOMO_TUI_TRACE_HTTP` 会腐蚀画面

`api.rs:63-65`：`if var_os("MIHOMO_TUI_TRACE_HTTP").is_some() { eprintln!("{method} {url}") }`。TUI 占用 alternate screen 时往 stderr 写会直接打乱光标与字符定位。

**修复**：改成 `tracing::debug!`，走 `logs/app.log`。

#### P3｜订阅下载无重试/退避

`subscription::fetch` 单次请求、超时 60s，失败即报错（`subscription.rs:26-100`）。`clashtui` 同样没有（见 `clashtui-report.md`），但既然本项目已为 geo 数据做了多镜像回退，订阅侧对 5xx/超时做一次 1s/3s 退避重试是低成本高收益的。

#### P3｜IPv6 与 `allow-lan` 的边界

`runtime_config` 对 `ipv6` 采用"无条件覆盖"（`runtime_config.rs:45`），注释说明这是刻意为之。但设置页默认 `ipv6: false`，意味着**用户订阅里开着的 IPv6 会被静默关掉**。这在纯 v6 环境或需要 v6 出口时会莫名其妙。建议默认值改为"跟随订阅"（`Option<bool>`，`None` 时不写该键）。

---

## 4. UI / 交互设计分析

### 4.1 视觉降噪审计（Clutter Audit）

按"边框嵌套深度 / 同义信号数量 / 每行标记 / 装饰占比"四项计数：

| 指标 | 实测 | 判定 |
|---|---|---|
| 边框嵌套深度 | 1（终端边缘 → 卡片边框 → 内容），面板间用 1 列空白分隔 | ✅ 合规 |
| 同一状态的多重编码 | 核心状态 `CORE RUN/EXT/START/OFF/ERROR` 是**文字** + 颜色，共 2 重（文字为冗余保险，符合 `NO_COLOR` 要求） | ✅ 合规 |
| 每行都出现的标记 | 无。节点列表只在 `current` 行画 `●`，只在 pending 行画 spinner，其余留空（`ui/proxies.rs:392-400`）；profiles 表只在激活行画 `●`（`ui/profiles.rs:152-165`） | ✅ 合规 |
| 装饰占比 | 表格/列表均为满宽数据，无竖线分隔符、无空列 | ✅ 合规 |

关键设计决策值得点名肯定：**选中行不使用 `Modifier::REVERSED`**（`ui/theme.rs:118-120`）。反色长条会覆盖该行所有前景语义色——节点延迟的红/黄/绿、规则的灰——而延迟正是这个界面的核心信息。改用 `› ` 游标 + `BOLD` 后，语义色全部保留，且单色终端下 `›` 仍然可辨。`tests/ansi_style.rs` 断言"任何 Tab 都不得输出 `SGR 7`"，把这个决策固化成回归测试。

同样值得肯定的是**拒绝 `DarkGray + DIM` 叠加**（`ui/theme.rs:79-85`）：彩色模式只用 `Color::DarkGray`，单色模式才用 `Modifier::DIM`。很多 TUI 两者一起上，结果暗色主题下 `SGR 2` 叠深灰等于隐形文字。`ansi_style.rs` 里对 `SGR 2` 的全局断言正是为这个类 bug 设的哨。

### 4.2 响应式与极限尺寸（60×16）

**断点阶梯**：

| 组件 | 断点 | 窄侧降级策略 |
|---|---|---|
| 顶栏 Tab | 动态 | 计算包含当前项的"最多完整标签"窗口，两侧 `<` / `>` 提示；**永不截断单个标签**（`ui/mod.rs:162-186`，有 60..120 全宽度单测） |
| Home | 96 列 | ≥96：左侧控制卡片流 + 右侧固定流量卡；<96：单列滚动流，且保证首屏可见 `status/mode/system/tun/action` 五项控制（`ui/home.rs:28`） |
| Proxies | 92 列 | ≥92：Groups + Nodes 双栏；<92：单栏 drill-down，`Enter` 进入、`‹ groups` 面包屑、`Esc`/`h`/`Tab` 返回（`ui/proxies.rs:19`） |
| Profiles 表 | 96 / 76 | Wide(HOST/UPDATED/TRAFFIC/EXPIRES) → Medium(去 HOST) → Narrow(去 EXPIRES) |
| Connections 表 | 110 / 84 | Wide(+UP) → Medium(去 UP) → Narrow(仅 HOST/DOWN/AGE) |
| 搜索行 | 按需 | 空闲时**完全不占行**，只在按键或查非空时插入 1 行（`ui/search.rs:39`） |
| 低于 60×16 | — | 诚实的全屏提示页：`Terminal too small / needs 60×16 / resize or press q` |

**60 列下的 Proxies（单栏 drill-down）**：

```
┌ proxies ─────────────────────────────────────────┐
│‹ groups 节点选择 · select · 12 nodes             │
│● 香港 01 · 专线 IPLC 极速   Vmess      38 ms     │
│  日本 02                    Trojan    512 ms     │
│› 新加坡 03                  Hysteria2 120 ms     │
│  DIRECT                    Direct       -        │
│                                                  │
└──────────────────────────────────────────────────┘
 / filter   Enter select   t test   T test group   ? help  q quit
```

**120 列下的 Proxies（双栏）**：

```
┌ groups ─────────────┐ ┌ nodes ─────────────────────────────────────┐
│› 节点选择   select   │ │ 节点选择 · select · 12 nodes               │
│  自动选择   url-test │ │● 香港 01 · 专线 IPLC 极速  Vmess     38 ms │
│  故障转移   fallback │ │  日本 02                   Trojan   512 ms │
│  GLOBAL     select   │ │› 新加坡 03                 Hysteria2 120 ms│
└─────────────────────┘ └────────────────────────────────────────────┘
```

这套降级是真正"有内容"的降级：窄屏不是简单裁掉右栏，而是把双栏变成同一信息的两级 drill-down，并且面包屑与返回键明确。

### 4.3 CJK 与宽字符

全链路按**终端单元格宽度**而非字节/码点计算：

- `ui/text.rs` 的 `width/truncate/ellipsize/ellipsize_left/pad` 全部基于 `CellWidth`，`truncate` 明确"不切开双宽字符"。
- `input.rs` 的 `TextInput` 用 **char 索引**作光标（`input.rs:12`），`cursor_byte()` 保证落在字符边界；有 `cjk_editing_uses_chars_not_bytes` 单测。
- `ui/search.rs:120` 与 `ui/overlay.rs:244` 各自实现了"围绕真实光标的单行视口滑动"，两端都留截断标记（Unicode `…` / ASCII `<` `>`），并有 60 列 + CJK 混合的游标位置单测。
- `ui::screen_lines` 处理宽字符的续单元格，避免断言里把 CJK 重复拼接。

这是本项目在中文环境下最容易出问题、也最容易做砸的地方，做对了。

### 4.4 无障碍与可配置性

| 能力 | 实现 | 评价 |
|---|---|---|
| `NO_COLOR` | `ui/theme::color_enabled()` 同时尊重 `NO_COLOR` 与 `TERM=dumb`，`--no-color` 可强制 | ✅ |
| ASCII 回退 | `--ascii` 切换边框集（`theme::ASCII_BORDER`）、光标（`›`→`>`）、当前标记（`●`→`*`）、spinner（盲文→`\|/-\`）、图表（`#`） | ✅ 完整 |
| 减动效 | `MIHOMO_TUI_REDUCE_MOTION` 存在时 toast 直接落到 `Motion::SETTLED` | ✅ 少见但正确 |
| 非 TTY | `tui::run` 首行检查 `stdout().is_terminal()`，非 TTY 直接报错并建议 `doctor` | ✅ |
| 非交互健康检查 | `mihomo-tui doctor` 输出结构化文本 + 退出码 | ✅ |
| 焦点线索（单色） | Proxies/Connections/Logs 用 `›`；Settings 卡片改为"标题字重 + 边框色"双线索 | ✅ 已修（见修复计划 A6） |

> **修复进度**：本节 4.5 的 U1–U2 与第 6 章路线图的前三批共 14 项已在 [mihomo-tui-fix-plan.md](<mihomo-tui-fix-plan.md>) 中落地并验证（A 批 7 项、B 批 4 项、C 批 3 项）；本文保留修复前的原始观察，作为改动的依据。

### 4.5 UI 缺陷

#### U1｜Settings 页 `Esc` 违反退出阶梯

其他 5 个 Tab 的根视图下 `Esc` 只做"清过滤/返回上层"，不做任何退出动作——完全符合 TUI 惯例。唯独 Settings 根视图：

```rust
// mihomo-tui/src/app.rs:1626
KeyCode::Esc => self.request_quit(),
```

后果：用户在二级弹窗/下拉列表里连按两下 `Esc`（第一下关弹窗，第二下落到根视图），就会弹出一个**完全没预期的"Quit?"确认框**，再顺手一个 `Enter` 就把会话关了。这是一条能凭空丢失会话的路径。

**修复**：删除该绑定。`Esc` 在 Settings 根视图应无操作；退出只走 `q` / `Ctrl+C`。

#### U2｜单色模式下 Settings 卡片焦点不可见

```rust
// mihomo-tui/src/ui/settings.rs:192-198
// Selection is the border colour and nothing else.
let border = if selected { theme.border_active() } else { theme.border() };
```

`NO_COLOR` / `--no-color` 下，`border_active()` 与 `border()` 都退化为 `Style::new()`，四张卡片（System / Kernel / App / Advanced）的边框与标题**完全一致**。用户只能靠卡片内部某一行前的 `›` 猜当前卡片，且当两张卡片都在视口内、同一行号上时几乎无法区分。

**修复**：加一条非色彩线索——聚焦卡片标题显示为 `▸ System` 或 `[ System ]`，或把非聚焦卡片的**标题**降为 `theme.dim()`（当前所有卡片标题一律 `accent_bold`）。

#### U3｜无条件以 1Hz 重绘

`Controller::on_tick` 每秒发 `Event::Traffic`，Connections 页额外发 `Event::Connections`。`tui.rs` 收到任何事件就 `dirty = true`，于是即便用户停在 Settings/Profiles 且无任何动画，也是**每秒整屏重绘一次**。在 SSH、tmux、电池场景下这是可感知的浪费。

**修复**：`Event` 携带"是否需要重绘"的语义（或对 `Traffic` 只在 `tab == Home || tab == Connections` 时标记 dirty）；另外在 `events.recv()` 之后先 `while let Ok(ev) = events.try_recv()` 批量排空再绘制一帧，避免突发事件连续重绘。

#### U4｜节点列表缺少排序与"定位当前节点"

商业订阅单个策略组动辄 100+ 节点，目前只能按订阅原始顺序浏览，且进入组时游标停在 0（或上次位置）。缺少两个高频动作：

- `o` 切换排序：原始顺序 / 延迟升序（未测速与超时置底）/ 名称；
- `.` 或 `Space` 一键跳到 `group.now` 所在行。

#### U5｜未启用括号粘贴

添加订阅时要粘贴长 URL。当前未 `EnableBracketedPaste`，粘贴 N 个字符会触发 N 次 `KeyEvent`、N 次通道消息、N 帧重绘。启用后处理 `CrosstermEvent::Paste(String)` 可一次插入一次重绘；注意在退出与 panic hook 中对称 `DisableBracketedPaste`（`ratatui::restore()` 不会帮你关）。

#### U6｜M 键约定的轻微冲突

`m` 直接循环 rule→global→direct（`app.rs:915`），而 Home 卡片同时宣传 `(m)`。循环式切换在 3 态时可用，但用户无法直接"选择"某一模式；`Overlay::ModePicker` 已经写好却无入口。建议把 `M` 绑到 picker，或允许 `1/2/3` 在 picker 内直选。

---

## 5. 测试体系

| 层 | 文件 | 覆盖内容 | 评价 |
|---|---|---|---|
| 单元 | 各模块 `#[cfg(test)]` | `model` 的 `/proxies` 解析（含 provider、GLOBAL 置底、空组报错）、`runtime_config` 的 18 条覆写/保留断言、`subscription` 的 header 解析（含 CDN 前缀后缀匹配）、`ownership` 的 pid 复用防护、`logging` 的 civil-from-days、`search::window` 的滑动视口 | 密度高且都在断言"真实行为"而非实现细节 |
| 帧快照 | `tests/frames.rs`（948 行） | 6 个 Tab × 多宽度 × 多状态（空/加载/错误/停内核/外部内核），断言"每行宽度 ≤ 终端宽度"、边框存在、关键文本存在 | 选择断言可见内容而非字节快照，抗重构且仍能抓住溢出 |
| ANSI 流 | `tests/ansi_style.rs` | 真实 Crossterm backend 输出字节流：禁止 `SGR 2`、禁止 `SGR 7`、彩色必须有 accent+grey、单色必须无任何 `38;`/`48;`、toast 不得自绘背景 | 这是"buffer 里看着对、真终端里看不见"这类 bug 的唯一有效防线 |
| E2E | `tests/core_e2e.rs` | 需 `MIHOMO_TUI_CORE` 才跑；自带 tokio TCP Mock Server 提供 `/generate_204` 与带 `subscription-userinfo`/`content-disposition` 的 `/sub`；驱动 Controller 完成"起内核 → 选节点 → 测延迟 → 切模式 → 加订阅 → 应用 → 停内核" | 设计克制：无内核时优雅 skip，不污染 CI |

**缺口**：

1. 无 PTY 级测试——真实终端下的 raw mode 进出、alternate screen 恢复、`Ctrl+C`/信号路径、resize 行为均未被覆盖。这是最高价值的下一个测试层（可用 `portable-pty` 或 `expectrl` 起 1-2 个流程即可）。
2. `ui/settings.rs` 的 `follow()` 滚动跟随有单测，但"卡片切换 + 高窗口 + 选择列表弹出"的组合场景未测。
3. `system_proxy` 的 Linux 两层（desktop + environment.d）只在 `rewrite_block` 层有纯函数测试，`gsettings`/`kwriteconfig` 调用路径无 mock。
4. 无 property test（如"任意宽度 40..=200 × 任意 Tab，`screen_lines` 每行宽度恒 ≤ 宽度"这类不变量，用 proptest 会很划算——目前靠手写 `for width in [...]` 枚举）。

---

## 6. 改进路线图

### 第一批：立刻可做（每个改动 < 30 行，风险极低）

| 编号 | 动作 | 文件 |
|---|---|---|
| 1 | 修正 6 处硬编码 Tab 编号，改用 `Tab::index() + 1` | `mihomo-tui/src/controller.rs` |
| 2 | 删除 Settings 根视图的 `Esc => request_quit()` | `mihomo-tui/src/app.rs:1626` |
| 3 | `MIHOMO_TUI_TRACE_HTTP` 从 `eprintln!` 改为 `tracing::debug!` | `mihomo-tui/src/api.rs:64` |
| 4 | `Advanced` 卡片暴露 `ExportDiagnostics` | `mihomo-tui/src/settings.rs` + `app.rs` |
| 5 | 删除 `Settings::fields()`、`neighbour/vertical`、`ProfileKind::Local` 或补齐其功能 | `settings.rs`、`profile.rs` |
| 6 | Settings 单色焦点：非聚焦卡片标题降为 `dim()` | `mihomo-tui/src/ui/settings.rs` |

### 第二批：稳定性（需要一点设计与测试）

| 编号 | 动作 | 说明 |
|---|---|---|
| 7 | `stop_core` 联动系统代理 | 停止前查询；若指向本机 `mixed_port` 则自动 disable，或至少弹强警告 |
| 8 | `sysproxy_owned` 持久化 | 写进 `core.json`，解决跨会话断网 |
| 9 | `core_changed` 后置 `runtime_stale` 并阻止不一致热重载 | 在 `apply_profile`/`set_tun`/`regenerate_after_update` 前置检查 |
| 10 | `ports::wait_free`、`ownership::wait_gone` 改异步 | 现为 `std::thread::sleep`，在 Controller 任务内阻塞 4s/6s，卡住整个 `select!` |
| 11 | `Event::Resize` 注入尺寸，`draw` 收敛为 `&App` | 顺带修掉 `Info` 弹窗在未渲染时的翻页错误 |
| 12 | Unix `SIGTERM`/`SIGHUP` 走统一清理 | 避免终端留在 raw mode |

### 第三批：体验与功能

| 编号 | 动作 |
|---|---|
| 13 | 节点列表排序（`o`）+ 定位当前节点（`.`） |
| 14 | 启用 bracketed paste，处理 `CrosstermEvent::Paste` |
| 15 | `interval_hours` 驱动的订阅自动更新（TUI tick + daemon 各一处） |
| 16 | 本地 YAML 导入（`ProfileKind::Local` 落地） |
| 17 | `M` 打开 `ModePicker`，保留 `m` 循环 |
| 18 | `ipv6` 改 `Option<bool>`，默认"跟随订阅" |
| 19 | `Event::Traffic` 按当前 Tab 决定是否重绘；事件批量排空后单次绘制 |
| 20 | 补 1-2 条 PTY E2E（生命周期 + 真实按键 + resize） |

---

## 7. 与同类项目的对照结论

| 能力 | clashtui v0.3.2 | clash-verge-rev v2.6.0 | **mihomo-tui** |
|---|---|---|---|
| 内核托管 | ❌ 交给服务管理器，不 spawn | ✅ sidecar + 服务双模 | ✅ detached spawn，自建 Job Object 兜底 |
| 跨会话领养 | ❌ 无 pid 记录 | ✅ 有 | ✅ pid + **进程创建时间** 防复用 |
| 配置生成 | 原始 YAML + 顶层覆盖 | 强 runtime 覆写链 | 只覆写控制面，其余逐字保留 |
| TUN DNS 兜底 | ❌ | ✅ | ✅ |
| GeoData 预取 | ❌ | ✅ | ✅ 多镜像 + 尺寸校验 |
| 系统代理 | 只 Windows | 多平台 + 守护 | 多平台 + 守护 + 层标签（desktop/session） |
| 订阅元数据持久化 | ❌ 只在内存 | ✅ | ✅ 落盘 |
| 订阅自动更新 | ❌ | ✅ | ❌ 解析了但未启用（P1） |
| 状态机可测性 | 低（轮询散落） | 中 | **高**（Event→Command 纯函数） |
| 终端可访问性 | 中 | N/A（GUI） | **高**（NO_COLOR/ASCII/减动效/非 TTY 检测） |

结论：**在"终端里的 mihomo 客户端"这一细分里，mihomo-tui 的架构与终端工程质量是领先的**；剩下的差距几乎全部集中在"长期运行的可靠性细节"（跨会话状态、自动更新、并发阻塞）这一类只有真实使用几周才会暴露的地方。

---

## 附录：关键证据索引

| 主题 | 位置 |
|---|---|
| 模块分层说明 | `mihomo-tui/src/lib.rs` |
| Command / Event 定义 | `mihomo-tui/src/protocol.rs` |
| 状态机主入口 `App::update` | `mihomo-tui/src/app.rs:623` |
| 按键分发与退出确认 | `mihomo-tui/src/app.rs:875`、`app.rs:968` |
| Settings 根视图 `Esc` 绑定 | `mihomo-tui/src/app.rs:1626` |
| 事件循环与 ticker | `mihomo-tui/src/tui.rs:47-115` |
| Controller 生命周期与清理 | `mihomo-tui/src/controller.rs:154-194` |
| 启动/端口预检 | `mihomo-tui/src/controller.rs:557-702` |
| 停止内核（未联动系统代理） | `mihomo-tui/src/controller.rs:705-758` |
| 设置保存与 `core_changed` 提示 | `mihomo-tui/src/controller.rs:1112-1150` |
| 系统代理守护 | `mihomo-tui/src/controller.rs:356-382` |
| 周期任务 | `mihomo-tui/src/controller.rs:1280-1342` |
| 硬编码 Tab 编号 | `mihomo-tui/src/controller.rs:567,577,580,587,625,1300-1302` |
| 运行时配置生成 | `mihomo-tui/src/runtime_config.rs:15-57`、`233-272` |
| 内核 detached spawn | `mihomo-tui/src/core_process.rs:66-183` |
| 归属记录与 pid 复用防护 | `mihomo-tui/src/ownership.rs:27-143` |
| 日志跟随 | `mihomo-tui/src/core_log.rs` |
| 原子写 | `mihomo-tui/src/paths.rs:195-219` |
| 语义色 token | `mihomo-tui/src/ui/theme.rs` |
| 顶栏自适应窗口 | `mihomo-tui/src/ui/mod.rs:142-277` |
| 降噪审计对象（节点行） | `mihomo-tui/src/ui/proxies.rs:391-447` |
| Settings 卡片绘制 | `mihomo-tui/src/ui/settings.rs:191-258` |
| ANSI 断言 | `mihomo-tui/tests/ansi_style.rs` |
| 帧断言 | `mihomo-tui/tests/frames.rs` |
| 真内核 E2E | `mihomo-tui/tests/core_e2e.rs` |
