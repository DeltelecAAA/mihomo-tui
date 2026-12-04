# mihomo-tui

一个跑在纯命令行里的 Clash 客户端：内核用 [mihomo](https://github.com/MetaCubeX/mihomo)（Clash.Meta），界面用 Rust 的 [ratatui](https://ratatui.rs)。

订阅管理、启停内核、TUN 与系统代理开关、选节点、测速、切模式、看连接和内核日志，全部在这一个界面里完成，不依赖浏览器、Electron 或系统服务。

> **只想用？** 到 [Releases](../../releases) 下载对应平台的压缩包，解压即用（详见「安装与快速开始」）。内核 mihomo 需要单独准备，程序会在缺内核时给出确切路径。

```text
 mihomo-tui  · running · mihomo v1.19.34 · api 127.0.0.1:9090 · mode rule · sys on · ↑ 48.0 KB/s  ↓ 4.3 MB/s
 1 Home  ·  2 Proxies  ·  3 Profiles  ·  4 Connections  ·  5 Logs  ·  6 Settings
┌ core ───────────────────────────────────────────────────┐ ┌ traffic ─────────────────────────────────────────────────┐
│status    running  mihomo v1.19.34                       │ │now       ↓ 4.3 MB/s   ↑ 48.0 KB/s                        │
│runtime   up 2h 3m · pid 4242 · 514 rules                │ │session   ↓ 9.0 GB · ↑ 240.0 MB · 3 conns · 33.0 MB mem   │
│(S) stop · (R) restart                                   │ │                                                          │
│                                                         │ │down      █▃▅▆▅▄▂▂▁▃▄▆▇▇▅▃▂▃▆▇▄▃▂▂▂                       │
│                                                         │ │up        ▂▃▂▃▆▂▁▂▁▂▅▃▃█▂▂▂▂▃█▂▂▂▁▁                       │
└─────────────────────────────────────────────────────────┘ └──────────────────────────────────────────────────────────┘

┌ network ────────────────────────────────────────────────┐ ┌ subscription ────────────────────────────────────────────┐
│(P) system proxy  on · 127.0.0.1:7890                    │ │profile   机场 A · 专业版 · updated 1h ago                │
│(T) tun mode      off · needs admin                      │ │quota     14.2 GB / 100.0 GB █░░░░░░░░░ 14%               │
│listen    mixed :7890 · api 127.0.0.1:9090 · lan off     │ │expires   2030-03-17 · 1209 days left   (U) update        │
```
- **不阻塞**：界面只负责画和按键，所有网络、磁盘、子进程都在另一个任务里；内核或订阅再慢也不会卡住终端。
- **单文件二进制**：`cargo build --release` 之后只有一个可执行文件，没有 WebView、没有托盘、没有服务。
- **配置归你**：订阅原样保存为 YAML，运行时配置写在 `runtime/config.yaml`，出问题可以直接看文件。
- **诚实降级**：终端太小、内核没装、API 密钥不对、订阅返回 HTML 或 base64，都有明确提示，而不是白屏。

---

## 一、先分析两个参考仓库

动手之前先把目录里两个仓库读了一遍（完整报告在 `../clashtui-report.md`、`../clash-verge-backend-report.md`），结论直接决定了本项目的设计：

| 关注点 | clashtui（参考） | clash-verge-rev（参考） | 本项目 |
| --- | --- | --- | --- |
| 形态 | Rust TUI，前台界面 + 系统服务（systemd/nssm/launchd） | Tauri 桌面应用 + React 前端 | Rust TUI，内核作为**子进程**由界面管理 |
| 内核启动 | TUI **不启动内核**，交给服务管理器；配置里写死 `external-controller` | sidecar 由 Tauri 启动，走 unix socket / 命名管道 | `mihomo -d <root>/runtime` 直接 spawn，stdout/stderr 收进日志页 |
| 订阅存储 | `clashtui.db` 只存 `dtype`，**没有** URL/更新时间/流量；流量只存在内存里 | `profiles.yaml` + `<uid>.yaml`，`PrfExtra{upload,download,total,expire}` 完整持久化 | `profiles.yaml` + `<uid>.yaml`，按 clash-verge 的字段思路持久化流量、到期、更新间隔 |
| 配置生成 | 选中档 + `core_override_config.yaml` **浅合并**（整值覆盖） | 12 步管线：merge → script → rules → groups → 权威字段 → 清理 | 只接管控制面字段（端口/API/密钥/模式/日志级别），其余原样保留，冲突端口才删除 |
| 节点模型 | 扁平化的 `Vec<NodeItem>` 树，无虚拟化 | `ProxyViewV1`：group `all` 字段存在即分组 | 单面板 + 内部分隔线：左分组、右节点，两级都做窗口化渲染 |
| 延迟测试 | 单节点 `/proxies/{n}/delay`，provider 节点走 `/providers/proxies/{p}/{n}/healthcheck` | 前端并发批量，10 并发、抖动、重试 | 单节点 + 整组 `/group/{g}/delay`，结果直接回写当前视图 |
| 热更新配置 | `PUT /configs?force=true {"path": ...}` | 同左（60s 超时） | 同左（20s 超时，失败提示重启而非假装成功） |
| 日志 | WebSocket `/logs?token=...` | 内核 stdout 落文件 + 内存环 | 内核 stdout/stderr 直接进界面日志页，不引入 WS 依赖 |
| 单实例 | 无 | 有（服务 IPC 占位） | 未加锁，但启动时若发现同端口已有内核则以「外部内核」只读方式接管 |

两个仓库里踩过的坑也一并规避了：`/connections` 空列表返回 `null`、URLTest 组的整组测速只看组自己的 URL、`PUT /proxies/{group}` 对 fallback/url-test 组会先做一次健康检查（4 秒默认超时会误判失败）等等。

---

## 二、功能

**订阅（Profiles）**
- 输入 URL 添加订阅，自动跟随 302、识别 `content-disposition` 里的文件名作为名称
- 解析 `subscription-userinfo`（上传/下载/总量/到期）、`profile-update-interval`、`profile-web-page-url`
- 列表显示名称、域名、更新时间、流量配额、到期日；正在下载时行内显示 spinner
- 单击 `Enter` 应用并热加载；`u` 更新当前、`U` 全部更新、`d` 删除、`R` 重命名、`a` 新增
- 明确拒绝非 Clash 订阅（base64 节点列表、HTML 错误页），并提示改 User-Agent

**代理（Proxies）**
- 左侧分组（select / url-test / fallback / balance / relay），右侧该组成员
- 当前节点用 `●` 标记，延迟按 快/中/慢/失败 着色
- `Enter` 选择节点，`t` 测当前节点，`T` 测整组，`/` 过滤（支持中文）
- 顶部常驻 `mode` 状态，`m` 在 rule → global → direct 之间循环

**启停与生命周期**
- `s` 启动/停止 mihomo 内核；`S` 重启
- 内核以 **detach** 方式启动（独立进程组、日志写文件），所以**关掉界面甚至关掉终端窗口，内核仍在跑**
- pid 记在 `runtime/core.json`；下次打开先探活、直接接管，界面显示 `pid … · started earlier` 与 `owner detached from the terminal`
- 接管时从 `GET /configs` 把 mode / TUN / mixed-port 读回来（内核为准），配置哈希不一致会在 Home 上提示「on disk is newer」
- `p` 一键切换系统代理（Windows 注册表 + WinINET 刷新；macOS `networksetup`；Linux 分两层：能改桌面就改桌面（GNOME `gsettings` / KDE `kioslaverc`），同时写 `~/.config/environment.d/` 与 `runtime/proxy.env` 覆盖终端和服务器）
- 退出时默认停掉内核；可在设置里改成保留内核继续跑，并在退出时打印 API 地址
- 登录自启：设置里 `Advanced · start at login` 一键装/卸（Linux 写 systemd user unit，Windows 注册计划任务）；
  跑的是 `daemon` 子命令而不是界面，所以登录时不会弹窗口。细节见 [docs/AUTOSTART.md](docs/AUTOSTART.md)

**连接（Connections）**
- 实时连接列表：目标、节点链、命中规则、上下行、存活时间
- `x` 关闭选中连接、`X` 全部关闭、`o` 切换排序、`Enter` 查看完整元数据
- 空列表用 `null` 也能正确解码

**主页（Home，1 号页签，启动即在此）**
- btop 式图块：面板共享边框、零间隙，标题写在分隔线上；宽屏「左列面板 + 右侧整高流量面板」，窄屏折成一列滚动
- 控制台：`(S)` 启停内核、`(R)` 重启、`(P)` 系统代理、`(T)` TUN、`(M)` 代理模式、`(U)` 更新订阅、`(I)` 刷新出口 IP——每个按键写在对应行的行首
- 状态：内核版本/PID/运行时长/规则数、监听端口、会话累计、连接数、内存、订阅配额与到期、当前出口 IP 与归属
- 波形是 braille 点阵（每字符 2×4 个点，上下行双色、各带峰值行与零轴），流量面板吃掉整列高度，窗口越高越细
- 出口 IP 走本机 mixed 端口查询，显示的是**当前节点**的出口（默认 ipinfo.io，可在设置里换地址），5 分钟内复用缓存
- `route` 行说明流量实际走的路径：`global · GLOBAL → DIRECT (not proxied)` 会在 GLOBAL 选择器停在 DIRECT/REJECT 时高亮——这正是"全局模式却测出本地 IP"的原因

**日志（Logs）**
- 内核 stdout/stderr + 应用事件统一进日志页，按级别着色，支持过滤、暂停跟随、清空

**设置（Settings）**
- 四张卡单列排列、整页滚动：`System`（tun mode、system proxy）、`Kernel`（core path、mixed port、api address、api secret、allow lan、ipv6、delay、log level、mode、dns override）、`App`（start with tui、stop on exit、via core、start page、test url、timeout、ip lookup、lookup url、user-agent）、`Advanced`（runtime config、start at login、log retention、version）
- 光标只有一层：`h/l` 换卡片、`j/k` 走条目、`g/G` 首尾，`Enter` 执行该条的动作
- 能就地改的就地改，只有装不下的才进弹层：
  - 开关（ipv6 / allow lan / …）：`Enter` 直接翻转
  - 枚举（mode / log level / start page）：`Enter` 在行下方弹出选项列表，`j/k` 选、`Enter` 应用、`Esc`/`q` 关闭
  - 文本（路径 / URL / 密钥 / 端口）：`Enter` 打开输入框，底部显示该字段的格式提示
  - 组合项（`tun mode` / `system proxy` / `mixed port` / `dns override`）：行尾有 `>`，`Enter` 打开多行弹层，写 `(profile)` 表示沿用订阅
- 行样式固定为「名称（强调色）· 值（正文色）」，只有组合项行尾带 `>`（强调色）；卡片选中只体现在边框颜色上
- `Esc` 与 `q` 同义，都是"返回上一级"：弹层里关闭弹层、选项列表里关闭列表；在设置页已无上一级，两者都走退出确认
- 退出**一律先确认**（内核在跑时说明内核去留）

**配色与可读性**
- 只用 ANSI 命名色，跟随终端自己的配色方案；次要文字用调色板的「灰」（ANSI 8），**绝不叠加 faint 属性**——两者叠加会在深色主题下把文字压成背景色，这也是早期版本页签/页脚看不清的原因
- 页签、页脚按键说明、空状态引导、核心状态这些「要读」的文字一律用默认前景色；灰只留给时间戳、类型标签、计数这类次要信息，边框用更深的灰
- `--no-color` / `NO_COLOR` / `TERM=dumb` 时不发颜色，改用粗体、反显和符号区分层级；`--ascii` 同时把边框换成 `+ - |`
- 如果你的配色里 ANSI 8 特别暗，可以在终端主题里调亮「bright black」，或直接用 `--no-color`

**命令行**
- `mihomo-tui` 进入 TUI；`doctor` 打印环境体检；`version` 对比内核版本；`path` 打印配置目录
- `mihomo-tui daemon`：无界面启动内核并监管（开机自启跑的就是它，TUI 打开会接管同一个内核）；
  退出码 `0` 正常、`1` 内核异常退出、`78` 配置不可用。细节见 [docs/AUTOSTART.md](docs/AUTOSTART.md)
- `--config-dir`、`--ascii`（无 Unicode 终端）、`--no-color`（也识别 `NO_COLOR`、`TERM=dumb`）
- Windows 包里还有一个 `mihomo-tui-daemon.exe`：同一份代码的 GUI 子系统构建，本身没有控制台窗口，
  计划任务用它启动就不会闪黑窗（没有它时退回 `mihomo-tui.exe … daemon`）
- 非 TTY 下拒绝启动并提示用 `doctor`，不会往管道里喷转义序列

---

## 三、界面

全部截图由 `cargo run --example screenshots` 用真实渲染器生成（同一套 widget 与布局代码），完整输出见 [docs/screenshots.txt](docs/screenshots.txt)。

### 主页（Home，启动即在此）

btop 式的图块布局：面板**共享边框**——相邻面板之间只有一条 `│` 或 `─`，没有空行、没有间隙；标题写在分隔线上。宽屏是「左列四个信息面板 + 右侧一个整高的流量面板」，窄屏折成一列并滚动。每个可操作项把按键写在行首：`(S)` 启停、`(R)` 重启、`(P)` 系统代理、`(T)` TUN、`(M)` 模式、`(U)` 更新订阅、`(I)` 刷新出口 IP。

```text
 mihomo-tui  · running · mihomo v1.19.34 · api 127.0.0.1:9090 · mode rule · sys on · ↑ 48.0 KB/s  ↓ 4.3 MB/s
 1 Home  ·  2 Proxies  ·  3 Profiles  ·  4 Connections  ·  5 Logs  ·  6 Settings
┌─ core ───────────────────────────────────────────────────┬─ traffic ─────────────────────────────────────────────────┐
│status    running  mihomo v1.19.34                        │now       ↓ 4.3 MB/s   ↑ 48.0 KB/s                         │
│runtime   up 2h 3m · pid 4242 · 514 rules                 │session   ↓ 9.0 GB · ↑ 240.0 MB · 3 conns · 33.0 MB mem    │
│mode      [rule]  global  direct  (M)                     │down      peak 5.2 MB/s                                    │
│(S) stop · (R) restart                                    │⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⢠⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⣠⣾⠀⠀⠀⠀⠀⠀⠀⠀⠀          │
│inbound   mixed :7890                                     │⠀⠀⠀⠀⠀⠀⠀⠀⠀⢀⣤⣶⣤⣀⠀⠀⠀⠀⠀⠀⠀⢀⣿⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⣼⣿⣿⠀⠀⠀⠀⠀⠀⠀⠀⠀          │
│api       127.0.0.1:9090                                  │⠀⠀⠀⠀⠀⠀⠀⠀⣠⣿⣿⣿⣿⣿⡇⠀⠀⠀⠀⠀⠀⣼⣿⣴⣾⣷⣦⡀⠀⠀⠀⠀⠀⠀⠀⠀⣼⣿⣿⣿⣄⠀⠀⠀⠀⠀⠀⠀⠀          │
│test      https://www.gstatic.com/generate_204            │⠀⠀⠀⠀⠀⢰⠀⣰⣿⣿⣿⣿⣿⣿⡇⠀⠀⠀⠀⠀⢰⣿⣿⣿⣿⣿⣿⣿⣄⠀⠀⠀⠀⠀⠀⣸⣿⣿⣿⣿⣿⣦⠀⠀⠀⠀⠀⠀⡇          │
│root      ~/.config/mihomo-tui                            │⡄⠀⠀⠀⠀⣾⢰⣿⣿⣿⣿⣿⣿⣿⡇⠀⠀⠀⠀⢀⣿⣿⣿⣿⣿⣿⣿⣿⣿⣆⠀⠀⠀⠀⢰⣿⣿⣿⣿⣿⣿⣿⣧⠀⠀⠀⠀⢸⣇          │
├─ network ────────────────────────────────────────────────┤⣿⡄⠀⠀⢰⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⡀⠀⠀⠀⣸⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣧⠀⠀⢀⣿⣿⣿⣿⣿⣿⣿⣿⣿⣧⠀⠀⠀⣿⣿          │
│(P) system proxy  on · 127.0.0.1:7890                     │⣿⣿⡄⠀⣾⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣷⠀⠀⢠⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⡇⠀⣼⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣇⠀⢸⣿⣿          │
│(T) tun mode      off · needs admin                       │⣿⣿⣿⣸⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣇⠀⣼⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⡇⢰⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣆⣿⣿⣿          │
│listen    mixed :7890 · api 127.0.0.1:9090                │⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣶⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣇⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿          │
│allow lan off                                             │⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿          │
├─ subscription ───────────────────────────────────────────┤up        peak 354.9 KB/s                                  │
│profile   机场 A · 专业版 · updated 1h ago                │⠀⠀⠀⢸⠀⠀⠀⠀⠀⡇⠀⠀⠀⠀⢸⠀⠀⠀⠀⠀⡇⠀⠀⠀⠀⢸⠀⠀⠀⠀⠀⡇⠀⠀⠀⠀⢸⠀⠀⠀⠀⠀⡇⠀⠀⠀⠀⢸⠀          │
│quota     14.2 GB / 100.0 GB █░░░░░░░░░ 14%               │⠀⠀⠀⣿⠀⠀⠀⠀⢸⡇⠀⠀⠀⠀⣿⠀⠀⠀⠀⢸⡇⠀⠀⠀⠀⣿⠀⠀⠀⠀⢸⡇⠀⠀⠀⠀⣿⠀⠀⠀⠀⢸⡇⠀⠀⠀⠀⣿⠀          │
│expires   2030-03-17 · 1209 days   (U) update             │⠀⠀⢸⣿⠀⠀⠀⠀⣿⡇⠀⠀⠀⢸⣿⠀⠀⠀⠀⣿⡇⠀⠀⠀⢸⣿⠀⠀⠀⠀⣿⡇⠀⠀⠀⢸⣿⠀⠀⠀⠀⣿⡇⠀⠀⠀⢸⣿⠀          │
│host      sub.Rmain.example                               │⠀⠀⣿⣿⠀⠀⠀⢸⣿⡇⠀⠀⠀⣿⣿⠀⠀⠀⢸⣿⡇⠀⠀⠀⣿⣿⠀⠀⠀⢸⣿⡇⠀⠀⠀⣿⣿⠀⠀⠀⢸⣿⡇⠀⠀⠀⣿⣿⠀          │
├─ ip ─────────────────────────────────────────────────────┤⠀⢸⣿⣿⠀⠀⠀⣿⣿⡇⠀⠀⢸⣿⣿⠀⠀⠀⣿⣿⡇⠀⠀⢸⣿⣿⠀⠀⠀⣿⣿⡇⠀⠀⢸⣿⣿⠀⠀⠀⣿⣿⡇⠀⠀⢸⣿⣿⠀          │
│egress    108.70.34.33                                    │⠀⣿⣿⣿⠀⠀⢸⣿⣿⡇⠀⠀⣿⣿⣿⠀⠀⢸⣿⣿⡇⠀⠀⣿⣿⣿⠀⠀⢸⣿⣿⡇⠀⠀⣿⣿⣿⠀⠀⢸⣿⣿⡇⠀⠀⣿⣿⣿⠀          │
│place     CN · Xianyang, Shaanxi                          │⢰⣿⣿⣿⠀⠀⣾⣿⣿⡇⠀⢰⣿⣿⣿⠀⠀⣾⣿⣿⡇⠀⢰⣿⣿⣿⠀⠀⣾⣿⣿⡇⠀⢰⣿⣿⣿⠀⠀⣾⣿⣿⡇⠀⢰⣿⣿⣿⠀          │
│network   AS4134 Chinanet                                 │⣾⣿⣿⣿⠀⢰⣿⣿⣿⡇⠀⣾⣿⣿⣿⠀⢰⣿⣿⣿⡇⠀⣾⣿⣿⣿⠀⢰⣿⣿⣿⡇⠀⣾⣿⣿⣿⠀⢰⣿⣿⣿⡇⠀⣾⣿⣿⣿⠀          │
│zone      Asia/Shanghai                                   │⣿⣿⣿⣿⠀⣾⣿⣿⣿⡇⢰⣿⣿⣿⣿⠀⣾⣿⣿⣿⡇⢰⣿⣿⣿⣿⠀⣾⣿⣿⣿⡇⢰⣿⣿⣿⣿⠀⣾⣿⣿⣿⡇⢰⣿⣿⣿⣿⠀          │
│(I) refresh                                               │⣿⣿⣿⣿⢰⣿⣿⣿⣿⡇⣾⣿⣿⣿⣿⢰⣿⣿⣿⣿⡇⣾⣿⣿⣿⣿⢰⣿⣿⣿⣿⡇⣾⣿⣿⣿⣿⢰⣿⣿⣿⣿⡇⣾⣿⣿⣿⣿⢰          │
│source    https://ipinfo.io/json                          │⣿⣿⣿⣿⣾⣿⣿⣿⣿⣷⣿⣿⣿⣿⣿⣾⣿⣿⣿⣿⣷⣿⣿⣿⣿⣿⣾⣿⣿⣿⣿⣷⣿⣿⣿⣿⣿⣾⣿⣿⣿⣿⣷⣿⣿⣿⣿⣿⣾          │
└──────────────────────────────────────────────────────────┴───────────────────────────────────────────────────────────┘
j/k scroll   1-6 tabs   ? help   q quit
```

同一个页面在 72 列下堆成一列，面板之间仍然共用规则行；`j/k` 滚动，底部单独一行显示位置：

```text
 mihomo-tui  · running · mode rule · sys on · ↑ 48.0 KB/s  ↓ 4.3 MB/s
 1 Home  ·  2 Proxies  ·  3 Profiles  ·  4 Connections  ·  5 Logs  ·  6
┌─ core ───────────────────────────────────────────────────────────────┐
│status    running  mihomo v1.19.34                                    │
│runtime   up 2h 3m · pid 4242 · 514 rules                             │
│mode      [rule]  global  direct  (M)                                 │
│(S) stop · (R) restart                                                │
│inbound   mixed :7890                                                 │
│api       127.0.0.1:9090                                              │
├─ network ────────────────────────────────────────────────────────────┤
│(P) system proxy  on · 127.0.0.1:7890                                 │
│(T) tun mode      off · needs admin                                   │
│listen    mixed :7890 · api 127.0.0.1:9090                            │
├─ subscription ───────────────────────────────────────────────────────┤
│profile   机场 A · 专业版 · updated 1h ago                            │
│quota     14.2 GB / 100.0 GB █░░░░░░░░░ 14%                           │
│expires   2030-03-17 · 1209 days   (U) update                         │
├─ ip ─────────────────────────────────────────────────────────────────┤
│egress    108.70.34.33                                                │
│place     CN · Xianyang, Shaanxi                                      │
                                                                   ↓ 0%
j/k scroll   1-6 tabs   ? help   q quit
```

**波形是点阵的**：每个字符是 braille 子格（2×4 个点），所以一行字符有 4 行分辨率；下行绿色、上行青色，各自带 `peak` 行，底部有一条零点轴线，空闲时也不会变成一片空白。宽屏时流量面板吃掉整个高度（示例里上下各 10 行左右），窗口越高曲线越细。

**为什么是图块页而不是照搬桌面仪表盘**：桌面客户端的首页依赖鼠标、宽窗口和第三方服务；终端版本只保留三件真正有价值的事——**一眼看出是否正常**、**一个键就能操作**、**状态与操作写在同一行**。窗口变高时多出来的行不会留白，而是多显示一条真实信息（`test` / `root` / `log` / `source` / `host` / `allow lan`）。

### 代理

两栏共享一个外框，中间一条分隔线；当前节点用 `●` 标记（其余行不再画空心点，避免每行都有标记等于没有标记）。

```text
 mihomo-tui  · running · mihomo v1.19.34 · api 127.0.0.1:9090 · mode rule · sys on · ↑ 48.0 KB/s  ↓ 4.3 MB/s
 1 Home  ·  2 Proxies  ·  3 Profiles  ·  4 Connections  ·  5 Logs  ·  6 Settings
┌ proxies ─────────────────────────────────────────────────────────────────────────────────────────────────────────────┐
│groups · 5                        │节点选择 · select                                                          6 nodes │
│节点选择                   select │● 香港 01 · 专线 IPLC                                           Vmess     38 ms    │
│自动选择                 url-test │  日本 02 · 大阪                                                Trojan    96 ms    │
│故障转移                 fallback │  新加坡 03                                                     Hysteria2 512 ms   │
│负载均衡                  balance │  DIRECT                                                        Direct    -        │
│GLOBAL                     select │  REJECT                                                        Reject    -        │
│                                  │  自动选择                                                      group     38 ms    │
│                                  │                                                                                   │
│                                  │                                                                                   │
│                                  │                                                                                   │
│                                  │                                                                                   │
│                                  │                                                                                   │
│                                  │                                                                                   │
│                                  │                                                                                   │
│                                  │                                                                                   │
│                                  │                                                                                   │
│                                  │                                                                                   │
│                                  │                                                                                   │
│                                  │                                                                                   │
│                                  │                                                                                   │
│                                  │                                                                                   │
│                                  │                                                                                   │
│                                  │                                                                                   │
│                                  │                                                                                   │
│                                  │                                                                                   │
└──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────┘
Enter select   t test   T test group   / filter   m mode   ? help   q quit
```

### 订阅

```text
 mihomo-tui  · running · mihomo v1.19.34 · api 127.0.0.1:9090 · mode rule · sys on · ↑ 48.0 KB/s  ↓ 4.3 MB/s
 1 Home  ·  2 Proxies  ·  3 Profiles  ·  4 Connections  ·  5 Logs  ·  6 Settings
┌ profiles · 2 subscriptions ──────────────────────────────────────────────────────────────────────────────────────────┐
│   NAME                                                       HOST                 UPDATED    TRAFFIC       EXPIRES   │
│●  机场 A · 专业版                                            sub.rmain.example    1h ago     14.2G/100G    2030-03-17│
│   机场 B · 备用                                              sub.rbackup.example  3d ago     1.3G/-        -         │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
└ profiles: ~/.config/mihomo-tui/profiles ─────────────────────────────────────────────────────────────────────────────┘
Enter apply   a add   u update   U update all   d delete   ? help   q quit
```

### 连接

```text
 mihomo-tui  · running · mihomo v1.19.34 · api 127.0.0.1:9090 · mode rule · sys on · ↑ 48.0 KB/s  ↓ 4.3 MB/s
 1 Home  ·  2 Proxies  ·  3 Profiles  ·  4 Connections  ·  5 Logs  ·  6 Settings
┌ connections · 3 active ──────────────────────────────────────────────────────────────────────────────────────────────┐
│sort: time · 3 connections                                                                                            │
│HOST                                                    CHAIN                RULE           UP        DOWN      AGE   │
│api.github.com:443                                      节点选择 → DIRECT    GeoIP          23.4 KB   117.2 KB  42s   │
│rr3---sn-4g5e6nez.googlevideo.com:443                   节点选择 → 香港 01 … MATCH          625.0 KB  9.0 MB    12m   │
│chat.openai.com:443                                     自动选择 → 日本 02 … RuleSet        62.5 KB   410.2 KB  2h    │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
└──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────┘
x close   X close all   / filter   o sort   Enter details   ? help   q quit
```

### 代理：单栏回退（72 列）

两栏放不下时退化成单栏：先看分组，`Enter` 进入某组的节点列表，`Esc`/`h` 返回。

```text
 mihomo-tui  · running · mode rule · sys on · ↑ 48.0 KB/s  ↓ 4.3 MB/s
 1 Home  ·  2 Proxies  ·  3 Profiles  ·  4 Connections  ·  5 Logs  ·  6
┌ proxies ─────────────────────────────────────────────────────────────┐
│groups · 5                                                            │
│节点选择                                                       select │
│自动选择                                                     url-test │
│故障转移                                                     fallback │
│负载均衡                                                      balance │
│GLOBAL                                                         select │
│                                                                      │
│                                                                      │
│                                                                      │
│                                                                      │
│                                                                      │
│                                                                      │
│                                                                      │
│                                                                      │
│                                                                      │
│                                                                      │
│                                                                      │
└──────────────────────────────────────────────────────────────────────┘
Enter select   t test   T test group   / filter   ? help   q quit
```

### 低于最小尺寸

低于 60×16 不再假装能显示，直接给出尺寸和快捷键提示（`q` 仍然可用）。

```text
                 Terminal too small

         needs 60×16 cells · window is 52×14

        resize the window, or press q to quit
```

## 四、安装与快速开始

### 1. 安装

#### 用现成的二进制（推荐）

从 Releases 下载对应平台的归档，解压后直接运行，无需 Rust 工具链：

| 平台 | 归档 | 说明 |
| --- | --- | --- |
| Windows 10/11 x64 | `mihomo-tui-vX.Y.Z-x86_64-pc-windows-msvc.zip` | 单文件 exe，不需要 VC++ 运行库 |
| Linux x64 | `mihomo-tui-vX.Y.Z-x86_64-unknown-linux-gnu.tar.gz` | glibc ≥ 2.35（用 Ubuntu 22.04 构建） |
| Linux arm64 | `mihomo-tui-vX.Y.Z-aarch64-unknown-linux-gnu.tar.gz` | 树莓派 / ARM 服务器 |
| macOS Apple Silicon | `mihomo-tui-vX.Y.Z-aarch64-apple-darwin.tar.gz` | |
| macOS Intel | `mihomo-tui-vX.Y.Z-x86_64-apple-darwin.tar.gz` | |

校验（每个归档旁边都有 `.sha256`）：

```powershell
# Windows
Get-FileHash .\mihomo-tui-vX.Y.Z-x86_64-pc-windows-msvc.zip -Algorithm SHA256
```

```bash
# macOS / Linux
shasum -a 256 -c mihomo-tui-vX.Y.Z-x86_64-unknown-linux-gnu.tar.gz.sha256
chmod +x mihomo-tui   # tar 一般已保留可执行位
```

macOS 首次运行会被 Gatekeeper 拦下（未签名），解除一次即可：

```bash
xattr -d com.apple.quarantine ./mihomo-tui
```

#### 从源码构建

```bash
git clone <repo> && cd mihomo-tui
cargo build --release          # 产物：target/release/mihomo-tui
cargo test                     # 真内核端到端测试需要 MIHOMO_TUI_CORE，默认跳过
```

只想要一条命令装进 `~/.cargo/bin`：

```bash
cargo install --git <repo> --locked
```

#### 包管理器（维护后可用）

```bash
brew install <you>/tap/mihomo-tui        # 需要 homebrew-tap 仓库
scoop bucket add <you> https://github.com/<you>/scoop-bucket && scoop install mihomo-tui
```

打包脚本、CI 矩阵和各平台的发布检查清单见 [docs/RELEASING.md](docs/RELEASING.md)；
在 Linux 上怎么把系统代理、TUN、内核接管逐项验一遍，见 [docs/LINUX-TESTING.md](docs/LINUX-TESTING.md)。

### 2. 准备内核

把 mihomo 可执行文件放到以下任意位置，程序按顺序查找：

1. 设置里的 `core path`（绝对路径）
2. `<配置目录>/bin/mihomo`（Windows 为 `mihomo.exe`）
3. `PATH` 里的 `mihomo`

```powershell
# Windows：默认配置目录是 %APPDATA%\mihomo-tui
New-Item -ItemType Directory -Force "$env:APPDATA\mihomo-tui\bin"
# 从 https://github.com/MetaCubeX/mihomo/releases 下载后改名放进去：
Copy-Item .\mihomo-windows-amd64-compatible.exe "$env:APPDATA\mihomo-tui\bin\mihomo.exe"
```
Linux / macOS 同理，`~/.config/mihomo-tui/bin/mihomo` 或 `sudo pacman -S mihomo`。

找不到内核时界面会直接给出**完整的目标路径**，也可以按 `5` 在设置里填绝对路径。

构建需要 Rust 1.85+（edition 2024），首次会拉取 ratatui 0.30、tokio、reqwest（rustls）等依赖。

### 3. 体检

```text
$ mihomo-tui doctor
mihomo-tui 0.1.0
────────────────────────────────────────────────────────────
config dir     /home/me/.config/mihomo-tui (/home/me/.config/mihomo-tui)
settings       ok · mixed :7890 · api 127.0.0.1:9090
core binary    /home/me/.config/mihomo-tui/bin/mihomo · Mihomo Meta v1.19.34 ...
runtime config /home/me/.config/mihomo-tui/runtime/config.yaml · 1120 bytes
geo data       geoip.metadb present (8.0 MB)
subscriptions  1 · selected: 机场 A
ports          mixed :7890 free · api :9090 free
core process   pid 40292 · detached from the terminal · record ~/.config/mihomo-tui/runtime/core.json
core api       http://127.0.0.1:9090 · reachable · mihomo v1.19.34
system proxy   off (registry)
────────────────────────────────────────────────────────────
result: ready
```
### 4. 开始使用

```text
mihomo-tui            # 默认配置目录
mihomo-tui --config-dir D:\clash-data
```
进入后是 **Home** 卡片页：`s` 启停内核、`p` 系统代理、`t` TUN、`m` 模式，都能直接看到状态。

1. 按 `3` 到订阅页，按 `a`，粘贴订阅链接，回车
2. 回车应用；内核未启动会自动启动（设置里可关）
3. 回到 `1` Home 看状态，或按 `2` 到代理页：`j/k` 选分组，`Enter` 进入节点，再 `Enter` 选择节点
4. 按 `t` 测当前节点、`T` 测整组（代理页）；`i` 刷新 Home 上的出口 IP
5. `q` 退出（内核在跑时会先确认）。默认**退出后内核继续运行**：下次打开会显示 `pid … · started earlier` 并直接接管；想让它随界面一起停，在 Settings 里把 `stop core on exit` 打开

---

## 五、键位

| 范围 | 键 | 作用 |
| --- | --- | --- |
| 全局 | `1`–`6` | 跳到标签页（`1` Home、`2` Proxies、`3` Profiles、`4` Connections、`5` Logs、`6` Settings） |
| | `[` `]` | 上一个 / 下一个标签页 |
| | `Tab` | 在左右面板间移动焦点（代理页） |
| | `m` | 循环切换 rule → global → direct |
| | `p` | 开关系统代理 |
| | `s` / `S` | 启动停止内核 / 重启内核 |
| | `r` | 刷新当前页（订阅页为更新选中项） |
| 主页 | `j k` `g G` `PgUp/PgDn` `Ctrl+d/u` | 滚动 / 首尾 / 翻页 |
| | `t` | 开关 TUN（非管理员会提示需要管理员权限） |
| | `i` | 重新查询出口 IP |
| | `u` `U` | 更新选中订阅 / 全部订阅 |
| | `?` | 帮助 |
| | `q` / `Ctrl+C` | 退出 |
| 代理 | `j k ↑ ↓` `g G` `Ctrl+d/u` | 移动光标 / 首尾 / 翻十行 |
| | `Enter` `l` `h` | 进入分组 / 选择节点 / 返回 |
| | `t` `T` | 测当前节点或分组 / 测整组 |
| | `/` | 过滤节点，`Esc` 清空 |
| 订阅 | `Enter` `a` `u` `U` `d` `R` | 应用 / 新增 / 更新 / 全部更新 / 删除 / 重命名 |
| 连接 | `x` `X` `o` `Enter` `/` | 关闭 / 全关 / 换排序 / 详情 / 过滤 |
| 日志 | `f` `c` `j k` `g G` `/` | 跟随 / 清空 / 滚动 / 首尾 / 过滤 |
| 设置 | `h/l` `Tab` | 换卡片 |
| | `j k` `Enter` `h` | 条目级：选行 / 切换或编辑 / 回到卡片级 |
| | `l` | 有 `⚙` 的行打开详情弹层 |
| | `j k` `Enter` `Esc` | 选项列表：选 / 应用 / 取消 |
| 输入框 | `Enter` `Esc` `Ctrl+U` `Ctrl+W` | 确认 / 取消 / 清到行首 / 删词 |

---

## 六、目录与配置

```text
<配置目录>/
├── settings.yaml          设置（端口、密钥、内核路径、UA 等）
├── profiles.yaml          订阅索引（名称、URL、更新时间、流量、到期）
├── profiles/
│   └── <uid>.yaml         订阅原始内容（Clash YAML，原样保存）
├── runtime/
│   ├── config.yaml        由订阅 + 设置生成的运行时配置（每次应用都会重写）
│   └── cache.db 等        mihomo 的工作目录（-d 指向这里）
├── logs/
│   └── app.log            应用日志（tracing，UTF-8，无 ANSI）
└── bin/mihomo             可选：内核放这里就不用配 PATH
```
配置目录优先级：`--config-dir` > `MIHOMO_TUI_CONFIG_DIR` > 平台默认
（Windows `%APPDATA%\mihomo-tui`；macOS `~/Library/Application Support/mihomo-tui`；其他 `$XDG_CONFIG_HOME/mihomo-tui` 或 `~/.config/mihomo-tui`）。

`settings.yaml` 默认值：

```yaml
core_path: null            # null = 自动查找
mixed_port: 7890
api_host: 127.0.0.1
api_port: 9090
secret: <随机 16 位十六进制>
mode: rule
log_level: info
allow_lan: false
test_url: https://www.gstatic.com/generate_204
test_timeout_ms: 5000
subscription_ua: clash.meta/v1.19.34
download_via_core: false   # true = 用本机 mixed 端口下载订阅
auto_start_core: true
stop_core_on_exit: false        # false = 关闭界面后内核继续运行（默认）
unified_delay: true
tun: false                 # Home 上的 TUN 开关，写进生成的配置
ip_lookup: true            # Home 上查询出口 IP（走本机 mixed 端口）
ip_lookup_url: https://ipinfo.io/json
```
---

## 七、工作原理

### 分层

```text
main ── clap ── Paths/Settings/ProfileStore
  │
  ├── ui (ratatui)  ← App（状态机） ← Event ←┐
  │        │                                  │
  │        └──── Command ────► Controller ────┘
  │                              │
  │                              ├── Api（mihomo REST，reqwest）
  │                              ├── CoreProcess（子进程 + 日志泵）
  │                              ├── ProfileStore（profiles.yaml + 文件）
  │                              └── runtime_config / subscription / system_proxy
  └── tui（终端初始化、按键线程、事件循环、尺寸检测）
```
- `App` 只做两件事：吃 `Event` 产出 `Command`，以及把状态画成帧。它不碰网络和磁盘，所以可以用合成事件做单元测试。
- `Controller` 独占设置、订阅库、API 客户端和内核进程；耗时操作（下载、测速、内核启动、选节点）放到独立任务里，结果通过 `Event` 回来。
- 副作用边界清晰：界面线程永远不会因为等待 I/O 而卡住。

### 事件循环

- 一个线程阻塞读 crossterm 事件，转成 `Event::Key`；
- 主循环 `tokio::select!` 在「事件」和「200ms tick」之间等待；只有状态变化（或动画、提示到期、终端尺寸变化）才 `draw`，不空转重绘；
- 退出时先 `ratatui::restore()` 恢复终端，再等 controller 把内核停干净；窗口缩放即使没有事件也会通过 tick 里的尺寸对比被发现。

### 主页的渲染与交互

- 页面先画进一块离屏 `Buffer`（高度 = 两栏里较高那栏的总高），再把可见窗口按滚动偏移拷进帧。这样带边框的卡片被滚到一半时边框不会错位——`Paragraph` 直接画到部分可见的 `Rect` 上做不到这一点。
- 宽度 ≥ 100 列时两栏，否则一栏；卡片高度固定，因此两栏的分组在滚动时保持稳定。内容超出时底部**单独留一行**画 `↑↓ 45%`，既不压住卡片边框，也不影响页脚。
- 每个卡片的行首按键（`(S)`/`(P)`/`(T)`/`(M)`/`(U)`/`(I)`）是唯一的发现入口，所以页脚在主页只留 `j/k 1-6 ? q`。

**TUN**：设置里的 `tun` 是唯一事实来源，每次生成配置都会把 `tun.enable` 写成它的值（保留订阅里的 `stack`/`mtu` 等其它字段，缺省时补 `stack: mixed`、`auto-route`、`dns-hijack`）。点 `(T)` 时先检查权限，未提权直接给出提示而不去动内核；已提权则 `PATCH /configs` 之后回读 `tun.enable` 校验——mihomo 有时会接受请求却在内核日志里报设备创建失败，所以不能只看状态码。

**出口 IP**：请求通过本机 mixed 端口发出，因此拿到的是**当前节点**的出口地址；默认 `ipinfo.io/json`，同时兼容 `ipapi.co` 的字段形状。5 分钟内复用缓存，切页或启内核时会自动补一次。

**全局模式不等于走某个机场组**：mihomo 的 `global` 是「所有流量交给 `GLOBAL` 这个选择器」，而 `GLOBAL` 的当前成员可以是 `DIRECT`——此时出口就是本机宽带。面板上的 `route` 行直接把这个路径写出来，并在 `DIRECT`/`REJECT` 时标黄提示 `not proxied`；想用节点就先在 Proxies 页选中 `GLOBAL` 组的成员（或切回 `rule` 模式）。

### 配置生成

订阅内容就是配置本体，程序只接管控制面，避免「改一个端口把用户的 DNS/TUN 规则弄坏」：

1. 解析订阅 YAML，必须是 mapping；
2. 若 `port`/`socks-port`/`redir-port`/`tproxy-port` 与本程序的 `mixed-port` 撞车，删掉冲突项（否则内核绑定失败）；
3. 强制写入 `mixed-port`、`external-controller`、`secret`、`mode`、`log-level`、`allow-lan`；
4. 仅在缺失时补 `unified-delay`、`ipv6`、`profile.store-selected`、`profile.store-fake-ip`（让内核自己记住选过的节点）；
5. 其余键（proxies、proxy-providers、rules、dns、tun、sniffer……）原样保留，写 `runtime/config.yaml`。

写完用 `PUT /configs?force=true {"path": ...}` 热加载；失败会明确提示「重启内核」，不会假装成功。

### Geo 数据与端口预检

启动内核前有两件事会先替你做好，避免一按 `s` 就看到内核退出：

- **Geo 数据**：解析生成后的配置，看它是否引用 `GEOIP` / `GEOSITE` / `ASN` 规则；如果 `runtime/` 里缺少对应数据库（`geoip.metadb`、`geosite.dat`、`GeoLite2-ASN.mmdb`），先自己下载好再启动内核。下载顺序是 jsDelivr CDN 镜像 → GitHub，因为 mihomo 自己在启动时只会找 GitHub，在国内网络下常常 30 秒后报 `can't initial GeoIP` 并退出。不需要这些规则的配置一个字节都不会下载。
- **端口**：spawn 之前先试绑 `mixed-port` 与 `api-port`。被别的程序（常见的是另一个 Clash 客户端）占用时，直接在界面里说明是哪个端口、该去哪里改，而不是让内核报一句 `bind: address already in use` 就消失。

`mihomo-tui doctor` 会同时报告这两项的状态。

### 内核生命周期（关闭后仍在运行）

内核**不是**子进程语义，而是 detach：

| 关注点 | 做法 |
| --- | --- |
| 进程 | `DETACHED_PROCESS \| CREATE_NEW_PROCESS_GROUP \| CREATE_NO_WINDOW`（Unix 用 `process_group(0)`），不设 `kill_on_drop` |
| 输出 | stdout/stderr 重定向到 `logs/core.log`（超过 8 MB 启动时轮转），界面通过 tail 该文件显示日志 |
| 归属 | `runtime/core.json` 记录 `pid`、进程创建时间、api、secret、`config_sha`；创建时间用来防 pid 复用误杀（Linux 读 `/proc` 的 starttime，Windows 读 `GetProcessTimes`，其它 Unix 用 `ps` 的 etime 估算） |
| 关界面 | `core_on_exit=detach`（默认）时什么都不做，内核继续服务；`stop_core_on_exit: false        # 退出时停内核；默认 false = detach 继续运行` 才会终止 |
| 重开 | 读 `core.json` → 校验 pid 存活 → 用记录里的 secret 探活 → 接管（不再 spawn 第二个） |
| 状态恢复 | `GET /configs` 取 mode/TUN/mixed-port，`GET /proxies` 取当前节点；节点选择本来就由内核的 `profile.store-selected` + `cache.db` 持久化 |
| 停止 | 自己起的用子进程句柄；接管来的按 `pid` 终止并 `wait_gone`，随后删除 `core.json` |
| 双开 | `core.json` 存活即接管；没有记录的陌生内核仍按「外部内核」只读处理，不抢 |

`mihomo-tui doctor` 与 Home 的 core 面板会显示 pid 与归属；退出时打印 `the mihomo core is still running, pid …, API …`。

#### 为什么不用系统服务

两个参考仓库走了两条路：clashtui 交给 systemd/nssm/launchctl（TUI 只连 API），clash-verge 的 sidecar 挂在 job object 里、关掉应用就死，只有 TUN 需要特权时才切到 `clash-verge-service`。本项目的取舍是**默认 detach**：不需要安装、不需要管理员、三平台一套代码；系统服务更适合"开机自启 + TUN + 崩溃拉起"，作为后续可选项（`core_lifecycle: detach | service`），不影响上面的数据结构。

#### 启动与停止细节

- 启动：`<core> -d <root>/runtime`（配置就在该目录的 `config.yaml`）；
- 就绪判定：轮询 `GET /version`，必须 **2xx** 才算成功——401 说明端口上有别人的内核，会明确报「端口已被占用且拒绝我们的密钥」而不是误连；
- 停止：子进程用句柄 `kill`，接管来的按 pid 终止，最多等 6 秒超时并在日志留痕；
- 没有 `kill_on_drop`：崩溃的只是界面，内核继续跑，下次打开接管——这是有意的，否则"关掉再打开继续用"就无从谈起；
- 启动时若发现 API 已可用但没有 `core.json`（别人起的、或旧版本留下的），仍按「外部内核」只读接管：能看节点、切模式，但不能停它。

### 用到的 mihomo API

| 方法 | 路径 | 用途 |
| --- | --- | --- |
| GET | `/version` | 就绪探测、内核版本 |
| GET | `/proxies` `/providers/proxies` | 分组与节点（provider 的 `Compatible` 别名会跳过） |
| PUT | `/proxies/{group}` | 选择节点（20s 超时，兼容内核的健康检查） |
| GET | `/proxies/{name}/delay` | 单节点测速 |
| GET | `/providers/proxies/{p}/{n}/healthcheck` | provider 节点测速兜底 |
| GET | `/group/{name}/delay` | 整组测速（注意：url-test 组用组自己的 URL） |
| PATCH | `/configs` | 切换模式 |
| PUT | `/configs?force=true` | 热加载生成的配置 |
| GET | `/connections` / DELETE `/connections[/{id}]` | 连接列表与关闭 |

所有路径段都走 `reqwest::Url` 编码，中文/空格/斜杠的组名不会拼错。

### 订阅下载

- 默认 UA `clash.meta/v1.19.34`（可改），60s 超时，16MB 上限，跟随最多 10 次跳转；
- 可选「走内核下载」：请求经由本机 mixed 端口，机场被墙时也能更新；
- 校验失败分三类提示：HTML（UA 不对/链接过期）、base64 节点列表（不是 Clash 订阅）、YAML 不合法；
- 成功后持久化流量/到期/更新间隔，并立即重建运行时配置 + 热加载（若它是当前订阅）。

### 系统代理

- **Windows**：写 `HKCU\...\Internet Settings` 的 `ProxyEnable`/`ProxyServer`/`ProxyOverride`，再调用 `InternetSetOptionW(SETTINGS_CHANGED/REFRESH)` 通知 WinINET，并回读注册表确认生效；
- **macOS**：对每个启用的网络服务执行 `networksetup -setwebproxy/-setsecurewebproxy`；
- **Linux（GNOME）**：`gsettings set org.gnome.system.proxy ...`；
- 都不需要管理员权限；失败只报错，不影响 TUI 与内核。

### 日志

- 应用日志写 `<root>/logs/app.log`（tracing，UTF-8，无 ANSI），可用 `tail -f` 或界面日志页看；
- 内核日志直接来自子进程管道，不再额外连 WebSocket；
- `MIHOMO_TUI_LOG=debug` 可提高应用日志级别；`MIHOMO_TUI_TRACE_HTTP=1` 会打印每个 HTTP 请求 URL，排查 API 问题很有用。

---

## 八、测试与验证

```bash
cargo test                      # 188 个单元测试 + 18 个整帧测试 + 3 个 ANSI 流测试
cargo clippy --all-targets      # 0 warning
cargo fmt --check
```
覆盖范围：

- **单元测试**：订阅索引增删改、userinfo/Content-Disposition 解析、配置生成与端口冲突、TUN 写进配置、geo 规则识别、IP 服务两种返回形状、**归属记录（core.json 往返、pid 复用校验、按 pid 终止、配置哈希）**、**日志 tail（回填、追加、文件轮转）**、目录与原子写、文本输入的 CJK 光标、延迟分档、日志行解析、API URL 编码与 delay 两种返回形状；
- **整帧测试**（`tests/frames.rs`）：120×30 六个页签、主页图块网格（共享边框、每行都有边界、四条横线、标题落在规则上）、单栏堆叠、滚动夹取、`(S)` 随内核状态变化、主页按键产出正确 `Command`、72 列单栏回退、60 列长 CJK 名称不撑破边框、52×14 的「终端太小」、ASCII+单色渲染、帮助页、退出确认；
- **ANSI 字节流**（`tests/ansi_style.rs`）：直接检查渲染出的转义序列——彩色模式不得出现 faint、单色模式不得出现颜色码但必须有反显；
- **端到端**（`tests/core_e2e.rs`，需要真实内核）：

  ```powershell
  $env:MIHOMO_TUI_CORE="D:\path\to\mihomo.exe"
  cargo test --test core_e2e -- --nocapture
  ```

  它会启动内核、读分组、选节点、单节点与整组测速、切模式、读连接、从一个本地 HTTP 服务添加订阅（含 `subscription-userinfo`）、应用并热加载、停内核，最后断言 API 真的消失。

本机验证使用的内核：`Mihomo Meta v1.19.34 windows amd64`，端到端测试输出：

```text
core running: Some("mihomo v1.19.34") pid Some(45428)
groups: ["AUTO", "MANUAL", "GLOBAL"]
selected MANUAL -> REJECT
DIRECT delay: 1 ms
MANUAL delays: [("DIRECT", 1)]
AUTO delays: [("DIRECT", 1)]
mode switching works
connections endpoint decodes
added subscription: second · 107374182400 bytes of quota
hot reload applied the second profile
core stopped
e2e complete
```
另外用真实控制台（不是伪终端）验证过：CJK 组名对齐、退出确认、内核随退出被停掉、`--ascii` 边框、系统代理开→关→回读一致；主页在 120 列下两栏对齐、72 列下单栏滚动，出口 IP 通过本机代理查到台湾节点、`(T)` 在非管理员环境下给出「需要管理员权限」而不是静默失败。

---

## 九、已知限制

- **TUN 需要管理员权限**：`t` 会先检查权限，未提权只提示不提权、不改配置。Windows 上还需要 `wintun.dll` 与内核同目录（mihomo 官方发行包自带）；Linux 上 root 和 `setcap cap_net_admin,cap_net_raw+ep <mihomo>` 两种方式都认——能力查的是**内核进程**的 `/proc/<pid>/status`，因为真正建设备的是它；macOS 需要 `sudo`。提示会按平台给出对应命令；
- **出口 IP 依赖第三方服务**：默认 `ipinfo.io`，请求经由本机代理发出；不想暴露可关掉 `ip lookup` 或换 `ip lookup url`；
- **系统代理各家覆盖不同**：Windows 写注册表并刷新 WinINET（已实测）；macOS 用 `networksetup` 设置每个网络服务并补 bypass 域；Linux 是**两层**——桌面层（GNOME `gsettings` / KDE `kioslaverc`，GUI 应用立即生效）加会话层（`~/.config/environment.d/90-mihomo-tui-proxy.conf` 的标记块 + `runtime/proxy.env`，覆盖终端、SSH 与服务器）。两层都写不进时（只读 home、无桌面、无 `gsettings`/`kwriteconfig`）会明确告知并给出可复制的 `http_proxy`；按 `p` 后界面显示实际生效的层，例如 `on · 127.0.0.1:7899 (session)`；
- **没有自动更新定时器**：订阅的更新间隔会被解析和展示，但不会在后台定时拉取，更新由 `u`/`U` 触发；
- **不做单实例锁**：第二个进程按 `core.json` 接管同一个内核，不会启动第二个；但没有 `core.json` 的陌生内核只能只读接管，停不掉；
- **界面位置不持久化**：这轮只恢复"代理状态"（mode/TUN/端口/节点由内核持有），页签、光标、过滤条件重开后仍回到默认；`runtime/core.json` 里的 pid 靠进程创建时间防复用：Linux 读 `/proc` 精确到秒、Windows 读 `GetProcessTimes`、macOS 用 `ps` 的 etime 估算（±2 秒），僵尸进程按已退出处理；
- **不做鼠标**：保持键盘唯一路径，避免和终端选中复制冲突；
- **订阅凭据是明文**：与 Clash/Clash Verge 一致，`profiles/` 里就是节点密码，注意文件权限；
- **终端尺寸差异**：少数终端（例如 winpty/旧 conhost 转发）会报出与实际窗口不一致的尺寸，可能出现错位；Windows Terminal、iTerm2、Kitty、Alacritty、GNOME Terminal 均正常。

---

## 十、License

MIT。






















