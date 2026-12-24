> [!IMPORTANT]
> **投票：Tai 的 logo 用哪个？** 有人提了一个新 logo，来[讨论 #439](https://github.com/woijfwefw/Tai/discussions/439) 选一个你喜欢的。
>
> **征求意见：极简模式应该保留哪些内容？** 有用户觉得现在的面板内容太多，我们打算加一个只留基本内容的极简模式。想留下什么、怎么切换，欢迎到 [#432](https://github.com/woijfwefw/Tai/issues/432) 里说说。

<div align="center">
    <p><a href="README.md">English</a> | 简体中文</p>
    <img src="rust/app/public/logo.png" alt="Tai" width="96"/>
    <h1>Tai - Windows 软件与网站使用时长统计</h1>
    <p>在 Windows 上统计软件使用时长和网站浏览时长，数据只存在本地。</p>
    <p>2.0 用 Rust + Tauri 重写：更轻、更快，换上了全新的界面，可以直接读取 1.x 的数据。</p>
</div>

## 界面预览

<table>
  <tr>
    <td align="center" colspan="2"><b>概览</b>：屏幕时间、洞察、时段热力、分类、网站、应用排行和走势，一屏看完</td>
  </tr>
  <tr>
    <td colspan="2" align="center"><img src="docs/screenshots/overview.png" alt="概览" width="800"/></td>
  </tr>
  <tr>
    <td align="center" colspan="2"><b>深色模式</b>：跟随系统，也可以手动切换</td>
  </tr>
  <tr>
    <td colspan="2" align="center"><img src="docs/screenshots/overview_dark.png" alt="深色模式" width="800"/></td>
  </tr>
  <tr>
    <td align="center" colspan="2"><b>明细 · 应用</b>：用过的全部应用，按小时分组；右侧看几点用、常一起用的、零碎程序、从哪天开始用的</td>
  </tr>
  <tr>
    <td colspan="2" align="center"><img src="docs/screenshots/apps.png" alt="明细 · 应用" width="800"/></td>
  </tr>
  <tr>
    <td align="center" colspan="2"><b>明细 · 网站</b>：直接显示看过的网页标题</td>
  </tr>
  <tr>
    <td colspan="2" align="center"><img src="docs/screenshots/sites.png" alt="明细 · 网站" width="800"/></td>
  </tr>
  <tr>
    <td align="center"><b>应用详情</b></td>
    <td align="center"><b>网站详情</b></td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/app_detail.png" alt="应用详情" width="400"/></td>
    <td><img src="docs/screenshots/site_detail.png" alt="网站详情" width="400"/></td>
  </tr>
  <tr>
    <td align="center" colspan="2"><b>分类</b>：时间花在哪几类、近 13 个月占比、分类大事记、每天用得最多的是哪类，左下帮你先归大头</td>
  </tr>
  <tr>
    <td colspan="2" align="center"><img src="docs/screenshots/categories.png" alt="分类" width="800"/></td>
  </tr>
  <tr>
    <td align="center"><b>分类成员</b></td>
    <td align="center"><b>设置</b></td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/members.png" alt="分类成员" width="400"/></td>
    <td><img src="docs/screenshots/settings.png" alt="设置" width="400"/></td>
  </tr>
</table>

## 功能

| 功能 | 说明 |
| --- | --- |
| 软件时长 | 记录前台窗口的使用时长，按小时汇总；离开电脑时自动停止计时（可关闭，多久算离开可以自己选），用手柄操作也算在用 |
| 摄像头在座检测 | 可选功能，默认关闭。键鼠只空闲了一会儿（默认 60 秒）时后台抓一帧摄像头，判断标定区域里有没有人；连续几次没人就立刻算离座，不用再等满空闲时间。摄像头按拍照的方式用——每次只开 1~2 秒、拍一张就释放设备，不独占、指示灯不长亮；画面不保存、不联网，判不出来时自动退回原来的规则 |
| 健康提醒 | 可选功能，默认只开三条。久坐、起身、远眺、连续打字、注意力涣散、回来播报、喝水、夜深了 8 条规则各自有阈值和冷却；显示形式可选角落横幅、置顶卡片、全屏遮罩或系统通知（发不出去自动退回横幅）。横幅和卡片都不抢焦点，勿扰时段、锁屏、离开时自动闭嘴。提醒内容只在界面上停留，不进数据库 |
| 定时闹钟 | 可选功能，默认开着但没有条目。自己写 cron（标准五段：分 时 日 月 周，支持 `* , - /` 和英文名），到点弹一条卡片、横幅、遮罩或系统通知；可以提前几分钟挂一个常驻倒计时卡片，也可以设成「必须点知道了才走」。与健康提醒各自独立，只是共用同一个弹层窗口，不读统计、不写库 |
| 网站时长 | 配合浏览器扩展（Chrome / Edge / Firefox）记录每个网页的浏览时长和标题 |
| 窗口明细 | 同一个软件里每个窗口（文档、小程序、模拟器等）各用了多久；可以按标题把窗口算进别的分类 |
| 时间范围 | 所有页面都可以按 日 / 周 / 月 / 年 / 自定义 查看，并和上一段时间对比 |
| 洞察 | 用大白话告诉你今天和平时有什么不同，比如"比平时多用了 1.5 小时" |
| 分类 | 给应用和网站分类；按名称、运行目录或网址写规则自动归类；网站可以算进应用分类，时间从浏览器里分出来；未分类的大头一目了然，可批量归类、拖拽归类、撤销 |
| 合并应用 | 软件改名后变成两个时，右键并成一个，以后用旧名字启动也算在一起；合并前自动备份 |
| 过滤与白名单 | 按进程名、网址或正则表达式忽略不想统计的软件和网站；也可以只统计白名单里的软件或网站 |
| 关联进程 | 多屏工作时，让一组软件同步累计时长 |
| 使用时长提醒 | 给应用、网站或分类设每天的分钟数，当天用到了就弹 Windows 通知 |
| 实时显示 | 在任务栏上看正在用的应用用了多久，在桌面上放一块今天的总时长、分类和每小时用量；两个默认都关闭，在 设置 → 实时显示 里打开 |
| 备份与合并 | 自动备份到你选的文件夹（可以放在网盘里）；另一台电脑的记录可以合并进来，不会重复计算 |
| 数据导出 | 把指定时间段的数据导出为 CSV（UTF-8 带 BOM，Excel 可直接打开），也可以复制成表格直接粘贴 |
| 语言 | 简体中文和英文。新安装时跟随 Windows，可以在 设置 → 常规 里切换 |
| 外观 | 浅色 / 深色 / 跟随系统，图表颜色取自各应用和网站的图标；可以调界面缩放、字体和圆角 |

## 快速开始

### 1. 安装

#### 下载安装包（推荐）

1. 打开 Release 页面：https://github.com/woijfwefw/Tai/releases
2. 在最新版本的 `Assets` 里任选一个下载：
   - `Tai_x.y.z_x64-setup.exe`：安装版，装到当前用户目录，不需要管理员权限；升级时直接覆盖安装，数据会保留
   - `Tai_x.y.z_x64_portable.zip`：免安装版，解压到任意文件夹后运行 `tai-app.exe`，数据保存在 exe 同目录
3. 启动后系统托盘里会出现 Tai 图标

#### 用 Scoop 安装

```powershell
scoop bucket add tai https://github.com/woijfwefw/Tai
scoop install tai/tai
```

升级前先退出 Tai（托盘图标右键退出），再运行 `scoop update tai`。数据保存在 Scoop 的 `persist\tai` 文件夹里，升级不会丢。

winget 还在准备中，暂时不能用它安装。

> 不需要以管理员身份运行 Tai，以管理员权限运行的软件也能统计。给 Tai 勾选「以管理员身份运行」后，Windows 登录时会拦下它，开机自启会失效。
>
> 2.0 需要 Microsoft Edge WebView2 运行时。Windows 10 / 11 一般已自带；安装包检测到缺少时会自动下载。

### 2. 启用网站统计（可选）

1. 在 设置 → 网站统计 中打开「启用网站浏览统计」
2. 安装浏览器扩展：
   - Chrome / Edge：
     1. 在 [Releases](https://github.com/woijfwefw/Tai/releases/latest) 下载 `Tai_extension_chrome_x.y.z.zip`，解压到一个固定的文件夹（装好后不要删）；也可以直接用源码里的 [WebExtensions/Chrome](WebExtensions/Chrome) 文件夹
     2. 打开 `chrome://extensions`（Edge 是 `edge://extensions`），打开「开发者模式」
     3. 点「加载已解压的扩展程序」（Edge 叫「加载解压缩的扩展」），选择刚才的文件夹
     4. 这样装的扩展不会自动更新：Tai 出新版后，下载新的压缩包覆盖这个文件夹，再在扩展页面点一下扩展上的刷新按钮
   - Firefox：在 Mozilla 扩展商店安装 [Tai Sentry](https://addons.mozilla.org/firefox/addon/tai-sentry/)（社区维护）。商店里的 0.2 版在你离开电脑再回来后，要切换一次标签页或窗口才会继续计时；仓库里的 [WebExtensions/Firefox](WebExtensions/Firefox) 已经改好这一点，但还没有上架
3. 扩展通过本机的 `ws://127.0.0.1:8908/TaiWebSentry` 把当前网页的浏览时长发给 Tai，不经过任何外部服务器

### 3. 导入旧数据、换电脑

**从 1.x 迁移**

1. 先退出 1.x（托盘图标右键退出）
2. 第一次启动 2.0 时，会自动找到 1.x 的数据并询问是否导入（记录、图标、设置）。导入只是复制，旧版的文件不会改动
3. 没有自动找到时，可以在 设置 → 数据 → 导入数据 里选择 1.x 的文件夹
4. 导入后记得关掉 1.x 的开机自启，否则两个版本会同时运行（导入完成时也会提示）

**合并还是替换**

2.0 里已经有记录时，导入前可以选：

- **合并**：把那份数据里这里没有的记录加进来，设置保持不变。同一份数据导入多次也不会重复计算。两台电脑同一时段都在用时，时长会相加，每个应用每小时最多算 1 小时
- **替换**：用那份数据换掉现在的全部记录和分类

两种方式都会先把现在的记录备份到 `Data\backup`。

**备份和恢复**

在 设置 → 数据 → 自动备份 里选一个文件夹，Tai 会定期把记录另存一份，放在网盘同步文件夹里也可以。要恢复时，在 导入数据 里选那个备份文件，再选「替换」。备份只含记录和分类，不含设置、图标和窗口标题。

**只带走分类**

设置 → 数据 → 分类 可以把分类、归类规则和各应用、网站的归类导出成一个文件，在另一台电脑上导入。文件里有应用名、网站域名和按窗口标题归类的文字，没有时长。

### 4. 卸载

1. 在 设置 → 启动 中关闭「开机自启动」（如果开了）
2. 卸载程序，或者直接删除程序目录

## 从源码运行（开发者）

### 环境要求

- Windows 10 / 11（x64）
- [Rust](https://www.rust-lang.org/tools/install)：版本由 `rust/rust-toolchain.toml` 固定，rustup 会自动安装
- [Node.js](https://nodejs.org/) 20.19+ 或 22.12+
- Microsoft C++ 生成工具和 WebView2，参考 [Tauri 环境准备](https://tauri.app/start/prerequisites/)
- Tauri CLI（可选）：`cargo install tauri-cli --version "^2" --locked`；不装的话把下面的 `cargo tauri` 换成 `npm run tauri`

### 克隆项目

```bash
git clone https://github.com/woijfwefw/Tai.git
cd Tai/rust/app
```

### 安装前端依赖

```bash
npm ci
```

### 启动开发模式

```bash
cargo tauri dev
# 或者用项目自带的 Tauri CLI，不用另外安装：
npm run tauri dev
```

开发时建议把数据目录指到一个单独的文件夹，以免影响正在使用的 Tai：

```powershell
$env:TAI_ROOT = "D:\tai-dev"; cargo tauri dev
```

### 运行测试

```bash
cd rust
cargo test -p tai-core
cargo clippy -p tai-core -p tai-app
```

### 打包

```bash
cd rust/app
cargo tauri build
```

输出位置：`rust/target/release/bundle/nsis/Tai_<version>_x64-setup.exe`，程序本体是 `rust/target/release/tai-app.exe`

### 发布新版本

1. 改版本号（同时改 `tauri.conf.json`、`package.json`、`package-lock.json`、`Cargo.toml` 和 `Cargo.lock`）：

   ```bash
   node rust/scripts/set-version.mjs x.y.z
   ```

2. 提交改动并推送，然后打标签并推送标签：

   ```bash
   git push
   git tag vx.y.z
   git push origin vx.y.z
   ```

3. GitHub Actions 会自动打包，并创建一个草稿 Release，附带安装版、免安装版（各有一个 `.sha256` 校验文件）和浏览器扩展
4. 到 Release 页面检查说明和文件，没问题就点发布
5. 发布后更新 Scoop 和 winget 的清单，步骤见 [packaging/README.md](packaging/README.md)

> 只想试打包、不发布：在 GitHub 的 Actions → Release 里点 Run workflow（workflow 文件要先合并到 master 才有这个按钮），打包好的文件在这次运行的 Artifacts 里下载。
>
> 标签和三处版本号对不上时，打包会直接失败并提示。

### 项目结构

| 目录 | 内容 |
| --- | --- |
| `rust/crates/tai-core` | 核心：前台窗口追踪、SQLite 存储、统计查询、配置、网站扩展的 WebSocket 服务 |
| `rust/app/src-tauri` | Tauri 外壳：窗口、托盘、单实例、开机自启、命令接口 |
| `rust/app/src` | 界面：Vue 3 + TypeScript |
| `rust/app/locales` | 各语言的界面文字 |
| `rust/app/design` | 各页面的设计说明 |
| `WebExtensions` | Chrome / Edge 与 Firefox 浏览器扩展 |
| `bucket`、`packaging` | Scoop 和 winget 的安装清单 |
| `Core`、`UI`、`Updater` | 1.x 的 C# / WPF 版本源码 |

## 数据与隐私

- 所有数据都保存在本机程序目录下的 `Data\data.db`（不加密的 SQLite）和 `Data\AppConfig.json` 里
- 窗口标题（如文档名、聊天窗口名）只保存在本机，可在设置里关闭，也可以排除单个应用。浏览器和密码管理器默认不记录。自动备份不含窗口标题；导出的 CSV 和分类文件可能含有
- Tai 只在两种情况下联网：开启网站统计后下载网站图标；你点「检查更新」或打开「启动时检查更新」（默认关闭）时，向 GitHub 查询最新版本和更新内容
- Tai 不会收集或上传你的任何信息
- 网站扩展只和本机的 Tai 通信
- 摄像头在座检测需要你主动开启才生效：像素只在内存里参与计算，**磁盘上不保存任何画面**（标定框的底图是现拍现给、随窗口关闭消失；早期版本写下的 `Data\Presence\calibrate.png` 会自动删除）；每次判定只开摄像头 1~2 秒，拍一张就释放设备；判定结果不联网、不进数据库。设置里的「留最新一张完整画面」是给排查用的唯一例外，关掉本项或关掉功能就会删掉
- 健康提醒的「连续打字」规则需要你开启那条规则才会装一个只统计**按键次数和时刻**的系统钩子（不读按了什么键、更不读输入内容）；关掉这条规则钩子立刻摘掉。今天提醒过什么只存在内存里，重启即清

## 免责声明

1. 本项目为开源工具，按现状提供，不对统计结果的准确性、完整性作任何保证。
2. 统计数据可能包含个人隐私（如网页标题、窗口标题、软件使用记录），请妥善保管 `Data` 目录，分享截图或导出文件前请自行检查。
3. 请在遵守所在地法律法规和单位规定的前提下使用本项目。

## 致谢

1. **[Planshit/Tai](https://github.com/Planshit/Tai)**：Tai 1.x 原作者
2. **[Tauri](https://tauri.app/)**
3. **[Vue](https://vuejs.org/)**
4. **[rusqlite](https://github.com/rusqlite/rusqlite)**

## 贡献

欢迎提交 Issue 和 Pull Request 来改进这个项目，中文、英文都可以。想增加一种语言，见 [docs/translating.md](docs/translating.md)。
