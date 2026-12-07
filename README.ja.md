# mihomo-tui

[简体中文](README.md) · [English](README.en.md) · **日本語**

**コアは画面のものではなく、ターミナルがクライアントそのもの —— Electron もトレイも常駐サービスもなし。**

[![ci](https://github.com/DeltelecAAA/mihomo-tui/actions/workflows/ci.yml/badge.svg)](https://github.com/DeltelecAAA/mihomo-tui/actions/workflows/ci.yml)
[![license](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
![rust](https://img.shields.io/badge/rust-1.85%2B%20%C2%B7%20edition%202024-orange)
![platform](https://img.shields.io/badge/platform-Windows%20%7C%20Linux%20%7C%20macOS-lightgrey)
![i18n](https://img.shields.io/badge/i18n-English%20%7C%20%E7%AE%80%E4%BD%93%E4%B8%AD%E6%96%87%20%7C%20%E6%97%A5%E6%9C%AC%E8%AA%9E-brightgreen)

コアは [mihomo](https://github.com/MetaCubeX/mihomo)（Clash.Meta）、画面は Rust + [ratatui](https://ratatui.rs)。
単一バイナリ、約 22.6k 行の Rust、370 のテスト、3 プラットフォームの CI。**ウィンドウを閉じてもトンネルは動き続けます。**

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

> 使うだけなら [Releases](../../releases) から該当プラットフォームのアーカイブを落として展開するだけです。mihomo 本体は別途用意してください —— 見つからないときは、置くべきパスを画面がはっきり示します。

---

## 譲れない三つの設計

**① コアは画面の所有物ではない。**
コアは detach で起動し（独自のプロセスグループ / `DETACHED_PROCESS`）、`runtime/core.json` に pid・プロセス生成時刻・api・secret・設定ハッシュを記録します。次回起動時は生存確認して引き継ぎ、二つ目は起動しません。画面が落ちてもウィンドウを閉じても、トンネルは残ります。

**② 触るのはコントロールプレーンだけ。**
購読の YAML が設定そのものです。書き込むのは `mixed-port` / `external-controller` / `secret` / `mode` / `log-level` / `allow-lan` のみ、ポートが衝突するキーは削除し、それ以外（`proxies`・`rules`・`dns`・`tun`・`sniffer`）は 1 バイトも変えません。ポートを変えたくらいで分流ルールを壊してはいけないからです。

**③ 実行ファイルは一つ。**
WebView もトレイも常駐サービスも Node ランタイムもありません。`cargo build --release` でできる単一のバイナリを、同じアーキテクチャのマシンへコピーすれば動きます。

---

## 機能

### プロキシ

- 左がグループ（select / url-test / fallback / balance / relay）、右がメンバー。一つの枠を共有し、間は仕切り線一本だけ
- `o` で並び順を三档切替：**購読の順 / 遅延の昇順（未測定とタイムアウトは末尾）/ 名前**。切り替えてもカーソルは行番号ではなく**ノード**に付いていきます
- `.` または `Space` で「いま使っているノード」へ一発移動
- `t` でカーソルを、`T` でグループ全体を測定（`/group/{name}/delay`、url-test グループは自身の URL を使用）。遅延は 速い / 普通 / 遅い / 失敗 で色分け
- `/` で絞り込み（CJK も可）。スクロールする四つのビューはすべて**上下 4 行の余白**を保ち、カーソルが端に貼り付きません

### 購読

- URL 追加：302 を追跡し、`content-disposition` のファイル名をそのまま名前にする
- **ローカル YAML の取り込み**：`a` にはファイルパスも渡せます（`~` は展開）。検証後に `profiles/` へコピーし、`u` / `U` は元ファイルを読み直します
- `subscription-userinfo`（上り / 下り / 総量 / 期限）、`profile-update-interval`、`profile-web-page-url` を解析
- **提供元が宣言した間隔で自動更新**：画面を開いている間は 1 分ごとに確認し、一度に 1 件だけ取得。失敗時は毎分通知せず、次の間隔まで待って再試行します。daemon 側は 10 分ごとに確認し、更新後は設定を再生成してコアをホットリロード
- 期限は **UTC** で表示するので、どのタイムゾーンでも同じ日付になります

### 接続とログ

- リアルタイムの接続一覧：宛先・ノード経路・一致ルール・上下り・経過時間。`x` で 1 件、`X` で全件を閉じ、`o` で並び替え、`Enter` でメタデータ全体
- コアの stdout/stderr とアプリのイベントを一つのログページへ：レベル別の色、絞り込み、追従の一時停止、`Enter` で 1 行を全体表示
- コアのログは `logs/core.log`（8 MB でローテート）に書き、画面はそのファイルを tail します（WebSocket 依存を増やさないため）

### 踏む前に穴を埋める

- **Geo データの先読み**：生成後の設定を解析し、`GEOIP` / `GEOSITE` / `ASN` ルールを参照していて手元にライブラリが無い場合だけ取得します。順序は jsDelivr ミラー → GitHub（コア自身は GitHub しか見ないため、遅い回線では 30 秒後に `can't initial GeoIP` で落ちがちです）
- **ポートの事前確認**：起動前に `mixed-port` と `api-port` を試しに bind。埋まっていれば「どのポートが、どこを直せばよいか」を画面で示します
- **準備完了の判定**：`GET /version` が 2xx を返すこと。401 は「そのポートに他人のコアがいる」という意味なので、誤って接続せず、はっきりそう伝えます

### システムプロキシと TUN

- **システムプロキシ**：Windows はレジストリに書き `InternetSetOptionW` で WinINET を更新し、読み戻して確認。macOS は `networksetup` でサービスごとに設定し bypass ドメインも投入。Linux は**二層**——デスクトップ層（GNOME `gsettings` / KDE `kioslaverc`）とセッション層（`environment.d` のブロック + `runtime/proxy.env`）。どちらが効いたかを画面に出します：`on · 127.0.0.1:7890 (session)`
- **プロキシガード**：他のプログラムにシステムプロキシを書き換えられたら定期的に検知して書き戻します
- **TUN**：まず**コアプロセス**の権限を確認（Linux は `/proc/<pid>/status` のケーパビリティ）。無ければ設定に触らず説明だけ。権限があれば `PATCH /configs` のあと **`tun.enable` を読み戻して検証**します —— mihomo は要求を受け付けても、自分のログにデバイス作成失敗を出すことがあるからです

### 三つの言語

画面自体が **English / 简体中文 / 日本語** に対応：`--lang` > `MIHOMO_TUI_LANG` > `settings.yaml` の `language` > システム言語。設定ページで実行中に切り替えられ、即座に反映されます。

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

- **488 キー × 3 言語**。キー集合・プレースホルダ・空文字はテストが強制します —— 訳し漏れはビルドを落とし、空行として描画されることはありません
- 言語の追加は `src/i18n/xx.yaml` 一つ。Rust のコードは触りません
- 長文（設定項目の `i` の説明）は語の切れ目で折り返します

### 読みやすさ

- 選択行は**強調色 + 太字 + カーソル記号**の三重信号。フォーム行は行全体、リスト行は名前だけを着色
- 意味を持つ色は選択で上書きしません：遅延の緑 / 黄 / 赤、割当の警告色は、選択行では**太字にするだけ**
- ANSI の名前付き色のみを使い、端末のテーマに従います。暗い灰色の上に **faint を重ねない**（暗いテーマで文字が背景に沈む原因でした）
- `NO_COLOR` / `TERM=dumb` / `--no-color` では単色 + 記号に退避。`--ascii` は枠を `+ - |` に
- 幅はすべて端末セルで計算：CJK のグループ名、`⠿` の点字グラフ、`‹ ›` `↑ ↓` は 60 桁でも枠を壊しません

---

## 画面

以下のフレームはすべて `cargo run --example screenshots` が**実際のレンダラ**（同じウィジェットと同じレイアウト）で出力したものです。全体は [docs/screenshots.txt](docs/screenshots.txt) にあります。

### プロキシ

`/` で絞り込み、`o` で並び替え、`.` で使用中のノードへ。二つのペインは一つの枠と仕切り線を共有します。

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

### 購読

`a` は購読 URL でも**ローカル YAML のパス**でも受け付けます。`u` / `U` で更新、ローカルのものは元ファイルを読み直します。

```text
┌ profiles · 2 subscriptions ──────────────────────────────────────────────────────────────────────────────────────────┐
│     NAME                                                     HOST                 UPDATED    TRAFFIC       EXPIRES   │
│› ●  机场 A · 专业版                                          sub.rmain.example    1h ago     14.2G/100G    2030-03-17│
│     机场 B · 备用                                            sub.rbackup.example  3d ago     1.3G/-        -         │
└ profiles: ~/.config/mihomo-tui/profiles ─────────────────────────────────────────────────────────────────────────────┘
Enter apply   a add   u update   U update all   d delete   ? help   q quit
```

### 接続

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

### ログ

ステータス行は左から：`following / paused`、表示中の範囲、総数、新着数。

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

### 設定

カード 4 枚、1 列、ページ全体がスクロールします。説明のある行にカーソルが乗ると末尾に `?` が出て、**`i`** でその項目の全文（どこに書かれるか、何が変わるか、再起動が要るか）が開きます。フッターにも同時に `i explain` が出ます。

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

テキスト編集中は**実際の端末カーソル**を挿入位置へ置きます（偽のカーソルを描くのではなく）。ドロップダウンはタイトルと強調色の枠を持ち、ビューポート内に完全に収まります。

### 狭い端末

72 桁ではホームが 1 列に折り返してスクロールし、プロキシは単一ペインになります：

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

**60×16** を下回ると表示できるふりをやめ、必要なサイズと出口を示します（`q` は有効）：

```text
                 Terminal too small

         needs 60×16 cells · window is 52×14

        resize the window, or press q to quit
```

---

## インストール

### ビルド済みバイナリ

[Releases](../../releases) から取得して展開するだけ（各アーカイブに `.sha256` 付き）：

| プラットフォーム | アーカイブ |
| --- | --- |
| Windows 10/11 x64 | `mihomo-tui-vX.Y.Z-x86_64-pc-windows-msvc.zip` |
| Linux x64 | `mihomo-tui-vX.Y.Z-x86_64-unknown-linux-gnu.tar.gz`（glibc ≥ 2.35） |
| Linux arm64 | `mihomo-tui-vX.Y.Z-aarch64-unknown-linux-gnu.tar.gz` |
| macOS Apple Silicon / Intel | `…-aarch64-apple-darwin.tar.gz` / `…-x86_64-apple-darwin.tar.gz` |

```bash
shasum -a 256 -c mihomo-tui-vX.Y.Z-x86_64-unknown-linux-gnu.tar.gz.sha256
xattr -d com.apple.quarantine ./mihomo-tui     # macOS の初回起動（未署名）
```

### ソースから

```bash
git clone https://github.com/DeltelecAAA/mihomo-tui
cd mihomo-tui
cargo build --release        # target/release/mihomo-tui
cargo test                   # 370 のテスト。実コアの E2E は既定でスキップ
```

Rust **1.85+**（edition 2024）が必要です。

### コアの用意

次の順に探し、見つからなければ期待したパスをそのまま画面に出します：

1. 設定の `core path`
2. `<設定ディレクトリ>/bin/mihomo`（Windows は `mihomo.exe`）
3. `PATH` 上の `mihomo`

```powershell
New-Item -ItemType Directory -Force "$env:APPDATA\mihomo-tui\bin"
Copy-Item .\mihomo-windows-amd64-compatible.exe "$env:APPDATA\mihomo-tui\bin\mihomo.exe"
```

---

## クイックスタート

```text
mihomo-tui                          # 既定の設定ディレクトリ
mihomo-tui --config-dir D:\clash-data
mihomo-tui --lang ja                # 今回の実行だけ日本語
mihomo-tui doctor                   # 環境チェック（コア/ポート/geo/購読/API/システムプロキシ）
```

1. `3` で購読ページ、`a`、URL を貼るかローカル YAML のパスを入力して Enter
2. Enter で適用。コアが動いていなければ自動で起動します（設定で無効化可）
3. `1` でホームに戻って状態確認、`2` でプロキシ：`j/k` でグループ、`Enter` でノード一覧へ、もう一度 `Enter` でノード選択
4. `t` でカーソルを測定、`T` でグループ全体。`i` でホームの出口 IP を更新
5. `q` で終了（コアが動いていれば確認します）。既定では**コアは動き続け**、次回起動時に `pid … · started earlier` と表示して引き継ぎます

---

## キー

| 範囲 | キー | 動作 |
| --- | --- | --- |
| 共通 | `1`–`6` | タブへ移動 |
| | `[` `]` | 前 / 次のタブ |
| | `m` / `M` | モードを循環 / 一覧から選択 |
| | `p` | システムプロキシの切替 |
| | `s` / `S` | コアの起動・停止 / 再起動 |
| | `r` | 現在のタブを更新 |
| | `?` | ヘルプ（7 セクションの完全なキー表） |
| | `q` / `Ctrl+C` | 終了 |
| ホーム | `j k` `g G` `PgUp/PgDn` `Ctrl+d/u` | スクロール / 先頭・末尾 / ページ |
| | `t` / `i` | TUN の切替 / 出口 IP の更新 |
| | `u` / `U` | 選択中 / 全ての購読を更新 |
| プロキシ | `j k ↑ ↓` `g G` `Ctrl+d/u` | 移動 / 先頭・末尾 / 10 行 |
| | `Enter` `l` `h` `Tab` | ノードペインへ / グループへ戻る / フォーカス移動 |
| | `t` / `T` | カーソル / グループ全体を測定 |
| | `o` | 並び順：購読順 → 遅延 → 名前 |
| | `.` `Space` | 使用中のノードへ移動 |
| | `/` | ノードの絞り込み、`Esc` で解除 |
| 購読 | `Enter` `a` `u` `U` `d` `R` | 適用 / 追加（URL かパス）/ 更新 / 全て更新 / 削除 / 改名 |
| 接続 | `x` `X` `o` `Enter` `/` | 閉じる / 全て閉じる / 並び替え / 詳細 / 絞り込み |
| ログ | `j k g G` `PgUp/PgDn` `f` `c` `/` `Enter` | 移動 / 追従の停止 / 消去 / 絞り込み / 全体表示 |
| 設定 | `h l` `Tab` | 前 / 次のカード |
| | `j k` `g G` | 行の移動 / 先頭・末尾（最終行で `j` を押すと次のカードへ） |
| | `Enter` | 開く・編集する・その場で切り替える |
| | `i` | カーソル行の説明（末尾に `?` のある行） |
| | `Esc` | ポップアップや選択肢を閉じる。**設定ページの `Esc` は終了しません** |
| 入力 | `Enter` `Esc` `Ctrl+U` `Ctrl+W` | 確定 / 取消 / 行頭まで削除 / 単語削除 |

**貼り付け**はブラケットペーストを使用：貼り付けたブロックはテキストとして挿入され、途中の改行が `Enter` として解釈されることはありません。

---

## 設定

```text
<設定ディレクトリ>/
├── settings.yaml          設定
├── profiles.yaml          購読インデックス（名前/URL/時刻/通信量/期限/更新間隔）
├── profiles/<uid>.yaml    購読の生データ（Clash YAML、そのまま保存）
├── runtime/
│   ├── config.yaml        購読 + 設定から生成（適用のたびに書き直し）
│   └── core.json          コアの所有記録（pid/生成時刻/api/secret/設定ハッシュ）
├── logs/
│   ├── app.log            アプリログ（tracing、UTF-8、ANSI なし）
│   └── core.log           コアログ（8 MB でローテート）
└── bin/mihomo             任意：ここに置けば PATH 設定が不要
```

設定ディレクトリの優先順位：`--config-dir` > `MIHOMO_TUI_CONFIG_DIR` > **ポータブルマーカー** > プラットフォーム既定
（Windows `%APPDATA%\mihomo-tui`、macOS `~/Library/Application Support/mihomo-tui`、その他 `$XDG_CONFIG_HOME/mihomo-tui`）。

**ポータブルモード**：実行ファイルの隣に `portable`（`portable.txt` でも可）という空ファイルを置くと、設定は `%APPDATA%` ではなく同じディレクトリの `data/` に保存されます。展開してそのまま実行、`data/` を消せば初期化 —— USB メモリや隔離した検証に向いています。

```yaml
core_path: null                 # null = 自動探索
mixed_port: 7890
api_host: 127.0.0.1
api_port: 9090
secret: <ランダムな 16 桁の 16 進数>
mode: rule
log_level: info
allow_lan: false
test_url: https://www.gstatic.com/generate_204
test_timeout_ms: 5000
subscription_ua: clash.meta/v1.19.34
download_via_core: false        # true = ローカルの mixed ポート経由で購読を取得
auto_start_core: true
stop_core_on_exit: false        # false = 画面を閉じてもコアは動き続ける
unified_delay: true
tun: false
ip_lookup: true
ip_lookup_url: https://ipinfo.io/json
ipv6: null                      # null = 購読に従う。true/false = 強制
language: ""                    # "" = システムに従う。en / zh-CN / ja
mouse: false                    # マウス報告。オンにすると端末自身の選択・スクロールは効かなくなる
start_tab: home                 # タブの id（翻訳されるタイトルではない）
```

> `ipv6: null` は**このキーを書かない**という意味です。以前のバージョンは無条件に `false` を書いていたため、購読が意図的に有効にした IPv6 を黙って切っていました。

---

## 仕組み

```text
main ── clap ── Paths / Settings / ProfileStore
  │
  ├── ui (ratatui)  ← App（状態機械） ← Event ←┐
  │        │                                    │
  │        └──── Command ────► Controller ──────┘
  │                              │
  │                              ├── Api（mihomo REST、reqwest/rustls）
  │                              ├── CoreProcess（detach した子プロセス + ログポンプ）
  │                              ├── ProfileStore（インデックス + YAML ファイル）
  │                              └── runtime_config / subscription / system_proxy
  └── tui（端末のライフサイクル、キー入力スレッド、イベントループ、サイズ検出）
```

- **MVU**：`App::update(Event) -> Vec<Command>` は純粋な状態機械で、ネットワークにもディスクにも触れません。だから 336 の単体テストが合成イベントで回せます
- **非ブロッキング**：I/O はすべて controller のタスクにあり、結果は `Event` で戻ります。コアや購読がどれだけ遅くてもキー入力は固まりません
- **必要なときだけ再描画**：1 Hz の通信量とコアログは、そのページだけを再描画します。バーストは 1 フレームにまとめます
- **端末のライフサイクル**：raw モード、代替画面、UTF-8 コードページ、ブラケットペーストは必ず対で入り、対で戻します。`SIGTERM` / `SIGHUP` でも端末を戻してから終了します

### 使用する mihomo API

| メソッド | パス | 用途 |
| --- | --- | --- |
| GET | `/version` | 準備完了の判定、コアのバージョン |
| GET | `/proxies` `/providers/proxies` | グループとノード |
| PUT | `/proxies/{group}` | ノード選択（20 秒タイムアウト、コアのヘルスチェックを許容） |
| GET | `/proxies/{name}/delay` | 単一ノードの遅延 |
| GET | `/providers/proxies/{p}/{n}/healthcheck` | provider ノードの遅延 |
| GET | `/group/{name}/delay` | グループ全体の遅延 |
| PATCH | `/configs` | モード切替、TUN 切替 |
| PUT | `/configs?force=true` | 生成した設定のホットリロード |
| GET / DELETE | `/connections[/{id}]` | 接続の一覧と切断 |

パスの各セグメントは `reqwest::Url` でエンコードするので、CJK・空白・スラッシュを含むグループ名でも壊れません。

---

## 多言語

```text
src/i18n/
├── mod.rs        t / t_args / t_count / canonical / resolve / set_lang
├── en.yaml       488 キー（基準）
├── zh-CN.yaml    简体中文
└── ja.yaml       日本語
```

- カタログは `include_str!` で**コンパイル時に埋め込み**、`serde_yaml_ng` で一度だけ解析します。実行時の I/O も新しい依存もありません
- キーが無ければ英語へ、それも無ければキー名そのものを表示し、`warn!` は一度だけ —— 訳し漏れはスクリーンショットで一目で分かります
- 複数形（`2 ノード`）、相対時刻（`3 分前`）、`{n}` `{name}` のプレースホルダはすべてテストで守られています
- テスト中の言語は **thread-local** なので、言語を切り替えるテストが他のテストのアサーションを汚しません
- 言語の追加は YAML 一つと `CATALOGS` の一行。キー集合の不一致、プレースホルダの消失、空文字はその場でテストが落とします

**意図的に英語のまま**：`tracing` のログ（`logs/app.log`）、`doctor` のパス・ポート・バージョン、`--help` の引数名 —— 不具合報告で共有できる共通語だからです。

---

## 品質

```text
336 単体テスト   設定生成、購読解析、コアの所有、ログ tail、i18n、セル幅、設定の検証……
29  フレームテスト 6 タブ × 複数サイズで、文字・枠・色・切り詰めを検証
4   ANSI テスト   エスケープ列を直接検査：カラーモードで faint を出さない、単色で色コードを出さない
1   端到端テスト  実コア：起動 → グループ取得 → ノード選択 → 測定 → モード切替 → 購読追加 → ホットリロード → 停止
```

CI（Ubuntu / Windows / macOS）：

```text
cargo fmt --all --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
cargo build --release --locked
```

プラットフォーム固有のコードは実際にコンパイルされています：`#[cfg(target_os = "macos")]` の `networksetup` 経路、Linux のケーパビリティ読み取り、Windows のレジストリ + WinINET。それぞれの runner でビルドされテストされます。日付は UTC で描画するので、どのタイムゾーンでも結果は同じです。

---

## 既知の制限

- **マウスは既定でオフ**：オンにするとクリックで行を選び、ダブルクリックで実行、ホイールで一覧を移動できます。代わりに端末自身のテキスト選択とスクロールバックは使えなくなります（マウス報告の仕様）。設定の `アプリ · マウス`、または 1 回だけなら `--mouse` で有効化できます
- **「文字だけコピー」は未対応**：端末の選択はセル単位なので、ドラッグすると枠や余白も付いてきます。回避策（マウスを引き取る / 行単位のコピーキー）は同じ文書に
- **TUN には管理者権限が必要**：Windows はコアと同じ場所に `wintun.dll`、Linux は root か `setcap cap_net_admin,cap_net_raw+ep`、macOS は `sudo`
- **出口 IP は外部サービス依存**：既定は `ipinfo.io` で、要求はローカルプロキシ経由。無効化もアドレス変更も可能
- **購読の資格情報は平文**：`profiles/` にノードのパスワードがそのまま入るので、ファイル権限に注意
- **単一インスタンスロックは無し**：2 つ目のプロセスは `core.json` 経由で同じコアを引き継ぎます。記録の無い他人のコアは読み取り専用で引き継ぎます
- **画面の状態は永続化しない**：タブ、カーソル、絞り込みは再起動で既定に戻ります（プロキシの状態はコアが持つので影響なし）
- **一部の端末**（winpty や古い conhost の転送）は実際のウィンドウと異なるサイズを報告するため、ずれることがあります。Windows Terminal、iTerm2、Kitty、Alacritty、GNOME Terminal では問題ありません

---

## ドキュメント

| 文書 | 内容 |
| --- | --- |
| [docs/AUTOSTART.md](docs/AUTOSTART.md) | ログイン時の自動起動：systemd user unit / Windows タスクスケジューラ / launchd、`daemon` の終了コード契約 |
| [docs/LINUX-TESTING.md](docs/LINUX-TESTING.md) | Linux でシステムプロキシ・TUN・コアの引き継ぎを項目ごとに検証 |
| [docs/RELEASING.md](docs/RELEASING.md) | パッケージング、CI マトリックス、リリースチェックリスト |
| [docs/screenshots.txt](docs/screenshots.txt) | 全画面のフレーム（サンプルプログラムが生成） |
| [docs/mihomo-tui-analysis.md](docs/mihomo-tui-analysis.md) | コード構造・業務ロジック・UI のレビュー |
| [docs/mihomo-tui-fix-plan.md](docs/mihomo-tui-fix-plan.md) | そのレビューに対する修正計画と実施記録 |
| [docs/mihomo-tui-i18n-plan.md](docs/mihomo-tui-i18n-plan.md) | 多言語の設計と実装状況 |
| [docs/mihomo-tui-mouse-plan.md](docs/mihomo-tui-mouse-plan.md) | マウス対応の設計と実装状況 |

---

## License

MIT。mihomo コアは [MetaCubeX/mihomo](https://github.com/MetaCubeX/mihomo) が自身のライセンスで提供しています。



