# Linux 验收手册

面向维护者：在一台 Linux 上从零验证 mihomo-tui 的 Linux 端行为，并留下可复现的证据。
用户侧的安装说明在 [README](../README.md)，发布流程在 [RELEASING](RELEASING.md)。

## 0. 三档环境

Linux 上没有统一的“系统代理”开关，所以验收要分档。同一份二进制在三档上的**预期行为不同**，这不是 bug。

| 档 | 是什么 | 能验什么 | 不能验什么 |
|---|---|---|---|
| **A 服务器 / 无桌面** | VPS、SSH 进去、没有 `XDG_CURRENT_DESKTOP` | 会话层代理、TUN 权限判定、内核生命周期、全部 UI、`doctor` | 桌面层（GNOME/KDE） |
| **B GNOME 桌面** | Ubuntu 桌面版、GNOME Shell | A 档全部 + `gsettings` 桌面层 | KDE |
| **C KDE 桌面** | Plasma 5/6 | A 档全部 + `kwriteconfig`/`kioslaverc` 桌面层 | GNOME |

本手册的命令默认按 **A 档（root）** 写；B/C 档只替换 3.3 / 3.4 两节。

## 1. 准备

```bash
# 编译依赖 + 诊断工具
sudo apt-get install -y build-essential pkg-config libcap2-bin procps dbus-x11 tmux

# 工具链（国内直连 crates.io 很慢，用镜像）
curl -sSf https://rsproxy.cn/rustup-init.sh | sh -s -- -y --profile minimal \
  --component rustfmt --component clippy
source ~/.cargo/env
cat > ~/.cargo/config.toml <<'EOF'
[source.crates-io]
replace-with = "rsproxy-sparse"
[source.rsproxy-sparse]
registry = "sparse+https://rsproxy.cn/index/"
EOF
```

不想编译就用测试包：`tar -xzf mihomo-tui-*-linux64-*.tar.gz && cd mihomo-tui-*`，
里面的 `启动.sh` 等价于 `./mihomo-tui --config-dir ./data`。

准备一个内核（端到端和 TUN 都要）：

```bash
mkdir -p ~/bin && cd ~/bin
curl -sSL -o m.gz "https://gh-proxy.com/https://github.com/MetaCubeX/mihomo/releases/download/v1.19.34/mihomo-linux-amd64-compatible-v1.19.34.gz"
gunzip -f -c m.gz > mihomo && chmod +x mihomo && ./mihomo -v
```

## 2. 自动化基线（先跑这个）

```bash
cd mihomo-tui
cargo fmt --all --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
```

期望（当前基线）：

```
250 passed  ← 单元测试（含 8 个系统代理、进程身份、TUI 帧、日志、目录/原子写）
  4 passed  ← tests/ansi_style.rs   颜色/属性序列
 29 passed  ← tests/frames.rs       60×16 与多尺寸的真实帧断言
  1 passed  ← tests/core_e2e.rs     没有 MIHOMO_TUI_CORE 时是“跳过”
```

端到端要显式给内核路径，否则那一条永远是“跳过”：

```bash
MIHOMO_TUI_CORE=$HOME/bin/mihomo cargo test --locked --test core_e2e -- --nocapture
```

期望最后打印 `e2e complete` 并 `test result: ok`。它会真起一个内核（随机端口 + 临时目录），
依次验证：启动 → `/proxies` 目录 → 选节点 → 单点/整组测速 → 切换模式 → 连接列表 → 加订阅 → 热重载 → 停止内核。

> 这一条如果失败，先看 `timed out waiting for catalog`：说明内核起来了但 `/proxies` 没拉通。

**自动化能覆盖的部分到这就结束了。** 系统代理的桌面层、TUN 真建设备、终端观感必须手工验证，见下文。

## 3. 手工验收

每一项都给出「怎么做 / 期望 / 失败怎么查」。命令里的 `$CFG` 一律用临时目录，别污染真实配置。

两条通用前提，后面每节都依赖：

1. **给每次测试一份独立端口的 `settings.yaml`**：

   ```bash
   export CFG=/tmp/mtui-<项目>
   pkill -f "mihomo-tui --config-dir $CFG" 2>/dev/null
   rm -rf $CFG && mkdir -p $CFG
   printf 'mixed_port: 17890\napi_port: 19090\nstop_core_on_exit: true\n' > $CFG/settings.yaml
   ```

   用默认的 `api_port: 9090` 时，如果机器上已有别的 mihomo 在听那个端口，程序会**接管**它
   （`status` 显示 `external`），这时按 `q` 会弹「内核还在跑」的确认框，看起来像 `q` 失灵。

2. **`doctor` 是最快的状态检查口**，任何一步都可以先跑它：

   ```bash
   ./target/release/mihomo-tui --config-dir $CFG doctor
   ```

### 3.1 启动、退出与终端恢复

```bash
./target/release/mihomo-tui --config-dir $CFG          # 进入界面，按 q 退出
stty -a | head -1      # 期望不再是 raw 模式（没有 -icanon -echo）
```

- 期望：进入全屏、边框闭合、按 `q` 立即回到 shell，光标可见，终端不回显异常。
- 非 TTY 必须拒绝启动：

```bash
./target/release/mihomo-tui --config-dir $CFG | cat
# 期望：Error: stdout is not a terminal ... Use `mihomo-tui doctor` ...
```

- 最小尺寸：`stty rows 16 cols 60` 后进入，期望单栏 + 底栏；`stty rows 12 cols 50` 期望
  `Terminal too small` 提示而不是花屏。
- 失败怎么查：界面残缺但能退出 → 先怀疑终端尺寸上报（`tput cols` 与实际不符）；退出后
  终端错乱 → 记录 `stty -a` 并单独提 issue。

### 3.2 系统代理 · 会话层（A/B/C 三档都适用）

用 tmux 起一个真终端，既能把按键送进去，也能把渲染结果抓成干净文本。

> **先隔离端口**：默认 `api_port: 9090` 若被机器上别的 mihomo 占着，程序会「接管」它，
> `status` 变成 `external`，这时按 `q` 会弹确认框（因为“内核还在跑”），`q` 看起来像失灵。
> 每节都先写一份独立端口的 `settings.yaml`。

```bash
export CFG=/tmp/mtui-proxy
pkill -f "mihomo-tui --config-dir $CFG" 2>/dev/null
rm -rf $CFG ~/.config/environment.d/90-mihomo-tui-proxy.conf
mkdir -p $CFG
printf 'mixed_port: 17890\napi_port: 19090\nstop_core_on_exit: true\n' > $CFG/settings.yaml

tmux new-session -d -s mt -x 100 -y 24 \
  "./target/release/mihomo-tui --config-dir $CFG --ascii --no-color"
sleep 2
tmux capture-pane -pt mt | sed -n '3,6p'       # ① 初始状态：proxy off
tmux send-keys -t mt p
sleep 1
tmux capture-pane -pt mt | grep system         # ② on · 127.0.0.1:17890 (session)
head -3 ~/.config/environment.d/90-mihomo-tui-proxy.conf      # ③ 标记块
. $CFG/runtime/proxy.env && echo "$http_proxy"                # ④ 可 source
./target/release/mihomo-tui --config-dir $CFG doctor | grep 'system proxy'
tmux send-keys -t mt q
sleep 2
tmux list-sessions 2>/dev/null || echo "quit worked"
test -f ~/.config/environment.d/90-mihomo-tui-proxy.conf \
  && echo "STILL PRESENT" || echo "restored"
```

期望（实测输出，端口换成你自己的）：

```
|status    stopped                          |
|mode      [rule]  global  direct  (m)      |
|system    (p) proxy off                    |

|system    (p) proxy on · 127.0.0.1:17890 (session)

# >>> mihomo-tui proxy >>>
# Written by mihomo-tui. Delete this block to stop using the proxy.
http_proxy="http://127.0.0.1:17890"

http://127.0.0.1:17890
system proxy   on · 127.0.0.1:17890 (session, desktop + environment.d)
quit worked
restored
```

- 端口取自 `settings.yaml` 的 `mixed_port`。
- **退出自动还原**：没有内核在跑、或 `stop_core_on_exit: true` 时，退出前会关掉代理，避免把机器断网。
- 失败怎么查：块没出现 → 看 tmux 里最后一条 toast（`tmux capture-pane -pt mt | tail -3`）是不是
  `no proxy layer accepted`；按 `p` 没反应 → 确认焦点不在输入框（`/` 搜过之后先 `Esc`）；
  `q` 没退出 → 看 `status` 是不是 `external`（说明接上了别人的内核，需要再按一次回车确认）。

### 3.3 系统代理 · GNOME 桌面层（B 档）

```bash
echo $XDG_CURRENT_DESKTOP          # 期望包含 GNOME
gsettings get org.gnome.system.proxy mode           # 记下原值
# 在界面里按 p
gsettings get org.gnome.system.proxy mode           # manual
gsettings get org.gnome.system.proxy.http host      # 127.0.0.1
gsettings get org.gnome.system.proxy.http port      # 7890
gsettings get org.gnome.system.proxy ignore-hosts   # 含 localhost / 10.0.0.0/8 ...
```

- 期望：界面首页显示 `on · 127.0.0.1:7890 (desktop+session)`；**已开着的 Firefox 不用重启**
  就能走代理（这是桌面层存在的理由）。
- 验证流量真的走了代理：Firefox 打开 `https://ipinfo.io` 看 IP 是否变成节点 IP。
- 失败怎么查：`gsettings` 报 `No such schema` → 不是 GNOME；`mode` 被策略锁死 → 会看到
  `the system kept a different proxy` 之类的报错，记录原文。

### 3.4 系统代理 · KDE 桌面层（C 档，**尚未真机验证**）

```bash
echo $XDG_CURRENT_DESKTOP                    # 期望包含 KDE
kreadconfig6 --file kioslaverc --group "Proxy Settings" --key ProxyType   # 记下原值
# 按 p
kreadconfig6 --file kioslaverc --group "Proxy Settings" --key ProxyType   # 1
kreadconfig6 --file kioslaverc --group "Proxy Settings" --key httpProxy   # http://127.0.0.1:7890
```

- 期望：`ProxyType=1`、三个 `*Proxy` 指向本地，`NoProxyFor` 有 bypass 列表；Konqueror/Dolphin
  等 KIO 应用无需重启即生效。
- Plasma 5 用的是 `kwriteconfig5`/`kreadconfig5`，程序会自动探测。
- **失败是可接受的**：探测不到工具时会退回会话层，界面显示 `(session)`，不影响命令行。
  把失败现象记下来即可。

### 3.5 改端口之后

```bash
# 界面里 p 开代理 → 到 Settings 把 mixed port 改成 7999 → 回首页
./target/release/mihomo-tui --config-dir $CFG doctor | grep 'system proxy'
```

- 期望：仍显示旧的 `127.0.0.1:7890`——**目前不自动提示端口漂移**（已知缺口）。
- 正确做法：按两次 `p`（关再开）重新写入；修好后 `doctor` 显示新端口。

### 3.6 降级：home 只读 / 没有 gsettings

```bash
# 让 environment.d 写不进去
XDG_CONFIG_HOME=/proc/self/nope ./target/release/mihomo-tui --config-dir $CFG
# 按 p
```

- 期望：弹出错误提示 `no proxy layer accepted ...; set http_proxy=http://127.0.0.1:7890 yourself`，
  而不是静默失败；界面状态保持 `off`。
- 反例检查：这种情况下**不要**出现半截文件或空目录。

### 3.7 TUN 权限

三种身份都要过一遍，判据是**内核进程**的 `CapEff`，不是 TUI 自己的。

```bash
# ① root：直接按 t，期望 "TUN mode on" 或内核日志里的设备错误
sudo ./target/release/mihomo-tui --config-dir $CFG

# ② 普通用户 + setcap 给内核
sudo setcap cap_net_admin,cap_net_raw+ep ~/bin/mihomo
getcap ~/bin/mihomo                       # cap_net_admin,cap_net_raw=ep
./target/release/mihomo-tui --config-dir $CFG     # 先让内核跑起来，再按 t
PID=$(jq -r .pid $CFG/runtime/core.json 2>/dev/null || sed -n 's/.*"pid":\([0-9]*\).*/\1/p' $CFG/runtime/core.json)
grep CapEff /proc/$PID/status             # 期望 bit12（0x1000）置位

# ③ 普通用户、什么都不给
setpriv --reuid=65534 --regid=65534 --clear-groups \
  ./target/release/mihomo-tui --config-dir /tmp/mtui-nobody
# 按 t
```

期望：

| 场景 | 期望提示 |
|---|---|
| ① root | 直接尝试，成功则 `TUN mode on`；失败则 `the core did not switch TUN` + 指向 Logs 的 `tun` 报错 |
| ② setcap | **不再**出现 `TUN needs more privilege`；行为同 ① |
| ③ 无权限 | `TUN needs more privilege — run mihomo-tui as root, or give the core CAP_NET_ADMIN: sudo setcap …` |

- 容器里没有 `/dev/net/tun` 时：③ 的提示不会出现（能力可能齐全），但内核日志会报设备创建失败，
  属于预期；用 `ls -l /dev/net/tun` 确认环境本身不支持。

### 3.8 内核生命周期与 pid 复用

正常路径：

```bash
export CFG=/tmp/mtui-life
# 界面里 s 启动内核 → q 退出（默认 stop_core_on_exit=false，内核留下）
./target/release/mihomo-tui --config-dir $CFG doctor | grep 'core process'
# 期望：pid … · detached from the terminal · record …/runtime/core.json
./target/release/mihomo-tui --config-dir $CFG      # 重开
# 期望：直接接管，界面显示 pid … / started earlier，不会起第二个内核
```

pid 复用故障注入（这是 Linux 上最容易误杀别人的地方）：

```bash
start_unix() { local pid=$1; local btime=$(awk '/^btime/{print $2}' /proc/stat); \
  sed 's/^[^)]*) //' /proc/$pid/stat | awk -v b=$btime '{print b + int($20/100)}'; }

sleep 600 & PID=$!
export CFG=/tmp/mtui-reuse; mkdir -p $CFG/runtime
# 伪造成“上个会话留下的记录，但 pid 已经被别人占用”：启动时间写成真实值 +60
cat > $CFG/runtime/core.json <<EOF
{"pid": $PID, "started_at": $(( $(start_unix $PID) + 60 )), "api": "127.0.0.1:9099",
 "secret": "x", "started": "detached", "config_sha": ""}
EOF

./target/release/mihomo-tui --config-dir $CFG doctor | grep 'core process'
# 期望：stale record at .../core.json (the process is gone; it will be cleared)
kill -0 $PID && echo "unrelated process untouched"     # 期望打印这句
kill $PID
```

正向对照：把 `started_at` 改成 `$(start_unix $PID)` 再跑一次，期望 `pid … · detached`（认得出是同一个人）。

- 若这里看到 `stale` 变成 `detached`，说明启动时间比对失效——这是会误杀无关进程的严重问题。
- 僵尸进程：`cargo test --locked ownership::` 里的 `terminates_a_process_we_started` 覆盖了
  “kill 之后进程变僵尸也要算已退出”，跑过即可。

### 3.9 UI 细节（帧级已自动化，这里只做观感）

**静态帧：不依赖内核和订阅**，示例程序会把每个页签渲染成文本：

```bash
cargo run --example screenshots > /tmp/shots.md
less /tmp/shots.md          # 每个页签 + 60×16 / 80×24 / 宽屏各一段
```

**交互帧：用 tmux 驱动**，抓的是渲染后的画面，比解析转义序列可靠：

```bash
tmux new-session -d -s ui -x 100 -y 24 \
  "./target/release/mihomo-tui --config-dir $CFG --ascii --no-color"
sleep 2
tmux capture-pane -pt ui | sed -n '1,6p'        # 首页
tmux send-keys -t ui 5; sleep 1                 # 日志页
tmux send-keys -t ui Enter; sleep 1             # 详情弹窗（背景压暗）
tmux capture-pane -pt ui | sed -n '5,12p'
tmux send-keys -t ui Escape; sleep 0.3
tmux send-keys -t ui 6; sleep 1                 # 设置页
tmux send-keys -t ui q; sleep 1
tmux kill-session -t ui 2>/dev/null
```

> 搜索行要连着内核才有数据（`Proxies` 在没内核时是空状态）。想连搜索一起看，先按 3.2 起一个
> 带订阅的配置；或者直接看 `screenshots` 示例里 `Proxies` 那段静态帧。

要点：

- 第一行是标签行，右侧 `CORE RUN`/`CORE OFF`/`WORKING`；没有再上面的页眉。
- 首页卡片纵向相接、双栏之间一列空隙；订阅用量两行（`13.0G / 100G` + 长条 + `13.0%`）。
- 三个页面按 `/` 才出现搜索行（`Filter nodes: /…    · 1/5 nodes`），清空后消失。
- 日志页 `Enter` 打开详情、`Esc` 返回；通知从右上滑入并淡入；打开模态时背景压暗。
- `--ascii --no-color` 下全部用 `+ - |` 和 `> `，不依赖颜色。
- 真彩色/Unicode 效果去掉 `--ascii --no-color` 再看一遍，终端建议 Windows Terminal / iTerm2 / Kitty。

### 3.10 崩溃与恢复

```bash
tmux new-session -d -s crash "./target/release/mihomo-tui --config-dir $CFG"
sleep 3
PID=$(tmux list-panes -t crash -F '#{pane_pid}')
kill -9 $PID                 # 模拟崩溃：不走 panic hook
tmux kill-session -t crash 2>/dev/null
stty sane                    # 若在真终端里崩溃，需要手动恢复；tmux 里则随会话消失
./target/release/mihomo-tui --config-dir $CFG doctor | grep 'core process'
# 期望：内核记录还在（detach 模式下内核不会跟 TUI 一起死）
```

- `kill -9` 不触发 `ratatui` 的 panic hook，终端可能留在 raw mode——这是已知限制，不是回归；
  正常 `q`、panic、Ctrl+C 都会恢复终端。
- 重开程序应直接接管那个内核，不会再起第二个。

## 4. 记录模板

| 项 | 环境 | 结果 | 证据 |
|---|---|---|---|
| 自动化基线 | Ubuntu 24.04 | ✅ 250+4+29+1 | `cargo test --locked` 输出 |
| 会话层代理 | 无桌面，root | ✅ | `environment.d` 内容 + `doctor` 行 |
| GNOME 桌面层 |  |  | `gsettings get …` 四条 |
| KDE 桌面层 |  |  | `kreadconfig6` 两条 |
| TUN root |  |  | 内核日志 `tun` 行 |
| TUN setcap |  |  | `getcap` + `/proc/<pid>/status` CapEff |
| TUN 无权限 |  |  | 提示原文 |
| pid 复用 |  |  | `doctor` 的 `stale record` 行 + `kill -0` 仍活 |
| 终端恢复 |  |  | `stty -a` 首行 |

## 5. 明确无法在本机验证的

- **KDE 桌面层**：代码路径存在，但没在 Plasma 上跑过；失败会退回会话层。
- **GNOME 桌面层的“已开应用立即生效”**：需要真桌面 + GUI 程序，服务器无法模拟。
- **真实 TUN 设备**：需要 `/dev/net/tun` 与相应网络命名空间；容器/云主机通常不具备。
- **`setcap` 后的完整 TUN 流程**：需要节点订阅与可用网络，通常在有订阅的机器上做。
