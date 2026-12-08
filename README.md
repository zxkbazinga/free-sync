# FreeSync

把电脑本地文件夹同步到群晖 NAS 的 WebDAV 目录。**同步方向**（单向 / 双向）与**同步时机**（实时 / 每 N 分钟 / 每天 HH:MM）可独立组合，可后台常驻与开机自启；所有覆盖/删除操作都会先把旧版本自动备份下来。

基于 **Tauri 2 + React + Rust** 构建，单个应用覆盖 macOS / Windows / Linux，界面针对 macOS 做了重点设计（Overlay 标题栏、毛玻璃侧栏、系统托盘、亮暗主题）。

## 功能

- **方向 · 单向**：本地 → NAS，NAS 上出现的新文件不会下载到本地。
- **方向 · 双向**：两端互相同步，以修改时间较新的一方为准。
- **时机 · 实时**：监听本地变化，合并 900ms 内的连续事件后立即同步；双向时还会每 30 秒轮询 NAS 侧变化。
- **时机 · 每 N 分钟 / 每天 HH:MM**：按计划执行完整比对，提供 5/15/30/60 分钟快捷选项。
- **冲突备份**：覆盖或删除前，把被覆盖的一方复制到 `backups/<任务>/<时间戳>/`，并在「冲突与备份」页留档，可一键打开备份目录。
- **删除同步**：可选开启。借助同步基线判断「哪一端真正删除了文件」，避免把新增文件误判为删除。
- **排除规则**：支持 `*` 通配符，例如 `.DS_Store`、`node_modules`、`*.tmp`。
- **自签名证书**：可选项，方便使用自签 HTTPS 的 NAS。
- **后台运行**：关闭窗口默认收进托盘，同步引擎持续运行；托盘菜单可显示窗口或立即同步全部任务。
- **开机自启**：在设置中一键开启，登录后自动在后台启动（macOS 使用 LaunchAgent）。
- **可观测性**：传输记录、任务状态、进度与错误信息实时推送到界面。

## 快速开始

需要 Node.js 20+、Rust 1.77+，macOS 还需要 Xcode Command Line Tools。

```bash
npm install
npm run tauri:dev
```

打当前平台安装包（macOS 会自动额外生成 dmg）：

```bash
npm run build:installers
```

产物位置：

- macOS：`src-tauri/target/release/bundle/dmg/` 与 `macos/`
- Windows：`src-tauri/target/release/bundle/msi/` 与 `nsis/`
- Linux：`src-tauri/target/release/bundle/deb/` 与 `appimage/`

> macOS 的 dmg 由 `scripts/package_mac_dmg.sh` 用 `hdiutil create -srcfolder` 制作。
> Tauri 内置的 create-dmg 脚本依赖旧版 hdiutil 行为，在 macOS 27 上会挂载检测失败，因此这里绕开了它。
> 打包前会对 `.app` 做代码签名并清除隔离属性，避免本机打开时提示“应用已损坏”。

## 首次使用

1. 打开应用，点击「新建任务」。
2. 选择本地文件夹，填写任务名称。
3. 选择同步方向和时机：
   - **方向**：单向（本地 → NAS）或双向（两端互相同步）。
   - **时机**：实时、每 N 分钟（默认 5 分钟）或每天固定时间。
   - 两者可自由组合，例如「单向 + 实时」用于即时备份，「双向 + 每 30 分钟」用于多设备协同。
4. 填写 WebDAV 地址（例如 `https://nas.example.com:5006/webdav`）、远端目录（例如 `Sync/Photos`）、账号密码。
5. 点击「测试连接」确认可访问，然后保存。

> 群晖需在「控制面板 → 文件服务 → WebDAV」中启用 WebDAV，HTTPS 默认端口为 5006。

## 三平台安装包（GitHub Actions）

推送 `v*` 标签即可触发 `.github/workflows/build.yml`：

```bash
git tag v0.1.0
git push origin v0.1.0
```

三个 job 会并行构建并上传：

| 平台 | 产物 | Target |
| --- | --- | --- |
| macOS | `.dmg` + `.app`（universal，Intel/Apple Silicon 通吃） | `universal-apple-darwin` |
| Windows | `.msi` + `.exe`（NSIS） | `x86_64-pc-windows-msvc` |
| Linux | `.deb` + `.AppImage` | `x86_64-unknown-linux-gnu` |

同时会创建/更新一个**草稿 Release**，并把安装包作为附件上传；每条流水线也会上传 GitHub Actions Artifacts，方便不发布时直接下载。

也可以从 Actions 页面手动触发 `workflow_dispatch`。

### macOS 签名

CI 默认使用 **ad-hoc 签名** 并清除 `com.apple.quarantine`，可避免本机出现“应用已损坏”的误报。要把安装包发给别的 Mac 使用，仍建议使用 Apple Developer ID 并做公证：

1. 从 Apple Developer 下载「Developer ID Application」证书，导出为 `.p12`。
2. 在仓库 Settings → Secrets and variables → Actions 中添加：
   - `MACOS_CERT_P12_BASE64`：`base64 -i cert.p12 | tr -d '\n'` 的结果
   - `MACOS_CERT_PASSWORD`：p12 密码
   - `MACOS_SIGNING_IDENTITY`（可选）：证书中的完整身份名称，默认自动匹配 `Developer ID Application`
3. 重新触发构建，workflow 会用正式证书签名；公证还需额外配置 Apple ID 与 App 专用密码，当前未内置。

## 目录结构

```
src/                      React 界面
  components/             侧栏、概览、任务、编辑器、记录、冲突、设置
  lib/api.ts              Tauri invoke / 事件封装
src-tauri/src/
  engine.rs               同步引擎：文件监听、调度、决策、备份
  webdav.rs               WebDAV 客户端（PROPFIND/GET/PUT/MKCOL/DELETE）
  state.rs                应用状态、事件推送、备份写入
  store.rs                配置 / 基线 / 冲突记录持久化
  models.rs               数据模型
  commands.rs             Tauri 命令
  lib.rs                  应用入口、托盘、窗口行为
scripts/generate_icons.py 图标生成脚本
```

## 同步判定规则

- 两端都有同一路径且大小、修改时间差在 2.5 秒内 → 视为一致。
- 时间差更大 → 较新的一方覆盖另一方，覆盖前备份旧文件。
- 大小不同但时间接近 → 本地优先并备份远端。
- 一端缺失：结合上次同步基线判断是「新增」还是「删除」。开启删除同步时，删除前也会备份幸存文件。
- 目录类型冲突（一端是文件、一端是目录）→ 跳过并记录警告，不做破坏性操作。
- 双向 + 实时：本地变化由文件监听即时触发，NAS 侧变化由每 30 秒的远端轮询发现。

## 已知限制

- WebDAV 账号密码保存在本机应用数据目录的 `config.json` 中（未接入系统钥匙串）。请勿在多用户共享的机器上保存敏感凭据。
- WebDAV 的 `Last-Modified` 精度为秒；时间误差 2.5 秒内且大小相同的文件会被视为一致。
- 未配置 Developer ID 与公证时，macOS 安装包为 ad-hoc 签名；下载到别的 Mac 仍可能被 Gatekeeper 拦截，需要手动放行。
- 未在 macOS 真机 NAS 环境做端到端回归测试，建议先用测试目录验证。

## 许可证

MIT
