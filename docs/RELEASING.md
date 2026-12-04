# 发布与分发

面向维护者（也就是你）。用户侧的安装说明在 README 的「安装」一节。

## 1. 发什么

| 产物 | 谁用 | 放在哪 |
| --- | --- | --- |
| 每个平台一个归档 + `sha256` | 绝大多数人 | GitHub Releases |
| 源码（git tag） | 想自己编译 / 审代码的人 | GitHub 仓库 |
| `cargo install --git` | Rust 用户 | 仓库 URL |
| brew tap / scoop bucket / winget | 想一条命令装的人 | 各自的清单仓库（可选） |

**不要**把 mihomo 内核塞进归档：mihomo 是 GPL-3.0，本项目是 MIT，两者以「独立进程」协作，
打包分发内核文件需要额外履行 GPL 义务（附带源码或书面要约）。让用户自己下载内核，或者用
项目里已有的「内核缺失」提示把路径写清楚，是最省事的合规做法。

## 2. 发布流程

```powershell
# 1) 确认干净
cargo fmt --all --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked          # e2e 需要 MIHOMO_TUI_CORE，默认跳过

# 2) 升版本：Cargo.toml 的 version + CHANGELOG.md 顶部新增一条
#    0.1.0 → 0.2.0（有功能）/ 0.1.1（只修 bug）

# 3) 打标签并推送，CI 会构建 5 个目标并上传到该 tag 的 Release
git tag v0.2.0
git push origin main --tags

# 4) 等 Actions 绿了，在 Releases 页面检查产物
```

`release.yml` 的构建矩阵：

| target | runner | 说明 |
| --- | --- | --- |
| `x86_64-pc-windows-msvc` | windows-latest | Windows 10/11 通用 |
| `x86_64-unknown-linux-gnu` | ubuntu-22.04 | 用 22.04 构建是为了 glibc 2.35 的兼容下限 |
| `aarch64-unknown-linux-gnu` | ubuntu-22.04 + 交叉工具链 | 树莓派 / ARM 服务器 |
| `aarch64-apple-darwin` | macos-14 | Apple Silicon |
| `x86_64-apple-darwin` | macos-13 | Intel Mac |

归档名为 `mihomo-tui-vX.Y.Z-<target>.zip|tar.gz`，同目录下有 `.sha256`。
如果需要 musl 静态版（老发行版、Alpine），在矩阵里加 `x86_64-unknown-linux-musl` 并安装
`musl-tools`，或者在本地用 `cargo zigbuild --target x86_64-unknown-linux-musl` 自测。

## 3. 发布前的真机检查

CI 只能证明「能编译、单测过」。以下这些必须在真机上过一遍（每次大版本至少一次）：

- [ ] Windows Terminal 里直接双击 exe：CJK 不重叠、边框闭合、`--ascii` 正常；
- [ ] 首次运行、没有内核时：提示里给出的路径可直接复制去放 `mihomo.exe`；
- [ ] 首次运行、没有订阅时：Home 显示 `no subscription selected` 而不是空白；
- [ ] 关掉窗口后内核仍在跑（`doctor` 的 `core process` 行），重开能接管；
- [ ] `--no-color` / `NO_COLOR=1` 与 `--ascii` 组合；
- [ ] 60×16 与 52×14 两个尺寸：前者单栏可滚动，后者显示「Terminal too small」；
- [ ] 没有 TTY 时（`mihomo-tui | cat`）拒绝启动并提示用 `doctor`；
- [ ] `mihomo-tui doctor` 在「内核缺失 / 端口被占 / geo 数据缺失」三种情况下输出可读。

## 4. 平台备注

- **macOS Gatekeeper**：未签名/未公证的二进制首次运行会被拦，用户需要
  `xattr -d com.apple.quarantine ./mihomo-tui` 或右键「打开」。想彻底解决需要 Apple Developer
  ID 做 codesign + notarize；TUI 项目通常先不折腾，在 README 写清楚即可。
- **Linux**：glibc 版本见上表；静态 musl 版更适合跨发行版。
- **Windows**：不需要 VC++ 运行库（Rust 静态链接 CRT）；杀毒软件偶尔会误报「未知发布者」，
  有代码签名证书可以签，没有就在 README 里说明。
- **内核**：Windows 需要 `wintun.dll` 才能开 TUN（mihomo 官方压缩包自带），发行说明里要写。

## 5. 装包方式的后续项

这些不是发第一版必须的，但能让「发给别人用」更顺：

1. **Homebrew tap**：新建 `homebrew-tap` 仓库，写 `Formula/mihomo-tui.rb`，`brew install <you>/tap/mihomo-tui`；
2. **Scoop bucket**：`scoop bucket add <you> https://github.com/<you>/scoop-bucket` + manifest；
3. **winget**：向 `microsoft/winget-pkgs` 提 PR（需要 MSIX 或 exe 安装器/便携包）；
4. **AUR**：`mihomo-tui-bin` PKGBUILD 指向 Releases 里的 tar.gz；
5. **crates.io**：`cargo publish` 前补 `repository` / `homepage` 元数据，并确认 `cargo package` 里不含 `.dev/`、`docs/screenshots.txt` 可选包含。
