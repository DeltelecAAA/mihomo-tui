# mihomo-tui

**一个内核在手、终端即客户端的 Clash 客户端 —— 没有 Electron，没有托盘，没有后台服务。**

[![ci](https://github.com/DeltelecAAA/mihomo-tui/actions/workflows/ci.yml/badge.svg)](https://github.com/DeltelecAAA/mihomo-tui/actions/workflows/ci.yml)
[![license](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
![rust](https://img.shields.io/badge/rust-1.85%2B%20%C2%B7%20edition%202024-orange)
![platform](https://img.shields.io/badge/platform-Windows%20%7C%20Linux%20%7C%20macOS-lightgrey)
![i18n](https://img.shields.io/badge/i18n-English%20%7C%20%E7%AE%80%E4%BD%93%E4%B8%AD%E6%96%87%20%7C%20%E6%97%A5%E6%9C%AC%E8%AA%9E-brightgreen)

内核用 [mihomo](https://github.com/MetaCubeX/mihomo)（Clash.Meta），界面用 Rust + [ratatui](https://ratatui.rs)。
单文件二进制，约 22.6k 行 Rust，370 个测试，三平台 CI。**关掉窗口，隧道还在跑。**

```text
 [1 Home]  ·  2 Proxies  ·  3 Profiles  ·  4 Connections  ·  5 Logs  ·  6 Settings
┌ Run ────────────────────────────────────────────────────┐ ┌ Traffic ─────────────────────────────────────────────────┐
│status    running                                        │ │now       ↓ 4.3 MB/s   ↑ 48.0 KB/s                        │
│mode      [rule]  global  direct  (m)                    │ │session   ↓ 9.0 GB · ↑ 240.0 MB · 3 conns · 33.0 MB mem   │
│system    (p) proxy on · 127.0.0.1:7890 (desktop)        │ │down      peak 5.2 MB/s                                   │
│tun       (t) off · needs admin                          │ │⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⢠⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⣠⣾⠀⠀⠀⠀⠀⠀⠀⠀⠀          │
│action    (s) stop · (S) restart                         │ │⠀⠀⠀⠀⠀⠀⠀⠀⠀⣠⣤⣄⡀⠀⠀⠀⠀⠀⠀⠀⢀⣿⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⣼⣿⣿⠀⠀⠀⠀⠀⠀⠀⠀⠀          │
└─────────────────────────────────────────────────────────┘ │⠀⠀⠀⠀⠀⠀⠀⢀⣾⣿⣿⣿⣿⡆⠀⠀⠀⠀⠀⠀⣸⣿⣠⣴⣦⣄⠀⠀⠀⠀⠀⠀⠀⠀⠀⣸⣿⣿⣿⡀⠀⠀⠀⠀⠀⠀⠀⠀          │
┌ Subscription ───────────────────────────────────────────┐ │⠀⠀⠀⠀⢠⠀⢠⣿⣿⣿⣿⣿⣿⡇⠀⠀⠀⠀⠀⢠⣿⣿⣿⣿⣿⣿⣷⡀⠀⠀⠀⠀⠀⠀⢰⣿⣿⣿⣿⣷⡄⠀⠀⠀⠀⠀⠀⡄          │
│profile   机场 A · 专业版 · updated 1h ago               │ │⠀⠀⠀⠀⣼⢀⣾⣿⣿⣿⣿⣿⣿⡇⠀⠀⠀⠀⠀⣼⣿⣿⣿⣿⣿⣿⣿⣷⡄⠀⠀⠀⠀⢀⣿⣿⣿⣿⣿⣿⣿⡄⠀⠀⠀⠀⢠⡇          │
│quota     14.2G / 100G                                   │ │⠀⠀⠀⢀⣿⣼⣿⣿⣿⣿⣿⣿⣿⣧⠀⠀⠀⠀⢰⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⡄⠀⠀⠀⣼⣿⣿⣿⣿⣿⣿⣿⣿⡄⠀⠀⠀⣼⣷          │
│          ━━━━━━─────────────────────────────────── 14.2%│ │⣧⠀⠀⣸⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⡆⠀⠀⠀⣾⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣷⡀⠀⢠⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⡀⠀⢀⣿⣿          │
│expires   2030-03-17 · 1199 days                         │ │⣿⣆⢀⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⡀⠀⢰⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⡇⠀⣾⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣷⠀⣸⣿⣿          │
│action    (u) update · (U) update all                    │ │⣿⣿⣼⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣧⠀⣾⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⡇⢸⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣧⣿⣿⣿          │
└─────────────────────────────────────────────────────────┘ │⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣶⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣇⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿          │
┌ Core Info ──────────────────────────────────────────────┐ │⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿          │
│version   mihomo v1.19.34                                │ │up        peak 354.9 KB/s                                 │
│runtime   up 2h 3m · pid 4242 · 514 rules                │ │⠀⠀⢸⠀⠀⠀⠀⠀⡇⠀⠀⠀⠀⢸⠀⠀⠀⠀⠀⡇⠀⠀⠀⠀⢸⠀⠀⠀⠀⠀⡇⠀⠀⠀⠀⢸⠀⠀⠀⠀⠀⡇⠀⠀⠀⠀⢸⠀          │
│inbound   mixed :7890                                    │ │⠀⠀⣿⠀⠀⠀⠀⢸⡇⠀⠀⠀⠀⣿⠀⠀⠀⠀⢸⡇⠀⠀⠀⠀⣿⠀⠀⠀⠀⢸⡇⠀⠀⠀⠀⣿⠀⠀⠀⠀⢸⡇⠀⠀⠀⠀⣿⠀          │
│api       127.0.0.1:9090                                 │ │⠀⢸⣿⠀⠀⠀⠀⣿⡇⠀⠀⠀⢸⣿⠀⠀⠀⠀⣿⡇⠀⠀⠀⢸⣿⠀⠀⠀⠀⣿⡇⠀⠀⠀⢸⣿⠀⠀⠀⠀⣿⡇⠀⠀⠀⢸⣿⠀          │
│test      https://www.gstatic.com/generate_204           │ │⠀⣿⣿⠀⠀⠀⢸⣿⡇⠀⠀⠀⣿⣿⠀⠀⠀⢸⣿⡇⠀⠀⠀⣿⣿⠀⠀⠀⢸⣿⡇⠀⠀⠀⣿⣿⠀⠀⠀⢸⣿⡇⠀⠀⠀⣿⣿⠀          │
└─────────────────────────────────────────────────────────┘ │⢸⣿⣿⠀⠀⠀⣿⣿⡇⠀⠀⢸⣿⣿⠀⠀⠀⣿⣿⡇⠀⠀⢸⣿⣿⠀⠀⠀⣿⣿⡇⠀⠀⢸⣿⣿⠀⠀⠀⣿⣿⡇⠀⠀⢸⣿⣿⠀          │
┌ Network Info ───────────────────────────────────────────┐ │⣿⣿⣿⠀⠀⢸⣿⣿⡇⠀⠀⣿⣿⣿⠀⠀⢸⣿⣿⡇⠀⠀⣿⣿⣿⠀⠀⢸⣿⣿⡇⠀⠀⣿⣿⣿⠀⠀⢸⣿⣿⡇⠀⠀⣿⣿⣿⠀          │
│egress    108.70.34.33                                   │ │⣿⣿⣿⠀⠀⣾⣿⣿⡇⠀⢰⣿⣿⣿⠀⠀⣾⣿⣿⡇⠀⢰⣿⣿⣿⠀⠀⣾⣿⣿⡇⠀⢰⣿⣿⣿⠀⠀⣾⣿⣿⡇⠀⢰⣿⣿⣿⠀          │
│place     CN · Xianyang, Shaanxi                         │ │⣿⣿⣿⠀⢰⣿⣿⣿⡇⠀⣾⣿⣿⣿⠀⢰⣿⣿⣿⡇⠀⣾⣿⣿⣿⠀⢰⣿⣿⣿⡇⠀⣾⣿⣿⣿⠀⢰⣿⣿⣿⡇⠀⣾⣿⣿⣿⠀          │
│network   AS4134 Chinanet                                │ │⣿⣿⣿⠀⣾⣿⣿⣿⡇⢰⣿⣿⣿⣿⠀⣾⣿⣿⣿⡇⢰⣿⣿⣿⣿⠀⣾⣿⣿⣿⡇⢰⣿⣿⣿⣿⠀⣾⣿⣿⣿⡇⢰⣿⣿⣿⣿⠀          │
│zone      Asia/Shanghai                                  │ │⣿⣿⣿⢰⣿⣿⣿⣿⡇⣾⣿⣿⣿⣿⢰⣿⣿⣿⣿⡇⣾⣿⣿⣿⣿⢰⣿⣿⣿⣿⡇⣾⣿⣿⣿⣿⢰⣿⣿⣿⣿⡇⣾⣿⣿⣿⣿⢰          │
│action    (i) refresh                                    │ │⣿⣿⣿⣾⣿⣿⣿⣿⣷⣿⣿⣿⣿⣿⣾⣿⣿⣿⣿⣷⣿⣿⣿⣿⣿⣾⣿⣿⣿⣿⣷⣿⣿⣿⣿⣿⣾⣿⣿⣿⣿⣷⣿⣿⣿⣿⣿⣾          │
└─────────────────────────────────────────────────────────┘ └──────────────────────────────────────────────────────────┘
j/k scroll   1-6 tabs   ? help   q quit
```

> 只想用？到 [Releases](../../releases) 下载对应平台归档，解压即用。内核 mihomo 需单独准备——缺内核时界面会直接告诉你该放到哪个路径。

---

## 为什么又造一个 Clash 客户端

先把两个成熟项目读了一遍（clashtui、clash-verge-rev），它们的取舍决定了这个项目的形状：

| 关注点 | clashtui | clash-verge-rev | **mihomo-tui** |
| --- | --- | --- | --- |
| 形态 | Rust TUI + 系统服务 | Tauri 桌面 + React | **Rust TUI，内核是它的子进程** |
| 谁启动内核 | TUI 不管，交给 systemd/nssm | Tauri sidecar | **界面自己 spawn，关掉界面它还在** |
| 订阅元数据 | 只存 dtype，流量只活在内存 | 完整持久化 | **完整持久化（流量/到期/更新间隔）** |
| 配置生成 | 选中档 + 深合并 | 12 步管线 | **只接管控制面，其余原样保留** |
| 依赖 | 服务管理器 | WebKit/WebView2 + Node | **一个可执行文件** |

一句话：**桌面客户端有的控制能力，它都有；桌面客户端背的运行时，它一个都没有。**

---

## 特性

### 内核生命周期：关掉窗口，隧道还在

- 内核以 **detach** 方式启动（独立进程组 / `DETACHED_PROCESS`），不是"界面的子进程"
- `runtime/core.json` 记录 `pid` + 进程创建时间 + api + secret + 配置哈希，下次启动**探活接管**，不会起第二个
- 进程创建时间用于防 pid 复用误杀：Linux 读 `/proc` 精确到秒、Windows `GetProcessTimes`、macOS `ps -o etime`
- 接管时从 `GET /configs` 回填 mode / TUN / mixed-port（**以内核为准**），配置漂移在 Home 上提示 `disk newer`
- 停止：自己起的用句柄，接管来的按 pid 终止并等它真的消失；崩溃的只是界面，内核不受影响

### 配置生成：只碰控制面

订阅内容就是配置本体，程序只改它必须改的：

1. 解析订阅 YAML，必须是 mapping（HTML / base64 节点列表会被明确拒绝）
2. `port` / `socks-port` / `redir-port` / `tproxy-port` 与 `mixed-port` 撞车时删掉冲突项（否则内核绑不上）
3. 强制写入 `mixed-port`、`external-controller`、`secret`、`mode`、`log-level`、`allow-lan`
4. **仅在缺失时**补 `unified-delay`、`ipv6`（`follow` 时一个字都不写）、`profile.store-selected`
5. `proxies` / `proxy-providers` / `rules` / `dns` / `tun` / `sniffer` 原样保留

写完 `PUT /configs?force=true` 热加载；失败明确提示"重启内核"，绝不假装成功。

### 启动前把坑填好

- **Geo 数据预取**：解析生成后的配置，只在引用 `GEOIP`/`GEOSITE`/`ASN` 规则且本地缺库时才下载，顺序是 jsDelivr 镜像 → GitHub（内核自己只会走 GitHub，国内常常 30 秒后 `can't initial GeoIP` 退出）
- **端口预检**：spawn 前试绑 `mixed-port` 与 `api-port`，被占用时在界面上说明是哪个端口、去哪改
- **就绪判定**：轮询 `GET /version` 必须 2xx——401 说明端口上蹲着别人的内核，明确说"端口已被占用且拒绝我们的密钥"，而不是误连

### 代理与节点

- 左分组（select / url-test / fallback / balance / relay）、右成员，两栏共享外框
- `o` 三档排序：**订阅原序 / 延迟升序（未测速与超时置底）/ 名称**，切档时光标跟着节点走
- `.` 或 `Space` 一键跳到"正在使用的节点"
- `t` 测当前、`T` 测整组（走 `/group/{name}/delay`，url-test 组用它自己的 URL）；延迟按 快/中/慢/失败 着色
- `/` 过滤（支持中文），四个滚动视图统一保留**四行上下文**

### 订阅

- URL 添加：跟随 302，`content-disposition` 里的文件名直接当名称
- **本地 YAML 导入**：`a` 也能填文件路径（`~` 会展开），校验后复制进 `profiles/`；`u`/`U` 重新读取源文件
- 解析 `subscription-userinfo`（上下行/总量/到期）、`profile-update-interval`、`profile-web-page-url`
- **按机场声明的间隔自动更新**：界面开着时每分钟查一次、一次只下一个，失败按间隔重试而不是每分钟弹一次；daemon 侧每 10 分钟检查，更新后重新生成配置并热重载
- 到期日按 **UTC** 显示：同一份订阅在任何时区都是同一个日期

### 连接与日志

- 实时连接：目标、节点链、命中规则、上下行、存活时间；`x` 关一个、`X` 全关、`o` 换排序、`Enter` 看完整元数据
- 内核 stdout/stderr + 应用事件统一进日志页：级别着色、过滤、暂停跟随、`Enter` 整行展开
- 内核日志写 `logs/core.log`（8 MB 轮转），界面 tail 该文件而不是连 WebSocket

### 系统代理与 TUN

- **系统代理**：Windows 写注册表 + `InternetSetOptionW` 刷新 WinINET 并回读确认；macOS `networksetup` 逐服务设置 + bypass 域；Linux **两层**——桌面层（GNOME `gsettings` / KDE `kioslaverc`）+ 会话层（`environment.d` 标记块 + `runtime/proxy.env`）。界面显示实际生效的层：`on · 127.0.0.1:7890 (session)`
- **代理守卫**：定时检查系统代理是否被别的程序改掉，改了就写回
- **TUN**：先查**内核进程**的权限（Linux 读 `/proc/<pid>/status` 的 capabilities），未提权只提示不动配置；提权后 `PATCH /configs` 并**回读 `tun.enable` 校验**——mihomo 有时接受请求却在内核日志里报设备创建失败

### 三语界面

界面本身支持 **English / 简体中文 / 日本語**，`--lang`、`MIHOMO_TUI_LANG`、`settings.yaml`、系统语言按优先级决定；设置页可运行中切换，立即生效。

```text
 1 主页  ·  2 代理  ·  3 订阅  ·  4 连接  ·  5 日志  ·  [6 设置]            内核运行
┌ 运行 ─────────────────────────────┐ ┌ 流量 ──────────────────────────────┐
│状态      运行中                   │ │当前    ↓ 3.0 MB/s   ↑ 12.0 KB/s    │
│模式      [规则]  全局  直连  (m)  │ │会话    ↓ 900.0 MB · 3 条连接       │
│系统      (p) 代理 关              │ │下行    峰值 3.0 MB/s               │
│TUN       (t) 关 · 需管理员        │ └────────────────────────────────────┘
│操作      (s) 停止 · (S) 重启      │
└───────────────────────────────────┘
Enter 打开   i 解释   h/l 卡片   ? 帮助   q 退出
```

```text
 1 ホーム  ·  [2 プロキシ]  ·  3 購読  ·  4 接続  > コア稼働
│› 言語                   English                                  ?│
│  起動ページ             ホーム                                    │
S コア再起動   Enter 開く   i 説明   ? ヘルプ   q 終了
```

- **488 个键 × 3 种语言**，键集合、占位符、空值由测试强制对齐——漏翻一个键，测试直接红
- 新增语言 = 新增一个 `src/i18n/xx.yaml`，不碰 Rust 代码
- 长文本（设置项的 `i` 解释）按词折行，不是按格硬切

### 选择性可读

- 选中行三重信号：**强调色 + 加粗 + 光标符**；表单行整行上色，列表行只给名称上色
- 语义色不被选中覆盖：节点延迟的绿/黄/红、配额告警色在选中行上**只加粗不换色**
- 只使用 ANSI 命名色，跟随终端配色；**绝不叠加 faint 属性**（深色主题下会把文字压成背景色）
- `NO_COLOR` / `TERM=dumb` / `--no-color` 退回单色 + 符号，`--ascii` 把边框换成 `+ - |`
- 宽度全部按终端 cell 计算：CJK 组名、`⠿` 盲文波形、`‹ ›` `↑ ↓` 在 60 列下都不会撑破边框

---

## 界面

全部帧由 `cargo run --example screenshots` 用**真实渲染器**生成（同一套 widget 与布局），完整输出见 [docs/screenshots.txt](docs/screenshots.txt)。

### 代理

`/` 过滤、`o` 切排序、`.` 跳到当前节点；两栏共享外框，中间只有一条分隔线。

```text
 1 Home  ·  [2 Proxies]  ·  3 Profiles  ·  4 Connections  ·  5 Logs  ·  6 Settings                       CORE RUN · rule
┌ groups ────────────────────────┐ ┌ nodes ────────────────────────────────────────────────────────────────────────────┐
│groups · 5                      │ │节点选择 · select · 6 nodes                                                        │
│› 节点选择               select │ │· ● 香港 01 · 专线 IPLC                                         Vmess     38 ms    │
│  自动选择             url-test │ │    日本 02 · 大阪                                              Trojan    96 ms    │
│  故障转移             fallback │ │    新加坡 03                                                   Hysteria2 512 ms   │
│  负载均衡              balance │ │    DIRECT                                                      Direct    -        │
│  GLOBAL                 select │ │    REJECT                                                      Reject    -        │
└────────────────────────────────┘ └───────────────────────────────────────────────────────────────────────────────────┘
/ filter   Enter select   t test   T test group   m mode   o sort   . current node   ? help   q quit
```

### 订阅

`a` 支持订阅 URL **或本地 YAML 路径**；`u`/`U` 更新，本地档会重新读取源文件。

```text
┌ profiles · 2 subscriptions ──────────────────────────────────────────────────────────────────────────────────────────┐
│     NAME                                                     HOST                 UPDATED    TRAFFIC       EXPIRES   │
│› ●  机场 A · 专业版                                          sub.rmain.example    1h ago     14.2G/100G    2030-03-17│
│     机场 B · 备用                                            sub.rbackup.example  3d ago     1.3G/-        -         │
└ profiles: ~/.config/mihomo-tui/profiles ─────────────────────────────────────────────────────────────────────────────┘
Enter apply   a add   u update   U update all   d delete   ? help   q quit
```

### 连接

```text
┌ connections · 3 active ──────────────────────────────────────────────────────────────────────────────────────────────┐
│sort: time · 3 connections                                                                                            │
│HOST                                                    CHAIN                RULE           UP        DOWN      AGE   │
│api.github.com:443                                      节点选择 → DIRECT    GeoIP          23.4 KB   117.2 KB  42s   │
│rr3---sn-4g5e6nez.googlevideo.com:443                   节点选择 → 香港 01 … MATCH          625.0 KB  9.0 MB    12m   │
│chat.openai.com:443                                     自动选择 → 日本 02 … RuleSet        62.5 KB   410.2 KB  2h    │
└──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────┘
x close   X close all   / filter   o sort   Enter details   ? help   q quit
```

### 日志

状态行左起：`following / paused`、可见区间、总数、新增条数。

```text
┌ logs · 7 retained ───────────────────────────────────────────────────────────────────────────────────────────────────┐
│following · 1-7/7 · total 7 · +0 new                                                                                  │
│  22:00:21 INF app starting ~/.config/mihomo-tui/bin/mihomo                                                           │
│  22:00:21 INF core Start initial configuration in progress                                                           │
│  22:00:21 INF core RESTful API listening at: 127.0.0.1:9090                                                          │
│  22:00:21 WRN core It is recommended to use HTTPS for group.url                                                      │
│> 22:00:21 ERR core [TCP] dial 日本 02 · 大阪 (match RuleSet) failed: i/o timeout                                     │
└ app log: ~/.config/mihomo-tui/logs/app.log ──────────────────────────────────────────────────────────────────────────┘
/ filter   j/k PgUp/Dn move   Enter details   g/G first/tail   f pause/follow   c clear   ? help   q quit
```

### 设置

四张卡片、单列整页滚动。光标停在有解释的行上时行尾出现 `?`，按 **`i`** 打开这一项的完整说明（写到哪里、改了什么、要不要重启），页脚同时出现 `i explain`。

```text
┌ Kernel ──────────────────────────────────────────────────────────────────────────────────────────────────────────────┐
│  core path              (auto)                                                                                       │
│  mixed port             7890 >                                                                                       │
│  api address            127.0.0.1:9090                                                                               │
│  api secret             817••••••                                                                                    │
│  allow lan              off                                                                                          │
│  ipv6                   follow                                                                                       │
│  delay                  on                                                                                           │
│  log level              info                                                                                         │
│  mode                   rule                                                                                         │
│› dns override           off >                                                                                       ?│
└──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────┘
S restart core   Enter open   i explain   h/l card   j/k row   ? help   q quit
```

```text
┌ dns override ────────────────────────────────────────────────────────────┐
│current: off                                                              │
│                                                                          │
│Replace the subscription's dns: block with one built from the details     │
│popup.                                                                    │
│                                                                          │
│Off by default — the author picked those resolvers, and swapping them     │
│changes how every domain resolves. Turn it on when DNS leaks, or when     │
│fake-ip is needed for TUN.                                                │
│                                                                          │
│Needs S.                                                                  │
│ rows 1-10/10 · j/k PgUp/PgDn g/G · Esc                                   │
└──────────────────────────────────────────────────────────────────────────┘
```

编辑文本时**真的把终端光标放到输入位置**（不是画一个假的），下拉列表带标题与强调色边框、被完整夹在视口内。

### 窄终端

72 列时 Home 折成一列并可滚动，代理页退化为单栏：

```text
┌ Run ─────────────────────────────────────────────────────────────────┐
│status    running                                                     │
│mode      [rule]  global  direct  (m)                                 │
│system    (p) proxy on · 127.0.0.1:7890 (desktop)                     │
│tun       (t) off · needs admin                                       │
│action    (s) stop · (S) restart                                      │
└──────────────────────────────────────────────────────────────────────┘
┌ Subscription ────────────────────────────────────────────────────────┐
│profile   机场 A · 专业版 · updated 1h ago                            │
│quota     14.2G / 100G                                                │
│          ━━━━━━━───────────────────────────────────────── 14.2%      │
│expires   2030-03-17 · 1199 days                                      │
└──────────────────────────────────────────────────────────────────────┘
j/k scroll   1-6 tabs   ? help   q quit
```

低于 **60×16** 不再假装能显示，直接给尺寸和出口（`q` 仍可用）：

```text
                 Terminal too small

         needs 60×16 cells · window is 52×14

        resize the window, or press q to quit
```

---

## 安装

### 现成二进制

从 [Releases](../../releases) 下载，解压即用（每个归档都带 `.sha256`）：

| 平台 | 归档 |
| --- | --- |
| Windows 10/11 x64 | `mihomo-tui-vX.Y.Z-x86_64-pc-windows-msvc.zip` |
| Linux x64 | `mihomo-tui-vX.Y.Z-x86_64-unknown-linux-gnu.tar.gz`（glibc ≥ 2.35） |
| Linux arm64 | `mihomo-tui-vX.Y.Z-aarch64-unknown-linux-gnu.tar.gz` |
| macOS Apple Silicon / Intel | `…-aarch64-apple-darwin.tar.gz` / `…-x86_64-apple-darwin.tar.gz` |

```bash
shasum -a 256 -c mihomo-tui-vX.Y.Z-x86_64-unknown-linux-gnu.tar.gz.sha256
xattr -d com.apple.quarantine ./mihomo-tui     # macOS 首次运行（未签名）
```

### 从源码

```bash
git clone https://github.com/DeltelecAAA/mihomo-tui
cd mihomo-tui
cargo build --release        # target/release/mihomo-tui
cargo test                   # 370 个测试；真内核 E2E 默认跳过
```

需要 Rust **1.85+**（edition 2024）。

### 准备内核

按顺序查找，缺了就告诉你确切路径：

1. 设置里的 `core path`
2. `<配置目录>/bin/mihomo`（Windows `mihomo.exe`）
3. `PATH` 里的 `mihomo`

```powershell
New-Item -ItemType Directory -Force "$env:APPDATA\mihomo-tui\bin"
Copy-Item .\mihomo-windows-amd64-compatible.exe "$env:APPDATA\mihomo-tui\bin\mihomo.exe"
```

---

## 快速开始

```text
mihomo-tui                          # 默认配置目录
mihomo-tui --config-dir D:\clash-data
mihomo-tui --lang zh-CN             # 只这次运行用中文
mihomo-tui doctor                   # 环境体检（内核/端口/geo/订阅/API/系统代理）
```

1. `3` 到订阅页，`a`，粘贴链接或填本地 YAML 路径，回车
2. 回车应用；内核没起会自动起来（设置里可关）
3. `1` 回 Home 看状态；`2` 到代理页：`j/k` 选分组，`Enter` 进节点，再 `Enter` 选节点
4. `t` 测当前节点、`T` 测整组；`i` 刷新 Home 的出口 IP
5. `q` 退出（内核在跑会先确认）。默认**内核继续运行**，下次打开显示 `pid … · started earlier` 并接管

---

## 键位

| 范围 | 键 | 作用 |
| --- | --- | --- |
| 全局 | `1`–`6` | 跳到页签 |
| | `[` `]` | 上一个 / 下一个页签 |
| | `m` / `M` | 循环切换模式 / 从列表里挑 |
| | `p` | 开关系统代理 |
| | `s` / `S` | 启动停止内核 / 重启内核 |
| | `r` | 刷新当前页 |
| | `?` | 帮助（七个分区的完整键表） |
| | `q` / `Ctrl+C` | 退出 |
| 主页 | `j k` `g G` `PgUp/PgDn` `Ctrl+d/u` | 滚动 / 首尾 / 翻页 |
| | `t` / `i` | 开关 TUN / 刷新出口 IP |
| | `u` / `U` | 更新选中 / 全部订阅 |
| 代理 | `j k ↑ ↓` `g G` `Ctrl+d/u` | 移动 / 首尾 / 翻十行 |
| | `Enter` `l` `h` `Tab` | 进入节点栏 / 返回分组栏 / 换焦点 |
| | `t` / `T` | 测当前 / 测整组 |
| | `o` | 排序：原序 → 延迟 → 名称 |
| | `.` `Space` | 跳到正在使用的节点 |
| | `/` | 过滤节点，`Esc` 清空 |
| 订阅 | `Enter` `a` `u` `U` `d` `R` | 应用 / 新增（URL 或路径）/ 更新 / 全部更新 / 删除 / 重命名 |
| 连接 | `x` `X` `o` `Enter` `/` | 关闭 / 全关 / 换排序 / 详情 / 过滤 |
| 日志 | `j k g G` `PgUp/PgDn` `f` `c` `/` `Enter` | 移动 / 跟随暂停 / 清空 / 过滤 / 整行展开 |
| 设置 | `h l` `Tab` | 换卡片 |
| | `j k` `g G` | 选行 / 首尾（末行继续 `j` 会进入下一张卡） |
| | `Enter` | 打开、编辑或就地切换 |
| | `i` | 解释光标所在的行（行尾带 `?` 的） |
| | `Esc` | 关闭弹层或选项列表；**设置页的 `Esc` 永不退出** |
| 输入框 | `Enter` `Esc` `Ctrl+U` `Ctrl+W` | 确认 / 取消 / 清到行首 / 删词 |

**粘贴**开启终端括号粘贴：整段文本作为一次输入插入，含换行也不会被当成 `Enter` 提交。

---

## 配置

```text
<配置目录>/
├── settings.yaml          设置
├── profiles.yaml          订阅索引（名称/URL/时间/流量/到期/更新间隔）
├── profiles/<uid>.yaml    订阅原始内容（Clash YAML，原样保存）
├── runtime/
│   ├── config.yaml        由订阅 + 设置生成（每次应用都会重写）
│   └── core.json          内核归属记录（pid/创建时间/api/secret/配置哈希）
├── logs/
│   ├── app.log            应用日志（tracing，UTF-8，无 ANSI）
│   └── core.log           内核日志（8 MB 轮转）
└── bin/mihomo             可选：内核放这里就不用配 PATH
```

配置目录优先级：`--config-dir` > `MIHOMO_TUI_CONFIG_DIR` > 平台默认
（Windows `%APPDATA%\mihomo-tui`；macOS `~/Library/Application Support/mihomo-tui`；其他 `$XDG_CONFIG_HOME/mihomo-tui`）。

```yaml
core_path: null                 # null = 自动查找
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
download_via_core: false        # true = 用本机 mixed 端口下载订阅
auto_start_core: true
stop_core_on_exit: false        # false = 关界面后内核继续跑
unified_delay: true
tun: false
ip_lookup: true
ip_lookup_url: https://ipinfo.io/json
ipv6: null                      # null = 跟随订阅；true/false = 强制
language: ""                    # "" = 跟随系统；en / zh-CN / ja
start_tab: home                 # 页签 id，不是标题（标题会被翻译）
```

> `ipv6: null` 意味着**不写这个键**。早期版本无条件写 `false`，会把订阅里主动开启的 IPv6 悄悄关掉。

---

## 工作原理

```text
main ── clap ── Paths / Settings / ProfileStore
  │
  ├── ui (ratatui)  ← App（状态机） ← Event ←┐
  │        │                                  │
  │        └──── Command ────► Controller ────┘
  │                              │
  │                              ├── Api（mihomo REST，reqwest/rustls）
  │                              ├── CoreProcess（detach 子进程 + 日志泵）
  │                              ├── ProfileStore（索引 + YAML 文件）
  │                              └── runtime_config / subscription / system_proxy
  └── tui（终端生命周期、按键线程、事件循环、尺寸检测）
```

- **MVU**：`App::update(Event) -> Vec<Command>` 是纯状态机，不碰网络与磁盘，所以 336 个单测能用合成事件跑
- **不阻塞**：所有 I/O 在 controller 的独立任务里，结果以 `Event` 回来；内核或订阅再慢也不会卡住按键
- **按需重绘**：流量事件（1 Hz）与内核日志只重绘它们所在的页；突发事件合并成一帧
- **终端生命周期**：raw mode / alternate screen / UTF-8 代码页 / 括号粘贴全部成对进入与恢复，`SIGTERM`/`SIGHUP` 也先恢复终端再退出

### 用到的 mihomo API

| 方法 | 路径 | 用途 |
| --- | --- | --- |
| GET | `/version` | 就绪探测、内核版本 |
| GET | `/proxies` `/providers/proxies` | 分组与节点 |
| PUT | `/proxies/{group}` | 选择节点（20s 超时，兼容内核健康检查） |
| GET | `/proxies/{name}/delay` | 单节点测速 |
| GET | `/providers/proxies/{p}/{n}/healthcheck` | provider 节点测速兜底 |
| GET | `/group/{name}/delay` | 整组测速 |
| PATCH | `/configs` | 切模式、切 TUN |
| PUT | `/configs?force=true` | 热加载生成的配置 |
| GET / DELETE | `/connections[/{id}]` | 连接列表与关闭 |

所有路径段走 `reqwest::Url` 编码，中文/空格/斜杠的组名不会拼错。

---

## 多语言

```text
src/i18n/
├── mod.rs        t / t_args / t_count / canonical / resolve / set_lang
├── en.yaml       488 个键（基准）
├── zh-CN.yaml    简体中文
└── ja.yaml       日本語
```

- 目录用 `include_str!` **编译期嵌入**，`serde_yaml_ng` 解析一次，零运行时 I/O，零新增依赖
- 缺键回退英文，再回退键名，并只记一次 `warn!`——缺翻译在截图里一眼能看出来
- 复数（`2 个节点`）、相对时间（`3 分钟前`）、占位符 `{n}` `{name}` 都有测试守着
- 测试里语言是 **thread-local**：并行跑测试时切语言不会污染别的断言
- 加一种语言 = 加一个 YAML + `CATALOGS` 一行；键集合不一致、占位符被吃掉、文本为空，测试立即报错

**有意保持英文**：`tracing` 日志（`logs/app.log`）、`doctor` 的路径/端口/版本、`--help` 的参数名——它们是排查和贴 issue 的共同语言。

---

## 质量

```text
336 单元测试   配置生成、订阅解析、内核归属、日志 tail、i18n、文本宽度、设置校验……
29  整帧测试   六个页签 × 多个尺寸，断言文本、边框、着色与截断
4   ANSI 流测试 直接检查转义序列：彩色模式不得出现 faint、单色模式不得出现颜色码
1   端到端测试  真内核：起内核 → 读分组 → 选节点 → 测速 → 切模式 → 加订阅 → 热加载 → 停内核
```

CI（Ubuntu / Windows / macOS × 三平台）：

```text
cargo fmt --all --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
cargo build --release --locked
```

跨平台代码是真被编到的：`#[cfg(target_os = "macos")]` 里的 `networksetup` 分支、Linux 的 capabilities 读取、Windows 的注册表 + WinINET，都在各自 runner 上编译并跑测试。日期一律 UTC 渲染，所以任何时区结果一致。

---

## 已知限制

- **不做鼠标**：保持键盘唯一路径，避免和终端原生选中/滚动回看冲突。方案（含代价与分期）已写在 [docs/mihomo-tui-mouse-plan.md](docs/mihomo-tui-mouse-plan.md)
- **没有"只复制文字"**：终端选区是格子级的，拖选必然带上边框与补白；绕过它的两条路（接管鼠标 / 整行复制键）在同上的方案里
- **TUN 需要管理员权限**：Windows 还需 `wintun.dll` 与内核同目录；Linux 认 root 或 `setcap cap_net_admin,cap_net_raw+ep`；macOS 需 `sudo`
- **出口 IP 依赖第三方服务**：默认 `ipinfo.io`，请求经本机代理发出；可关或换地址
- **订阅凭据是明文**：与 Clash / Clash Verge 一致，`profiles/` 里就是节点密码，注意文件权限
- **不做单实例锁**：第二个进程按 `core.json` 接管同一个内核；没有记录的陌生内核只能只读接管
- **界面视图状态不持久化**：页签、光标、过滤条件重开回默认（代理状态由内核持有，不受影响）
- **极少数终端**（winpty / 旧 conhost 转发）报出的尺寸与实际窗口不符，可能错位；Windows Terminal、iTerm2、Kitty、Alacritty、GNOME Terminal 均正常

---

## 文档

| 文档 | 内容 |
| --- | --- |
| [docs/AUTOSTART.md](docs/AUTOSTART.md) | 开机自启：systemd user unit / Windows 计划任务 / launchd，`daemon` 子命令的退出码契约 |
| [docs/LINUX-TESTING.md](docs/LINUX-TESTING.md) | Linux 上逐项验证系统代理、TUN、内核接管 |
| [docs/RELEASING.md](docs/RELEASING.md) | 打包脚本、CI 矩阵、发布检查清单 |
| [docs/screenshots.txt](docs/screenshots.txt) | 全部界面帧（由示例程序生成） |
| [docs/mihomo-tui-analysis.md](docs/mihomo-tui-analysis.md) | 代码结构 / 业务逻辑 / UI 的完整评审 |
| [docs/mihomo-tui-fix-plan.md](docs/mihomo-tui-fix-plan.md) | 评审问题的修复计划与实施记录 |
| [docs/mihomo-tui-i18n-plan.md](docs/mihomo-tui-i18n-plan.md) | 多语言方案与落地状态 |
| [docs/mihomo-tui-mouse-plan.md](docs/mihomo-tui-mouse-plan.md) | 鼠标适配方案（未实施） |

---

## License

MIT。mihomo 内核由 [MetaCubeX/mihomo](https://github.com/MetaCubeX/mihomo) 提供，遵循其自身许可。
