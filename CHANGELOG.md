# Changelog

本项目遵循 [语义化版本](https://semver.org/lang/zh-CN/)：`MAJOR.MINOR.PATCH`。
界面/配置格式的破坏性改动走 MINOR，纯修复走 PATCH。

## 0.1.0 — 未发布

第一个可用版本。

**订阅**
- URL 添加订阅，跟随 302、用 `content-disposition` 里的文件名命名
- 解析 `subscription-userinfo`（流量/到期）、更新间隔、web 页面地址
- 列表显示域名、更新时间、配额、到期日；`u` 更新、`U` 全部更新、`R` 重命名、`d` 删除
- 拒绝非 Clash 订阅（base64 节点列表、HTML 错误页）并提示改 UA

**代理**
- 左分组右节点、两栏之间留一列空隙、延迟分档着色、`t`/`T` 测速
- 与 Connections、Logs 共用同一套搜索行：`/` 进入、`Enter` 生效、`Esc` 清空；不用时整行隐藏，不占列表空间
- `Enter` 选节点，选中项持久化在 core 的 `cache.db`（`profile.store-selected`）

**搜索**
- 三个可过滤页面统一为“列表上方一行”：`标注: /查询` 加右对齐的 `· 命中/总数 单位`
- 只有输入中或已有查询时才出现；光标跟随真实字符位置，长查询与 CJK 在可用宽度内滚动并标出裁剪
- 隐藏后入口由底栏 `/ filter` 承担，60 列也保留；帮助里同样有 `/`

**内核**
- 以 **detach** 方式启动：关闭界面甚至关闭终端窗口后内核仍在运行
- `runtime/core.json` 记录 pid/创建时间/api/secret/配置哈希，下次启动探活接管
- 接管时从 `GET /configs` 回填 mode/TUN/端口，配置漂移会在 Home 上提示
- 日志改为 `logs/core.log`（8 MB 轮转），界面 tail 该文件
- 启动前预取 GeoIP/GeoSite（CDN 镜像优先），端口预检并等待旧内核释放端口

**主页（Home）**
- btop 式图块：每张卡独立边框、纵向首尾相接不留空行、双栏之间留一列空隙，宽屏两栏窄屏单栏滚动
- 唯一的状态行就是标签行：Home 页不重复显示产品名，其它页右侧用 `CORE RUN · rule` 这类短标记；耗时操作显示 `WORKING`
- braille 点阵波形（上下行双色、峰值行、零轴）
- 卡片式控制：`action` 行集中 `(s)` 启停/`(S)` 重启、`(u)`/`(U)` 更新订阅、`(i)` 出口 IP，`(p)`/`(t)`/`(m)` 就地标在对应字段上
- 订阅用量分两行：上行 `13.0G / 100G`，下行随卡宽伸缩的长条 + 一位小数百分比
- `route` 行指出流量实际路径（`global · GLOBAL → DIRECT (not proxied)` 这类）

**设置（Settings）**
- 从一列 17 行改成四张卡铺页：`Core` / `Network` / `Runtime` / `Lookup`，卡片按自然高度排布、整页滚动（≥100 列两列、更窄单列），选中卡换强调色边框，页右侧给 `↑`/`↓` 滚动提示
- 两级光标：卡片级 `h/j/k/l` 或方向键选卡、`Tab` 顺序走一遍、`Enter` 进入；条目级 `j/k` 选行、`Enter` 操作、`h`/`Esc` 回上一级，页脚提示随层级切换
- 三种编辑方式取代原来的「一律弹窗」：开关就地切换；模式与日志级别在行下方弹出选项列表（`j/k` 选、`Enter` 应用、`Esc` 取消）；其余文本继续走输入弹窗（长值、需要校验提示）
- 行标签缩短到 12 列（`user-agent`、`timeout (ms)`），值列从左边省略以保住尾部
- 「重启内核」提示从正文挪到页脚（内核在跑时显示 `S restart core`），不再占用一行
- 一行装不下的设置改成「开关 + 详情」：行尾带 `⚙`（`--ascii` 下 `>`），`l` / `→` 打开详情弹层，弹层里 `j/k` 走、`Enter` 改、`Esc` 关，文本行就地编辑不弹新窗口
- 详情弹层从「DNS 专用」改成数据驱动（`PanelRow` 静态表），一行配置就长出一个小表单；目前四项用它：
  - `System · tun mode`：stack / device / mtu / auto route，未设置显示 `(profile)` 表示沿用订阅
  - `System · system proxy`：bypass 列表 / 代理守卫 / 守卫间隔（秒）
  - `Kernel · mixed port`：socks / http / redir / tproxy 四个附加监听端口，`(profile)` = 不接管
  - `Kernel · dns override`：enabled / mode / nameserver / fallback / fake-ip range / fake-ip filter
- 设置页按截图重新分卡：`System`（接管方式）/ `Kernel`（内核参数）/ `App`（界面行为）/ `Advanced`（诊断与版本），共 26 项
- 新增设置项与落地行为：`ipv6`、四个附加端口、TUN 细节、`start page`（启动时打开哪个标签）、`log retention`（启动时按日期裁掉旧日志，`0` = 永久保留）、代理守卫（定时检查系统代理被改动并恢复）
- `Advanced` 三项是动作行：`runtime config` 打开只读的生成配置（可滚动），`diagnostics` 把设置与生成配置写进 `diagnostics.txt` 并给出路径，`version` 显示界面版本
- 设置页改成单列 + 单层光标：`h/l` 换卡、`j/k` 走条目、`Enter` 操作；卡片只显示状态，开关就地翻转、枚举在行下列表里选、分组设置进弹层、文本走输入框
- 设置项配色：名称用强调色、值用正文色、行尾 `>` 用强调色；选中卡片同时换边框颜色与标题字重（单色终端下字重是唯一线索）
- 其余页签（Proxies / Profiles / Connections / Logs）的卡片标题统一成首页的强调色粗体
- 退出语义：`Esc` **永不退出**，只逐级返回（弹层/列表 → 页面根）；退出用 `q`（或 `Ctrl+C`），且一律先确认（内核在跑时说明内核去留）
- 只有装不下的设置才进弹层：开关就地翻转、枚举在行下列表、文本走输入框；`tun mode` / `system proxy` / `mixed port` / `dns override` 四项保留弹层，其余不再套一层
- 行尾标记统一成 `>`（去掉齿轮），且只有带弹层的行才有
- 顺带修掉一个会断 DNS 的问题：开 TUN 时会写 `dns-hijack: any:53`，但从不确保 `dns.enable`；订阅没带 DNS 时劫持到的查询没人应答。现在 TUN 打开而订阅 DNS 未启用时注入一个可用解析器，订阅自己启用了就原样保留

**日志**
- 一条日志一行，超宽处标省略号；`> ` 标出当前行，`Enter` 打开可换行滚动的完整内容
- `j/k`、`PgUp/PgDn` 按视口高度翻页，`g` 从保留区首行填满整屏，`f` 在原位暂停/恢复

**通知**
- 右上角单槽弹窗：只画边框与分级标题，不再加深色底
- 入场参照 nvim-notify 的默认组合：从右边缘滑入 3 格 + 三档亮度淡入（220 ms，40 ms 一帧）；出场反向滑出并淡出（180 ms）
- 动画只触发重绘，不加快状态 tick；模态框优先，过期后重绘下层内容；不抢焦点、不占底栏，也不压暗背景
- `MIHOMO_TUI_REDUCE_MOTION` 关闭全部动效

**模态遮罩**
- 打开帮助、输入、确认、模式选择、日志/连接详情时，先把整帧前景压成次级灰（单色终端用 `DIM`），再画模态框
- 模态框自身的强调色不受影响；关闭后整帧原样恢复，`MIHOMO_TUI_NO_DIM=1` 可关闭该效果

**无界面守护（自启的地基）**
- 新增 `mihomo-tui daemon`：读设置和选中订阅 → 生成 runtime config → 缺 geo 就下 → 起内核 → 写 `core.json` → 前台监管；收到 SIGTERM/SIGINT 停内核并清锁
- 退出码区分三类：`0` 正常、`1` 内核自己退出、`78` 配置不可用（监督者据此决定要不要重启）
- 已经在跑的内核不会被重复拉起来；TUI 打开时接管同一个内核
- **所有权规则修正**：只有本窗口自己起的核会按 `stop core on exit` 停掉，接管来的内核一律保留——否则退出 TUI 会把 daemon 起的核杀掉
- 设计文档见 [docs/AUTOSTART.md](docs/AUTOSTART.md)（三平台 unit/计划任务模板、状态模型、进度）
- Linux 自启已接通：`Advanced · start at login` 回车即写 `~/.config/systemd/user/mihomo-tui.service` 并 `enable`，
  再回车则 `disable` 并删文件；值列显示真实状态（`off` / `on` / `on · not installed`），`doctor` 也有一行
- Windows 自启已接通：同一行回车注册计划任务 `mihomo-tui`（`schtasks /Create /XML`），再回车 `/Delete`；
  任务定义按桌面会话调好——`InteractiveToken`、无限 `ExecutionTimeLimit`（默认 3 天会杀掉代理）、
  电池/空闲时不停止、失败重启 3 次（1 分钟间隔），XML 以 UTF-16LE 交给 `schtasks`
- 新增 `mihomo-tui-daemon.exe`：同一份代码编译成 GUI 子系统，登录时被计划任务拉起**不会闪控制台窗口**；
  Linux 包里不带它
- 新增 Job Object（`KILL_ON_JOB_CLOSE`）：Windows 上 daemon 被「结束任务」或任务管理器强杀时，
  内核跟着死，不会留孤儿进程占着端口
- 没有 systemd / 没有 user manager / 无权建计划任务时明确报错，并且不把 `settings.yaml` 里的开关改成假的成功
- 两处命名撞车修正：内核“随界面启动”改成 `start with tui`，“登录自启”是 `start at login`

**跨平台（Linux 侧在 Ubuntu 24.04 实测补齐）**
- 进程身份：Linux 从 `/proc/<pid>/stat` 读真实启动时间并配合 `/proc/stat` 的 `btime`，Windows 用 `GetProcessTimes`，其它 Unix 用 `ps -o stat=,etime=` 估算；僵尸进程按已退出处理，`wait_gone` 不再白等
- TUN 权限：Linux 除 root 外也认 `setcap cap_net_admin,cap_net_raw+ep`，能力查的是**内核进程**的 `CapEff`（真正建设备的是它，不是 TUI）；提示按平台给出 `setcap`／`sudo`／“以管理员身份运行”
- 内核没有执行位时直接提示 `chmod +x`，不再把 EACCES 当成笼统的启动失败
- 系统代理在 Linux 上改成两层：**桌面层**（GNOME `gsettings`、KDE `kioslaverc` + KIO 信号）让 GUI 立即生效，**会话层**写 `~/.config/environment.d/90-mihomo-tui-proxy.conf` 的标记块与 `runtime/proxy.env` 覆盖终端、SSH 与服务器；标记块可重复应用、可与别人的配置共存、关闭时只删自己那一段
- 代理状态改为带层信息：Home 显示 `on · 127.0.0.1:7899 (session)`，`doctor` 显示 `(session, desktop + environment.d)`；两层都写不进时报错里直接给出可复制的 `http_proxy`
- macOS 补上 bypass 域并遍历所有网络服务查询
- 修掉一处启动竞态：核心的 `/proxies` 比 `/version` 晚几百毫秒就绪时，一次失败会把 `api_ready` 永久置 false、代理页从此空白；现在每两个 tick 重探并恢复

**修复与加固（实现评审后的第一批）**

*会断网/失真的一类*
- 停内核会先关掉**指向它的**系统代理再摘监听：此前在界面里按 `s` 停内核后，系统代理仍指向 `127.0.0.1:7890`，浏览器立刻 `ERR_PROXY_CONNECTION_FAILED`；指向别处的代理不动
- 系统代理的归属写进 `runtime/core.json`（`sysproxy_owned`）：在 A 会话开代理并保留内核退出、在 B 会话停内核时，B 也能识别"这个代理是 mihomo-tui 装的"并关掉，不再出现跨会话断网
- 改了监听地址 / 端口 / secret 而内核还在跑时，**拒绝热重载**并提示按 `S`：这些是内核的启动参数，`PUT /configs` 改不动它们，此前会留下"磁盘写 7891、进程听 7890"的分裂状态

*正确性*
- 修正控制器里 6 处硬编码的标签编号（Profiles 写成 `1`、Logs 写成 `4`、Settings 写成 `5`），改由 `Tab::jump_key()` 推导
- `Settings` 根视图的 `Esc` 不再弹退出确认：`Esc` 在所有页面统一为"取消 / 关闭 / 清除 / 返回"，退出只走 `q`
- `ports::wait_free` 与 `ownership::wait_gone` 改为异步等待：此前在 tokio 任务里同步 sleep 4–6 秒，会卡住整个命令循环（期间不收按键、不跑 tick）

*界面*
- 新增 `M`：打开模式选择列表（`m` 仍然循环 rule → global → direct）
- `Settings · Advanced` 新增 `diagnostics` 行：把设置与生成的运行时配置写进 `diagnostics.txt` 并给出路径（该命令此前已实现但没有入口）
- 设置卡片在 `--no-color` / `NO_COLOR` 下的焦点可见：选中卡片标题加粗、其余降为次级灰，此前四张卡片边框完全一致
- 弹窗按终端尺寸而不是上一帧的尺寸计算页高：首帧绘制前按 `PageDown` 不再按默认 80×24 跳页
- 重绘范围收窄：停留在 Profiles / Settings / Logs 等页面时，每秒的流量事件与内核日志不再触发整屏重绘；突发事件合并为一帧
- `SIGTERM` / `SIGHUP` 优雅退出：先恢复 raw mode / alternate screen / 代码页，不再把终端留在异常状态
- `MIHOMO_TUI_TRACE_HTTP` 的 HTTP 追踪写 `logs/app.log`（`MIHOMO_TUI_LOG=debug` 可见），不再往 stderr 打而腐蚀画面

*操作与视觉细节*
- 所有带光标的滚动视图（设置页、日志、代理分组/节点、订阅、连接）保留四行上下文，光标不再停在视口最上一行或最下一行；到顶/到底时余量自动让位，不滚出空白
- 日志页的余量只在用户移动光标时生效：暂停阅读时新到的行不会把画面顶走
- 设置页 `j`/`k` 走到卡片最后一行会继续进入下一张卡片（向上则落到上一张卡的末行），四张卡在视觉上就是一列；只有整页的第一行/最后一行才停住
- 设置行的行尾 `>` 改成紧跟数值（中间一格），不再钉在卡片最右边：标记属于它标注的那一行，也不会再与右边线的 `↑`/`↓` 翻页提示混在一起

*订阅与代理*
- 节点列表新增 `o` 三档顺序：订阅原序 / 延迟升序（未测速与超时置底）/ 名称；切档时光标跟着**节点**走而不是行号，节点栏标题只在非原序时标出 `· delay` / `· name`
- `.` 或 `Space` 把光标放到分组当前使用的节点上，测速前不用再翻找
- 开启终端括号粘贴：粘贴的整段文本作为一次输入插入，含换行也不会被当成 `Enter` 提交；退出时对称关闭，不把终端留在粘贴模式
- `a` 添加订阅时可填 URL 或**本地 YAML 文件路径**（`~` 会展开）：文件被校验后复制进 `profiles/`，`u` / `U` 重新读取源文件，源文件改了也不会影响正在运行的内核
- 订阅按 `profile-update-interval` 自动更新：界面开着时每分钟检查一次、一次只下一个；daemon 侧每 10 分钟检查，更新后重新生成配置并热重载内核，失败只记日志
- `ipv6` 设置改成三态 `follow / on / off`：默认 `follow` 不再向生成的配置写死 `false`，订阅里开启的 IPv6 不会被界面静默关掉
- 页脚先给订阅流量读数留位再排按键提示：提示变长时让位的是提示，不是用量数字

*选中与输入*
- 设置页按 `i` 打开当前行的解释：这个值写到哪里、改了什么、默认有什么代价，正文先给当前值再给说明，长文可滚动
- 有解释的行在选中时行尾显示 `?`，页脚同时出现 `i explain`；`version` 这类自明的行没有标记也不响应 `i`
- 节点/订阅等长文本弹窗改为按词折行，不再在词中间断开
- 选中行统一为三重信号：强调色 + 加粗 + 光标符。设置行与二级面板行整行上色（表单里没有语义色可丢），节点/订阅/连接/日志只给名称与光标符上色、其余只加粗——延迟绿、配额红、日志级别色不再被选中掩盖
- 二级面板（如 `dns override`）的行名改用强调色：此前整张表是暗灰，看起来像被禁用
- 设置页内联下拉与面板内下拉合并为一个绘制函数，一定带 `›` 光标；面板内的下拉此前只有加粗，两个选项看起来一模一样
- 面板内下拉对齐到值列、宽度按最长选项、边框改用非强调色，与父面板区分开
- 面板内编辑文本时显示真实终端光标，与输入弹窗一致；此前只能看到一串被左截断的文字，不知道光标在哪
- 面板页脚按行类型提示 `Enter edit` / `Enter pick` / `Enter toggle`，编辑时显示 `Enter save · Esc cancel`；`‹ ›` 提示不再被裁到框外

**其它**
- 界面支持多语言：内置 English / 简体中文 / 日本語，`--lang`、`MIHOMO_TUI_LANG`、`settings.yaml` 的 `language` 与系统语言按优先级决定启动语言；设置页 `App · language` 可在运行中切换并即时生效
- 翻译按需加载且编译期嵌入：新增一种语言 = 新增一个 `src/i18n/*.yaml`（现有 468 个键），键集合、占位符、空值与「代码里引用的键是否都存在」由测试强制检查
- 已翻译的界面：六页签、页脚提示、帮助页全文、设置四张卡片（标题/标签/名称/`i` 解释/输入提示）、主页五个面板与全部行标签、代理/订阅/连接/日志页的表头与空状态、所有弹层页脚、节点与连接计数、相对时间、核心状态
- 操作反馈也走语言包：内核启停、订阅增删改、设置保存、TUN 与模式切换、连接关闭、测速、系统代理共 81 条提示
- 设置页的「启动页」改为存页签 id（`home`），旧配置里的 `Home` 仍可读；`mode` 与 `log level` 发给内核的仍是 `rule/global/direct` 与 `info` 这类稳定标识
- 日志（`tracing`）、`doctor` 的技术细节与 `--help` 的参数名保持英文：它们是排查用的共同语言
- 修复：语言下拉框的每个选项都显示成「确认」——`SettingField::Language` 落到了兜底文案
- 修复：下拉框现在带字段名标题与强调色边框、并被夹在视口内（此前会跨过卡片边框、右侧可能出界，看起来像"边框缺失"）；展开时页面会多滚一点，让列表尽量留在该行下方而不是翻到上方
- 连接列表、日志页、设置页（含 TUN、IP 查询地址等）
- 界面一律英文；中文只出现在订阅、节点、日志等数据本身
- 系统代理：Windows 注册表 + WinINET 刷新（已实测）；macOS `networksetup`（含 bypass 域）；Linux 桌面层 + 会话层
- `doctor` 体检（内核/端口/geo/订阅/API/系统代理/内核归属）
- `--config-dir`、`--ascii`、`--no-color`，非 TTY 拒绝启动

**已知限制**
- TUN 需要管理员权限（Windows 另需 `wintun.dll`）
- 界面视图状态（页签/光标/过滤）不持久化；代理状态由内核持有
- 不做鼠标、不做单实例锁（第二个进程会接管同一个内核）
- 订阅凭据明文保存在 `profiles/`

