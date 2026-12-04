# 开机自启：`mihomo-tui daemon`

这份文档说明自启的设计，以及三个平台上怎么装、怎么卸、怎么排错。
当前状态：**`daemon` 子命令 + Linux 的 systemd user unit + Windows 的计划任务都已实现并实测通过**
（TUI 里按 `Advanced · start at login` 就能装/卸）。macOS 的注册还没做，本文里对应的模板是给后续用的规格。

## 1. 自启的是什么

自启的**不是 TUI**，是 `mihomo-tui daemon`：

```
读 settings.yaml → 取选中的订阅 → 生成 runtime/config.yaml（缺 geo 就下）
→ 拉起内核（分离进程，日志进 logs/core.log）→ 写 runtime/core.json 锁
→ 前台盯着，直到收到信号或内核退出
```

它和 TUI 共用 `runtime_config`、`core_process`、`CoreLock` 三块代码，所以“配置怎么生成”只有一份实现。
TUI 打开时读到锁就会**接管**这个内核，而不是再起一个。

```console
$ mihomo-tui --config-dir ~/.config/mihomo-tui daemon
INFO starting the core binary=/opt/mihomo/mihomo pid=576340
INFO core started (detached) pid=576345
INFO core running; supervising until stopped pid=576345
```

它不做的事：

- 不监听任何端口（流量全在内核里）
- 不读键盘、没有界面
- **不改系统代理**（Linux 桌面层要图形会话和 session dbus，开机时没有）
- 不自己 daemon 化（不 double-fork）——守护是 init 系统的事

## 2. 退出码

| 码 | 含义 | 监督者该怎么办 |
|---|---|---|
| 0 | 收到 SIGTERM/SIGINT，内核已停，锁已清 | 正常结束，不重启 |
| 1 | 内核自己退出了（崩溃、被杀） | 可以重启 |
| 78 | 配置不可用：没选订阅、YAML 坏了、端口被占、找不到内核 | **不要重启**（重启也是同样结果） |

systemd 对应的写法：

```ini
Restart=on-failure
RestartPreventExitStatus=78
RestartSec=5
StartLimitBurst=3
```

Windows 计划任务没有 `RestartPreventExitStatus` 这种“按退出码决定”的开关，只有
`<RestartOnFailure><Interval>PT1M</Interval><Count>3</Count></RestartOnFailure>`：
任何非零退出都重试，1 分钟一次、最多 3 次；78 也会被重试 3 次，然后放弃——
效果上等价于“别无限重试一个坏配置”。

## 3. 所有权规则（重要）

**只有本次会话自己拉起来的内核，才会在退出时被停掉。**

以前 `stop core on exit = true` 会让“接管来的内核”也被停掉，结果把 daemon 起的内核杀了。
现在的规则：

| 内核是谁起的 | TUI 退出时 | 依据 |
|---|---|---|
| 本窗口（按 `s` 或自动启动） | 按 `stop core on exit` 处理 | `self.core.is_some()` |
| daemon / 上一个会话（接管） | **一律保留** | 只记录了 `core.json`，没有子进程句柄 |

退出确认框会说明这一点：“One started by this window stops on exit; one started elsewhere keeps running.”

## 4. 三个平台怎么装

### Linux（systemd user unit）

`~/.config/systemd/user/mihomo-tui.service`：

```ini
[Unit]
Description=mihomo-tui core
After=network-online.target
Wants=network-online.target

[Service]
Type=simple
ExecStart=/usr/local/bin/mihomo-tui --config-dir %h/.config/mihomo-tui daemon
Restart=on-failure
RestartPreventExitStatus=78
RestartSec=5
StartLimitBurst=3

[Install]
WantedBy=default.target
```

```console
$ systemctl --user daemon-reload
$ systemctl --user enable --now mihomo-tui
$ systemctl --user status mihomo-tui
$ journalctl --user -u mihomo-tui -f
```

- 只在登录后启动。要在**开机**（不登录）就起，还要 `loginctl enable-linger $USER`。
- 用户级 unit 里 TUN 需要内核二进制带能力：`sudo setcap cap_net_admin,cap_net_raw+ep /path/to/mihomo`。
- 想整机级 TUN（不需要 setcap）：改成系统级 unit，加
  `AmbientCapabilities=CAP_NET_ADMIN CAP_NET_RAW`、`CapabilityBoundingSet=…`、`User=<你的用户>`。
- 没有 systemd（Alpine/OpenRC、容器）时**不要静默失败**：卸载/安装命令要报“没有检测到 systemd，
  请用你自己的 init 或 `nohup mihomo-tui daemon &`”。

### Windows（计划任务）

TUI 是控制台程序，直接写 `HKCU\…\Run` 会在登录时弹一个黑窗。所以包里多了一个
**`mihomo-tui-daemon.exe`**：同一份代码，编译成 GUI 子系统（`windows_subsystem = "windows"`），
本身就没有控制台窗口。注册时优先用它；找不到它（比如开发时的 `cargo run`）才退回
`mihomo-tui.exe … daemon`。

任务的 XML 由 `autostart::entry_contents` 生成（和 Linux 的 unit 一样，是纯字符串，可断言）：

```xml
<Triggers><LogonTrigger><UserId>HOST\user</UserId></LogonTrigger></Triggers>
<Principals><Principal id="Author">
  <UserId>HOST\user</UserId>
  <LogonType>InteractiveToken</LogonType>
  <RunLevel>LeastPrivilege</RunLevel>
</Principal></Principals>
<Settings>
  <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
  <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
  <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
  <StopOnIdleEnd>false</StopOnIdleEnd>
  <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>   <!-- 默认 3 天会杀掉代理 -->
  <RestartOnFailure><Interval>PT1M</Interval><Count>3</Count></RestartOnFailure>
</Settings>
<Actions><Exec>
  <Command>…\mihomo-tui-daemon.exe</Command>
  <Arguments>--config-dir "…\mihomo-tui" daemon</Arguments>
  <WorkingDirectory>…</WorkingDirectory>
</Exec></Actions>
```

安装、查询、卸载都是 `schtasks`：

```console
$ schtasks /Create /TN mihomo-tui /XML %TEMP%\mihomo-tui-1234.xml /F
$ schtasks /Query  /TN mihomo-tui /XML
$ schtasks /Delete /TN mihomo-tui /F
```

几个踩过的坑，都已经处理：

- **默认会在笔记本电池模式下停任务**：`DisallowStartIfOnBatteries` / `StopIfGoingOnBatteries`
  默认是 `true`，不改的话拔掉电源代理就没了。
- **默认 `ExecutionTimeLimit` 是 3 天**，超时直接 `TerminateProcess`。设成 `PT0S` 才是无限。
- **XML 必须写成 UTF-16LE + BOM**，`schtasks /Create /XML` 不认 UTF-8。
- **`<Enabled>` 只在“禁用”时才出现**。Task Scheduler 会把等于默认值的元素全部省掉，
  所以“已启用”的判断是「定义里没有任何地方写 `false`」，而不是去找 `true`。
- **`TerminateProcess` 不会杀子进程**：结束任务后内核会变孤儿、继续占着端口。
  daemon 现在把内核放进 Job Object（`KILL_ON_JOB_CLOSE`），daemon 怎么死内核就怎么死。
- **计划任务必须先创建在执行账户下**：用 `/RL LIMITED` + `InteractiveToken`，普通账户就能注册，
  不需要管理员。要 TUN 时改成 `HighestAvailable`，那时注册需要管理员。
- 参考 Clash Verge 的做法：user / admin 两个任务分开注册，注册失败时回退到 `Run` 键。
  我们目前只做 user 档，暂时不回退。

### macOS（LaunchAgent）

`~/Library/LaunchAgents/com.example.mihomo-tui.plist`：

```xml
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>Label</key><string>com.example.mihomo-tui</string>
  <key>ProgramArguments</key>
  <array>
    <string>/usr/local/bin/mihomo-tui</string>
    <string>--config-dir</string><string>/Users/me/.config/mihomo-tui</string>
    <string>daemon</string>
  </array>
  <key>RunAtLoad</key><true/>
  <key>KeepAlive</key><dict><key>SuccessfulExit</key><false/></dict>
  <key>StandardErrorPath</key><string>/tmp/mihomo-tui.err</string>
</dict></plist>
```

```console
$ launchctl bootstrap gui/$UID ~/Library/LaunchAgents/com.example.mihomo-tui.plist
$ launchctl print gui/$UID/com.example.mihomo-tui
$ launchctl bootout gui/$UID/com.example.mihomo-tui
```

`KeepAlive` 的 `SuccessfulExit=false` 正好等价于“退出码 0 不重启，非 0 重启”。
TUN 需要 root：改成 `/Library/LaunchDaemons`。

## 5. 状态模型

设置页/`doctor` 要显示真实状态，而不是 `settings.yaml` 里的那个布尔值：

| 状态 | 含义 |
|---|---|
| `not installed` | 没有 unit / 任务 |
| `installed · disabled` | 有 unit 但没 enable / 任务被禁用 |
| `installed · enabled` | 已注册，下次登录生效 |
| `running · pid 1234` | 现在就有内核在跑（`core.json` 有效） |
| `blocked · <原因>` | 就算装了也起不来（没选订阅、找不到内核、端口占用） |

`daemon::status()` 已经返回 `Ready / Running(pid) / Blocked(reason)` 三种状态，供 UI 使用。

Windows 上 `Status::active` 恒为 `false`：Task Scheduler 没有“这个任务现在在跑吗”的
语言无关查询（`/FO LIST /V` 的 Status 列是本地化文本）。所以设置行在 Windows 上只会显示
`on` / `on · disabled`，内核是否在跑看 `doctor` 的 `core process` 行。

## 6. 与两个参考项目的取舍

| | Clash Verge | Clashtui | 我们 |
|---|---|---|---|
| 自启什么 | GUI 本体（托盘常驻） | 不自启，内核当系统服务 | `mihomo-tui daemon` |
| 谁生成配置 | 自己 | 用户手写 | 自己 |
| 谁守护 | 应用+托盘 | systemd/launchd/nssm | init 系统托管 daemon |
| Windows 细节 | 计划任务 user/admin + Run 回退 | nssm | 计划任务（只 user 档，GUI 子系统二进制，不回退） |

结论：进程形态学 Clashtui（内核由 init 托管），安装逻辑学 Verge（自己注册/卸载/校验），
配置责任仍归我们——所以 unit 里跑的是我们的 daemon，而不是裸 `mihomo`。

## 7. 进度

已完成：

- [x] `daemon` 子命令（启动、写锁、监管、退出码）
- [x] Linux：unit 的生成、注册、卸载、状态查询（`src/autostart.rs`）
- [x] Windows：计划任务的生成、注册、卸载、状态查询（同上；XML 走 `schtasks /XML`）
- [x] `mihomo-tui-daemon.exe`：GUI 子系统构建，登录时不闪控制台
- [x] Windows Job Object：daemon 被强杀时内核跟着死，不留孤儿、不占端口
- [x] `Advanced` 卡片里的 `start at login` 行：`Enter` 安装/卸载，值显示真实状态（`off` / `on` / `on · not installed`）
- [x] `doctor` 增加 `autostart` 行（Linux 带 unit 路径，Windows 只报机制）
- [x] 非 systemd / 无 user manager / 无权限建任务时明确报错，而不是假装成功

还没做：

- [ ] macOS：LaunchAgent plist 注册
- [ ] TUI 启动时校验 unit / 任务内容（程序移动位置后自动重写）
- [ ] Linux 的 `boot`（`loginctl enable-linger`）开关
- [ ] Windows 的 `on · running`（需要语言无关的运行状态查询）

## 7.1 Linux 上验证过的命令序列

```console
# 1. TUI 里装：Settings(6) → l l l 到 Advanced → j 到 `start at login` → Enter
#    提示 autostart → ~/.config/systemd/user/mihomo-tui.service，行变 on
$ systemctl --user is-enabled mihomo-tui
enabled

# 2. 手动起一次（等价于登录时自动起）
$ systemctl --user start mihomo-tui
$ doctor | grep -E 'core process|autostart'
core process   pid 583672 · detached from the terminal · record …/runtime/core.json
autostart      on (systemd --user, …/mihomo-tui.service)

# 3. 打开 TUI：接管
status    running
INFO      attached to the core left running by the previous session

# 4. 关掉 TUI：内核仍在（所有权规则）
$ pgrep -af 'mihomo -d'
583672 /opt/mihomo/mihomo -d /tmp/mt-d/runtime

# 5. 停 unit：内核被停、锁被清
$ systemctl --user stop mihomo-tui
$ test -f runtime/core.json || echo "lock removed"
lock removed

# 6. TUI 里再按一次 Enter：unit 被删除
$ systemctl --user is-enabled mihomo-tui
not-found
```

## 7.2 Windows 上验证过的命令序列

```console
# 1. TUI 里装：Settings(6) → l l l 到 Advanced → j 到 `start at login` → Enter
SUCCESS   autostart → scheduled task mihomo-tui
|  start at login    on
$ schtasks /Query /TN mihomo-tui /FO LIST /V
Status:        Ready
Logon Mode:    Interactive only
Task To Run:   …\mihomo-tui-daemon.exe --config-dir …\.dev\autostart daemon
Start In:      …\target\debug

# 2. 手动跑一次（等价于登录时自动跑）
$ schtasks /Run /TN mihomo-tui
SUCCESS: Attempted to run the scheduled task "mihomo-tui".
$ doctor | Select-String 'core process|core api|autostart'
core process   pid 20660 · detached from the terminal · record …\runtime\core.json
core api       http://127.0.0.1:19090 · reachable · mihomo v1.19.34
autostart      on (task scheduler)

# 3. 打开 TUI：接管 daemon 的内核
status    running
INFO      attached to the core left running by the previous session

# 4. 关掉 TUI：内核仍在（所有权规则，和 Linux 一样）
$ Get-Process mihomo
 6484 mihomo

# 5. 强杀 daemon（模拟“结束任务”/任务管理器）：内核必须跟着死
$ Stop-Process -Id (Get-Process mihomo-tui-daemon).Id -Force
$ Get-Process mihomo        # 空
$ Get-NetTCPConnection -State Listen | ? LocalPort -in 17890,19090   # 空

# 6. 再跑一次：残留的 core.json 是过期的，daemon 直接起新内核
$ schtasks /Run /TN mihomo-tui
$ doctor | Select-String 'core process'
core process   pid 6484 · detached from the terminal · record …\runtime\core.json

# 7. 结束并删除任务
$ schtasks /End /TN mihomo-tui
$ schtasks /Delete /TN mihomo-tui /F
$ doctor | Select-String 'autostart'
autostart      off (task scheduler)
```

注意第 5 步：强杀之后 `runtime/core.json` 会留下来（daemon 没机会删），
`doctor` 会显示 `stale record … (the process is gone; it will be cleared)`，
下一次启动时它会被覆盖——这是设计，不是残留 bug。

## 8. 手动验证（现在的可用方式）

```console
# 1. 前台跑起来
$ mihomo-tui --config-dir ~/.config/mihomo-tui daemon

# 2. 另开一个终端：看状态
$ mihomo-tui --config-dir ~/.config/mihomo-tui doctor | grep 'core process'
core process   pid 12345 · detached from the terminal · record …/runtime/core.json

# 3. 再开 TUI：应当显示 "attached to the core left running by the previous session"
$ mihomo-tui --config-dir ~/.config/mihomo-tui
# 退出 TUI 后内核仍在（无论 stop core on exit 是否打开）

# 4. 结束 daemon：内核被停、锁被清
$ kill -TERM <daemon pid>
```
