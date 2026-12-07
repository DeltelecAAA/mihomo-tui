# mihomo-tui

[简体中文](README.md) · **English** · [日本語](README.ja.md)

**A Clash client where the core is the one in charge and the terminal is the whole client — no Electron, no tray, no background service.**

[![ci](https://github.com/DeltelecAAA/mihomo-tui/actions/workflows/ci.yml/badge.svg)](https://github.com/DeltelecAAA/mihomo-tui/actions/workflows/ci.yml)
[![license](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
![rust](https://img.shields.io/badge/rust-1.85%2B%20%C2%B7%20edition%202024-orange)
![platform](https://img.shields.io/badge/platform-Windows%20%7C%20Linux%20%7C%20macOS-lightgrey)
![i18n](https://img.shields.io/badge/i18n-English%20%7C%20%E7%AE%80%E4%BD%93%E4%B8%AD%E6%96%87%20%7C%20%E6%97%A5%E6%9C%AC%E8%AA%9E-brightgreen)

The core is [mihomo](https://github.com/MetaCubeX/mihomo) (Clash.Meta); the interface is Rust + [ratatui](https://ratatui.rs).
One binary, ~22.6k lines of Rust, 370 tests, CI on three platforms. **Close the window and the tunnel keeps running.**

```text
 [1 Home]  ·  2 Proxies  ·  3 Profiles  ·  4 Connections  ·  5 Logs  ·  6 Settings
┌ Run ────────────────────────────────────────────────────┐ ┌ Traffic ─────────────────────────────────────────────────┐
│status    running                                        │ │now       ↓ 4.3 MB/s   ↑ 48.0 KB/s                        │
│mode      [rule]  global  direct  (m)                    │ │session   ↓ 9.0 GB · ↑ 240.0 MB · 3 conns · 33.0 MB mem   │
│system    (p) proxy on · 127.0.0.1:7890 (desktop)        │ │down      peak 5.2 MB/s                                   │
│tun       (t) off · needs admin                          │ │⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⢠⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⣠⣾⠀⠀⠀⠀⠀⠀⠀⠀⠀                     │
│action    (s) stop · (S) restart                         │ │⠀⠀⠀⠀⠀⠀⣠⣤⣄⡀⠀⠀⠀⠀⠀⠀⠀⢀⣿⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⣼⣿⣿⠀⠀⠀⠀⠀⠀⠀⠀⠀                     │
├ Subscription ───────────────────────────────────────────┤ │⠀⠀⠀⠀⢀⣾⣿⣿⣿⣿⡆⠀⠀⠀⠀⠀⠀⣸⣿⣠⣴⣦⣄⠀⠀⠀⠀⠀⠀⠀⠀⠀⣸⣿⣿⣿⡀⠀⠀⠀⠀⠀⠀⠀⠀                     │
│profile   机场 A · 专业版 · updated 1h ago               │ │⠀⠀⢠⠀⢠⣿⣿⣿⣿⣿⣿⡇⠀⠀⠀⠀⠀⢠⣿⣿⣿⣿⣿⣿⣷⡀⠀⠀⠀⠀⠀⠀⢰⣿⣿⣿⣿⣷⡄⠀⠀⠀⠀⠀⠀⡄                     │
│quota     14.2G / 100G                                   │ │⠀⠀⣼⢀⣾⣿⣿⣿⣿⣿⣿⡇⠀⠀⠀⠀⠀⣼⣿⣿⣿⣿⣿⣿⣿⣷⡄⠀⠀⠀⠀⢀⣿⣿⣿⣿⣿⣿⣿⡄⠀⠀⠀⠀⢠⡇                     │
│          ━━━━━━─────────────────────────────────── 14.2%│ │⠀⠀⢀⣿⣼⣿⣿⣿⣿⣿⣿⣿⣧⠀⠀⠀⠀⢰⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⡄⠀⠀⠀⣼⣿⣿⣿⣿⣿⣿⣿⣿⡄⠀⠀⠀⣼⣷                     │
│expires   2030-03-17 · 1199 days                         │ │⣧⠀⠀⣸⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⡆⠀⠀⠀⣾⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣷⡀⠀⢠⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⡀⠀⢀⣿⣿                     │
│action    (u) update · (U) update all                    │ │⣿⣆⢀⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⡀⠀⢰⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⡇⠀⣾⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣷⠀⣸⣿⣿                     │
├ Core Info ──────────────────────────────────────────────┤ │⣿⣿⣼⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣧⠀⣾⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⡇⢸⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣧⣿⣿⣿                     │
│version   mihomo v1.19.34                                │ │⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣶⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣇⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿                     │
│runtime   up 2h 3m · pid 4242 · 514 rules                │ │up        peak 354.9 KB/s                                 │
│inbound   mixed :7890                                    │ │⠀⠀⢸⠀⠀⠀⠀⠀⡇⠀⠀⠀⠀⢸⠀⠀⠀⠀⠀⡇⠀⠀⠀⠀⢸⠀⠀⠀⠀⠀⡇⠀⠀⠀⠀⢸⠀⠀⠀⠀⠀⡇⠀⠀⠀⠀⢸⠀                     │
│api       127.0.0.1:9090                                 │ │⠀⠀⣿⠀⠀⠀⠀⢸⡇⠀⠀⠀⠀⣿⠀⠀⠀⠀⢸⡇⠀⠀⠀⠀⣿⠀⠀⠀⠀⢸⡇⠀⠀⠀⠀⣿⠀⠀⠀⠀⢸⡇⠀⠀⠀⠀⣿⠀                     │
│test      https://www.gstatic.com/generate_204           │ │⠀⢸⣿⠀⠀⠀⠀⣿⡇⠀⠀⠀⢸⣿⠀⠀⠀⠀⣿⡇⠀⠀⠀⢸⣿⠀⠀⠀⠀⣿⡇⠀⠀⠀⢸⣿⠀⠀⠀⣿⡇⠀⠀⠀⢸⣿⠀                     │
├ Network Info ───────────────────────────────────────────┤ │⠀⣿⣿⠀⠀⠀⢸⣿⡇⠀⠀⠀⣿⣿⠀⠀⠀⢸⣿⡇⠀⠀⠀⣿⣿⠀⠀⠀⢸⣿⡇⠀⠀⠀⣿⣿⠀⠀⠀⢸⣿⡇⠀⠀⠀⣿⣿⠀                     │
│egress    108.70.34.33                                   │ │⢸⣿⣿⠀⠀⠀⣿⣿⡇⠀⠀⢸⣿⣿⠀⠀⠀⣿⣿⡇⠀⠀⢸⣿⣿⠀⠀⠀⣿⣿⡇⠀⠀⢸⣿⣿⠀⠀⠀⣿⣿⡇⠀⠀⢸⣿⣿⠀                     │
│place     CN · Xianyang, Shaanxi                         │ │⣿⣿⣿⠀⠀⢸⣿⣿⡇⠀⠀⣿⣿⣿⠀⠀⢸⣿⣿⡇⠀⠀⣿⣿⣿⠀⠀⢸⣿⣿⡇⠀⠀⣿⣿⣿⠀⠀⢸⣿⣿⡇⠀⠀⣿⣿⣿⠀                     │
│network   AS4134 Chinanet                                │ │⣿⣿⣿⠀⠀⣾⣿⣿⡇⠀⢰⣿⣿⣿⠀⠀⣾⣿⣿⡇⠀⢰⣿⣿⣿⠀⠀⣾⣿⣿⡇⠀⢰⣿⣿⣿⠀⠀⣾⣿⣿⡇⠀⢰⣿⣿⣿⠀                     │
│zone      Asia/Shanghai                                  │ │⣿⣿⣿⠀⢰⣿⣿⣿⡇⠀⣾⣿⣿⣿⠀⢰⣿⣿⣿⡇⠀⣾⣿⣿⣿⠀⢰⣿⣿⣿⡇⠀⣾⣿⣿⣿⠀⢰⣿⣿⣿⡇⠀⣾⣿⣿⣿⠀                     │
│action    (i) refresh                                    │ │⣿⣿⣿⠀⣾⣿⣿⣿⡇⢰⣿⣿⣿⣿⠀⣾⣿⣿⣿⡇⢰⣿⣿⣿⣿⠀⣾⣿⣿⣿⡇⢰⣿⣿⣿⣿⠀⣾⣿⣿⣿⡇⢰⣿⣿⣿⣿⠀                     │
└─────────────────────────────────────────────────────────┘ └──────────────────────────────────────────────────────────┘
j/k scroll   1-6 tabs   ? help   q quit
```

> Just want to use it? Grab the archive for your platform from [Releases](../../releases). The mihomo core has to be supplied separately — when it is missing, the interface tells you exactly where to put it.

---

## Three decisions that are not negotiable

**① The core does not belong to the interface.**
It is spawned detached (its own process group / `DETACHED_PROCESS`), and `runtime/core.json` records the pid, the process creation time, the API address, the secret and a hash of the config. The next launch probes it and adopts it instead of starting a second one; the interface can crash or be closed and the tunnel stays up.

**② Only the control plane is touched.**
The subscription YAML *is* the config. Only `mixed-port` / `external-controller` / `secret` / `mode` / `log-level` / `allow-lan` are written, conflicting port keys are dropped, and everything else — `proxies`, `rules`, `dns`, `tun`, `sniffer` — is preserved byte for byte. Changing a port must not break your routing rules.

**③ One executable.**
No WebView, no tray, no resident service, no Node runtime. `cargo build --release` produces a single binary you can copy to any machine of the same architecture.

---

## Features

### Proxies

- Groups on the left (select / url-test / fallback / balance / relay), members on the right, one shared frame with a single divider
- `o` cycles three orders: **as listed / fastest first (untested and timed out at the bottom) / by name**. The cursor follows the *node*, not the row number
- `.` or `Space` jumps straight to the node the group is currently using
- `t` tests the cursor, `T` tests the whole group (via `/group/{name}/delay`; a url-test group uses its own URL), latency coloured fast / medium / slow / failed
- `/` filters (CJK included); all four scrolling views keep **four rows of context**, so the cursor never sits on the viewport edge

### Subscriptions

- Add by URL: follows 302s and takes the name from `content-disposition`
- **Local YAML import**: `a` also accepts a file path (`~` is expanded); the file is validated and copied into `profiles/`, and `u` / `U` re-read the source
- Parses `subscription-userinfo` (up / down / total / expiry), `profile-update-interval`, `profile-web-page-url`
- **Automatic updates on the interval the provider declares**: while the interface is open it checks once a minute and starts one download at a time, retrying at the next interval rather than notifying every minute; the daemon checks every ten minutes and regenerates the config plus hot-reloads the core
- Expiry is rendered in **UTC**, so the same subscription shows the same date in every timezone

### Connections and logs

- Live connections: target, chain, matched rule, up / down, age; `x` closes one, `X` closes all, `o` changes the order, `Enter` shows the full metadata
- Core stdout/stderr and app events land in one log page: level colours, filtering, pause-follow, `Enter` expands a line in full
- Core output goes to `logs/core.log` (rotated at 8 MB) and the interface tails that file instead of adding a WebSocket dependency

### Pits filled in before they are hit

- **Geo data prefetch**: the generated config is parsed, and the databases are downloaded only when the config references `GEOIP` / `GEOSITE` / `ASN` rules and the files are missing — jsDelivr mirror first, GitHub second (the core itself only tries GitHub, which is why it often exits with `can't initial GeoIP` after 30 seconds on a slow network)
- **Port precheck**: `mixed-port` and `api-port` are test-bound before spawning; if one is taken the interface says which port and where to change it
- **Readiness**: polling `GET /version` has to answer 2xx. A 401 means someone else's core is sitting on that port, and the interface says exactly that instead of connecting to it

### System proxy and TUN

- **System proxy**: Windows writes the registry, refreshes WinINET via `InternetSetOptionW` and reads it back to confirm; macOS uses `networksetup` per service plus the bypass domains; Linux has **two layers** — desktop (GNOME `gsettings` / KDE `kioslaverc`) and session (`environment.d` block + `runtime/proxy.env`). The view shows which layer actually took effect: `on · 127.0.0.1:7890 (session)`
- **Proxy guard**: periodically checks whether another program changed the system proxy and puts it back
- **TUN**: the privileges of the **core process** are checked first (Linux reads the capabilities out of `/proc/<pid>/status`); without them it explains instead of touching the config. When allowed, it `PATCH`es `/configs` and then **reads `tun.enable` back** — mihomo sometimes accepts the request and fails to create the device in its own log

### Three languages

The interface itself speaks **English / 简体中文 / 日本語**: `--lang` > `MIHOMO_TUI_LANG` > `language` in `settings.yaml` > the system locale. The settings page switches at runtime and takes effect immediately.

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

- **488 keys × 3 languages**, with key parity, placeholders and blank values enforced by tests — a missing key fails the build, it does not render as an empty row
- Adding a language is one file: `src/i18n/xx.yaml`. No Rust changes
- Long text (the `i` explanations) wraps between words, not in the middle of one

### Legibility

- A selected row carries three signals at once: **accent colour, weight, cursor glyph**. Form rows colour the whole row; list rows colour only the name
- Semantic colours survive selection: latency green / yellow / red and quota warnings on the selected row are **bolded, never repainted**
- ANSI named colours only, so the terminal's own theme wins, and **never the faint attribute** on top of a dark grey (that is how text disappears on dark themes)
- `NO_COLOR` / `TERM=dumb` / `--no-color` fall back to monochrome plus symbols; `--ascii` swaps the borders for `+ - |`
- Every width is measured in terminal cells: CJK group names, braille charts, `‹ ›` and `↑ ↓` never break a border at 60 columns

---

## Screens

Every frame below is produced by `cargo run --example screenshots` through the **real renderer** (same widgets, same layout). The full set is in [docs/screenshots.txt](docs/screenshots.txt).

### Proxies

`/` filters, `o` reorders, `.` jumps to the node in use; both panes share one frame with a single divider.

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

### Subscriptions

`a` takes a subscription URL **or the path of a local YAML file**; `u` / `U` update, and a local file is re-read from its source.

```text
┌ profiles · 2 subscriptions ──────────────────────────────────────────────────────────────────────────────────────────┐
│     NAME                                                     HOST                 UPDATED    TRAFFIC       EXPIRES   │
│› ●  机场 A · 专业版                                          sub.rmain.example    1h ago     14.2G/100G    2030-03-17│
│     机场 B · 备用                                            sub.rbackup.example  3d ago     1.3G/-        -         │
└ profiles: ~/.config/mihomo-tui/profiles ─────────────────────────────────────────────────────────────────────────────┘
Enter apply   a add   u update   U update all   d delete   ? help   q quit
```

### Connections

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

### Logs

The status row reads: `following / paused`, the visible range, the total, and how many lines arrived since.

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

### Settings

Four cards, one column, the whole page scrolls. When the cursor lands on a row that has an explanation, a `?` appears at its end and **`i`** opens the full text (where the value goes, what changes, whether a restart is needed); the footer advertises `i explain` at the same time.

```text
┌ Kernel ──────────────────────────────────────────────────────────────────────────────────────────────────────────────┐
│  core path              (auto)                                                                                       │
│  mixed port             7890 >                                                                                       │
│  api address            127.0.0.1:9090                                                                               │
│  api secret             817••••••                                                                                    │
│  allow lan              off                                                                                          │
│  ipv6                   follow                                                                                       │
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

Editing text puts the **real terminal cursor** at the insertion point rather than drawing a fake one; dropdowns carry a title and an accent border and are kept fully inside the viewport.

### Narrow terminals

At 72 columns Home folds into one scrollable column and Proxies becomes a single pane:

```text
┌ Run ─────────────────────────────────────────────────────────────────┐
│status    running                                                     │
│mode      [rule]  global  direct  (m)                                 │
│system    (p) proxy on · 127.0.0.1:7890 (desktop)                     │
│tun       (t) off · needs admin                                       │
│action    (s) stop · (S) restart                                      │
├ Subscription ────────────────────────────────────────────────────────┤
│profile   机场 A · 专业版 · updated 1h ago                            │
│quota     14.2G / 100G                                                │
│          ━━━━━━━───────────────────────────────────────── 14.2%      │
│expires   2030-03-17 · 1199 days                                      │
└──────────────────────────────────────────────────────────────────────┘
j/k scroll   1-6 tabs   ? help   q quit
```

Below **60×16** it stops pretending and states the size and the way out (`q` still works):

```text
                 Terminal too small

         needs 60×16 cells · window is 52×14

        resize the window, or press q to quit
```

---

## Install

### Prebuilt binaries

Download from [Releases](../../releases) and unpack (every archive ships a `.sha256`):

| Platform | Archive |
| --- | --- |
| Windows 10/11 x64 | `mihomo-tui-vX.Y.Z-x86_64-pc-windows-msvc.zip` |
| Linux x64 | `mihomo-tui-vX.Y.Z-x86_64-unknown-linux-gnu.tar.gz` (glibc ≥ 2.35) |
| Linux arm64 | `mihomo-tui-vX.Y.Z-aarch64-unknown-linux-gnu.tar.gz` |
| macOS Apple Silicon / Intel | `…-aarch64-apple-darwin.tar.gz` / `…-x86_64-apple-darwin.tar.gz` |

```bash
shasum -a 256 -c mihomo-tui-vX.Y.Z-x86_64-unknown-linux-gnu.tar.gz.sha256
xattr -d com.apple.quarantine ./mihomo-tui     # macOS, first run (unsigned)
```

### From source

```bash
git clone https://github.com/DeltelecAAA/mihomo-tui
cd mihomo-tui
cargo build --release        # target/release/mihomo-tui
cargo test                   # 370 tests; the real-core E2E test is skipped by default
```

Requires Rust **1.85+** (edition 2024).

### Getting the core

Searched in this order, and the interface prints the exact path it expected when none is found:

1. `core path` in the settings
2. `<config dir>/bin/mihomo` (`mihomo.exe` on Windows)
3. `mihomo` on `PATH`

```powershell
New-Item -ItemType Directory -Force "$env:APPDATA\mihomo-tui\bin"
Copy-Item .\mihomo-windows-amd64-compatible.exe "$env:APPDATA\mihomo-tui\bin\mihomo.exe"
```

---

## Quick start

```text
mihomo-tui                          # default config directory
mihomo-tui --config-dir D:\clash-data
mihomo-tui --lang en                # English for this run only
mihomo-tui doctor                   # environment check (core/ports/geo/subscriptions/API/system proxy)
```

1. `3` for Subscriptions, `a`, paste a URL or type a local YAML path, Enter
2. Enter applies it; the core starts on its own if it is not running (configurable)
3. `1` back to Home for the state; `2` for Proxies: `j/k` picks a group, `Enter` enters it, `Enter` again selects a node
4. `t` tests the cursor, `T` the whole group; `i` refreshes the egress IP on Home
5. `q` quits (it asks first while the core runs). By default the **core keeps running**: the next launch shows `pid … · started earlier` and adopts it

---

## Keys

| Scope | Keys | Action |
| --- | --- | --- |
| Global | `1`–`6` | jump to a tab |
| | `[` `]` | previous / next tab |
| | `m` / `M` | cycle the mode / pick one from a list |
| | `p` | toggle the system proxy |
| | `s` / `S` | start-stop the core / restart it |
| | `r` | refresh the current tab |
| | `?` | help (the full keymap in seven sections) |
| | `q` / `Ctrl+C` | quit |
| Home | `j k` `g G` `PgUp/PgDn` `Ctrl+d/u` | scroll / first-last / page |
| | `t` / `i` | toggle TUN / refresh the egress IP |
| | `u` / `U` | update the selected / every subscription |
| Proxies | `j k ↑ ↓` `g G` `Ctrl+d/u` | move / first-last / ten rows |
| | `Enter` `l` `h` `Tab` | enter the node pane / back to groups / move focus |
| | `t` / `T` | test the cursor / the whole group |
| | `o` | order: listed → delay → name |
| | `.` `Space` | jump to the node in use |
| | `/` | filter nodes, `Esc` clears |
| Subscriptions | `Enter` `a` `u` `U` `d` `R` | apply / add (URL or path) / update / update all / delete / rename |
| Connections | `x` `X` `o` `Enter` `/` | close / close all / reorder / details / filter |
| Logs | `j k g G` `PgUp/PgDn` `f` `c` `/` `Enter` | move / pause-follow / clear / filter / expand |
| Settings | `h l` `Tab` | previous / next card |
| | `j k` `g G` | move between rows / first-last (`j` on the last row enters the next card) |
| | `Enter` | open, edit or toggle in place |
| | `i` | explain the row under the cursor (the ones ending in `?`) |
| | `Esc` | close a popup or its option list; **`Esc` never quits from Settings** |
| Input | `Enter` `Esc` `Ctrl+U` `Ctrl+W` | confirm / cancel / delete to start / delete a word |

**Paste** uses bracketed paste: a pasted block is inserted as text, and a newline inside it is never treated as `Enter`.

---

## Files and settings

```text
<config dir>/
├── settings.yaml          settings
├── profiles.yaml          subscription index (name/URL/time/traffic/expiry/interval)
├── profiles/<uid>.yaml    the subscription body, stored as received (Clash YAML)
├── runtime/
│   ├── config.yaml        generated from subscription + settings, rewritten on every apply
│   └── core.json          ownership record (pid/creation time/api/secret/config hash)
├── logs/
│   ├── app.log            app log (tracing, UTF-8, no ANSI)
│   └── core.log           core log (rotated at 8 MB)
└── bin/mihomo             optional: keeps the core off your PATH
```

Config directory precedence: `--config-dir` > `MIHOMO_TUI_CONFIG_DIR` > **portable marker** > the platform default
(`%APPDATA%\mihomo-tui` on Windows, `~/Library/Application Support/mihomo-tui` on macOS, `$XDG_CONFIG_HOME/mihomo-tui` otherwise).

**Portable mode**: drop an empty file named `portable` (`portable.txt` works too) next to the binary and the config lives in `data/` beside it instead of `%APPDATA%`. Unpack and run, delete `data/` to reset — handy on a USB stick or for an isolated test.

```yaml
core_path: null                 # null = look it up
mixed_port: 7890
api_host: 127.0.0.1
api_port: 9090
secret: <16 random hex characters>
mode: rule
log_level: info
allow_lan: false
test_url: https://www.gstatic.com/generate_204
test_timeout_ms: 5000
subscription_ua: clash.meta/v1.19.34
download_via_core: false        # true = fetch subscriptions through the local mixed port
auto_start_core: true
stop_core_on_exit: false        # false = the core outlives the interface
unified_delay: true
tun: false
ip_lookup: true
ip_lookup_url: https://ipinfo.io/json
ipv6: null                      # null = follow the subscription; true/false = force
language: ""                    # "" = follow the system; en / zh-CN / ja
mouse: false                    # mouse reporting; the terminal stops selecting/scrolling itself
start_tab: home                 # a tab id, never a translated title
```

> `ipv6: null` means the key is **not written at all**. Earlier versions always wrote `false`, which silently switched off IPv6 for subscriptions that had deliberately enabled it.

---

## How it works

```text
main ── clap ── Paths / Settings / ProfileStore
  │
  ├── ui (ratatui)  ← App (state machine) ← Event ←┐
  │        │                                        │
  │        └──── Command ────► Controller ──────────┘
  │                              │
  │                              ├── Api (mihomo REST, reqwest/rustls)
  │                              ├── CoreProcess (detached child + log pump)
  │                              ├── ProfileStore (index + YAML files)
  │                              └── runtime_config / subscription / system_proxy
  └── tui (terminal lifecycle, key thread, event loop, size detection)
```

- **MVU**: `App::update(Event) -> Vec<Command>` is a pure state machine with no network or disk access, which is why 336 unit tests can drive it with synthetic events
- **Non-blocking**: all I/O lives in the controller's own tasks and comes back as `Event`s, so a slow core or a slow provider never freezes the keys
- **On-demand redraw**: 1 Hz traffic and core log lines only repaint the page they belong to; bursts are coalesced into one frame
- **Terminal lifecycle**: raw mode, alternate screen, the UTF-8 code page and bracketed paste are entered and restored in pairs, and `SIGTERM` / `SIGHUP` restore the terminal before exiting

### mihomo API used

| Method | Path | Purpose |
| --- | --- | --- |
| GET | `/version` | readiness probe, core version |
| GET | `/proxies` `/providers/proxies` | groups and nodes |
| PUT | `/proxies/{group}` | select a node (20 s timeout, tolerates the core's health check) |
| GET | `/proxies/{name}/delay` | single-node latency |
| GET | `/providers/proxies/{p}/{n}/healthcheck` | latency for provider nodes |
| GET | `/group/{name}/delay` | whole-group latency |
| PATCH | `/configs` | switch mode, switch TUN |
| PUT | `/configs?force=true` | hot-reload the generated config |
| GET / DELETE | `/connections[/{id}]` | list and close connections |

Every path segment goes through `reqwest::Url` encoding, so group names with CJK, spaces or slashes are never mangled.

---

## Languages

```text
src/i18n/
├── mod.rs        t / t_args / t_count / canonical / resolve / set_lang
├── en.yaml       488 keys (the reference)
├── zh-CN.yaml    简体中文
└── ja.yaml       日本語
```

- Catalogs are **embedded at compile time** with `include_str!` and parsed once by `serde_yaml_ng`: no runtime I/O, no new dependency
- A missing key falls back to English and then to the key itself, with a single `warn!` — a gap shows up in a screenshot instead of rendering an empty row
- Plurals (`2 nodes`), relative times (`3m ago`) and the `{n}` / `{name}` placeholders are all covered by tests
- The active language is **thread-local in tests**, so a test that switches it cannot disturb another test's assertions
- A new language is one YAML file plus one line in `CATALOGS`; a missing key, a dropped placeholder or a blank value fails the build immediately

**Deliberately left in English**: `tracing` logs (`logs/app.log`), the technical details of `doctor` (paths, ports, versions) and `--help`'s argument names — they are the shared language of bug reports.

---

## Quality

```text
336 unit tests     config generation, subscription parsing, core ownership, log tailing, i18n, cell widths, settings validation…
29  frame tests    six tabs at several sizes, asserting text, borders, colours and truncation
4   ANSI tests     inspect the escape stream: no faint in colour mode, no colour codes in mono
1   end-to-end     real core: start → read groups → select → test → switch mode → add subscription → hot reload → stop
```

CI (Ubuntu / Windows / macOS):

```text
cargo fmt --all --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
cargo build --release --locked
```

The platform-specific code really is compiled: the `networksetup` branch behind `#[cfg(target_os = "macos")]`, the Linux capability read and the Windows registry + WinINET path all build and test on their own runner. Dates render in UTC, so every timezone agrees.

---

## Known limits

- **Mouse is off by default**: when on, a click moves the cursor, a double click activates and the wheel walks the list — at the cost of the terminal's own text selection and scrollback, which mouse reporting takes over. Enable it with `App · mouse` in the settings, or `--mouse` for a single run
- **No "text only" copy**: a terminal selection is made of cells, so dragging always picks up borders and padding. The two ways out (taking over the mouse, or a per-row copy key) are in the same document
- **TUN needs administrator rights**: `wintun.dll` next to the core on Windows, root or `setcap cap_net_admin,cap_net_raw+ep` on Linux, `sudo` on macOS
- **The egress IP depends on a third party**: `ipinfo.io` by default, requested through the local proxy; the endpoint can be changed, or the lookup turned off
- **Subscription credentials are plain text**: `profiles/` holds the node passwords, so mind the file permissions
- **No single-instance lock**: a second process adopts the core through `core.json`; a stranger core with no record is adopted read-only
- **View state is not persisted**: tab, cursor and filters reset on restart (the proxy state is the core's business and is untouched)
- **A few terminals** (winpty, old conhost forwarding) report a size that does not match the real window and can therefore misalign; Windows Terminal, iTerm2, Kitty, Alacritty and GNOME Terminal are fine

---

## Documentation

| Document | Contents |
| --- | --- |
| [docs/AUTOSTART.md](docs/AUTOSTART.md) | Launch at login: systemd user unit / Windows Task Scheduler / launchd, and the `daemon` exit-code contract |
| [docs/LINUX-TESTING.md](docs/LINUX-TESTING.md) | Verifying the system proxy, TUN and core ownership on Linux |
| [docs/RELEASING.md](docs/RELEASING.md) | Packaging, the CI matrix, the release checklist |
| [docs/screenshots.txt](docs/screenshots.txt) | Every screen, generated by the example program |
| [docs/mihomo-tui-analysis.md](docs/mihomo-tui-analysis.md) | Full review of code structure, business logic and UI |
| [docs/mihomo-tui-fix-plan.md](docs/mihomo-tui-fix-plan.md) | The fix plan for that review, with implementation records |
| [docs/mihomo-tui-i18n-plan.md](docs/mihomo-tui-i18n-plan.md) | The i18n design and what is shipped |
| [docs/mihomo-tui-mouse-plan.md](docs/mihomo-tui-mouse-plan.md) | The mouse design and what shipped |

---

## License

MIT. The mihomo core is [MetaCubeX/mihomo](https://github.com/MetaCubeX/mihomo) under its own license.



