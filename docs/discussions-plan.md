# Tai 讨论区（Discussions）梳理报告

> 更新（2026-12）：窗口标题已决定读取，用来区分同一个应用里的文档、小程序和模拟器窗口。下面写着“不读窗口标题”的地方是当时的结论，已经作废。
>
> 更新（2026-12）：任务栏计时和桌面统计已决定做，放在 设置 › 实时显示，默认关闭。下面把 #364、#344、#39、#62 写成“不做”的地方已经作废。

一共 104 条讨论，每条都按 2.0（`rust/` 下的 Rust + Vue 代码）核对过。下面的结论和回复都只用梳理数据里的内容。这份报告只读，没有在 GitHub 上做任何改动，也没有改仓库里的文件。

---

## 1. 总览

### 按处理方式

| 处理方式 | 数量 | 说明 |
|---|---|---|
| 已解决，关闭（RESOLVED） | 26 | 2.0 已经做到了 |
| 回答后关闭（RESOLVED，Q&A 的同时标为答案） | 18 | 主要是使用问题，回复就是答案 |
| 过时，关闭（OUTDATED） | 20 | 1.x 的公告和 bug，2.0 重写后已经不存在 |
| 重复，关闭（DUPLICATE） | 11 | 和计划里的某个 issue 是同一个需求 |
| 不计划做，关闭（建议选 OUTDATED） | 17 | 关闭前请你确认，见第 4 节 |
| 做完再关 | 5 | #106、#148、#252、#410、#422 |
| 先保留 | 4 | #208、#279、#325、#374 |
| 先真机验证再关 | 2 | #401、#426 |
| 锁定 | 1 | #427（第三方下载推广） |
| 合计 | 104 | |

现在就能关的有 75 条（26 + 18 + 20 + 11）。另外 17 条「不计划做」等你确认后也可以关。其中 #192、#230、#239、#254 已经是关闭状态，补不补回复都行。

GitHub Discussions 的关闭理由里没有「不做」，这类讨论关闭时一律选 OUTDATED。

### 按类型

| 类型 | 数量 |
|---|---|
| 功能建议（idea） | 48 |
| bug 反馈 | 22 |
| 使用提问（question） | 19 |
| 公告（announcement） | 9 |
| 闲聊（chat） | 3 |
| 投票（poll） | 2 |
| 推广或有风险（spam-or-risky） | 1 |

---

## 2. 讨论里新冒出来、issue 计划里没有的功能（NEW）

### 一览

| 组 | 讨论 | 工作量 | 建议 | 放进哪一批 |
|---|---|---|---|---|
| A 覆盖层窗口透传 | #368、#410 | S–M | 做 | 第一批（#99 游戏与手柄组） |
| B 崩溃后自动重启 | #422、#426（相关 #113） | S | 做 | 第一批（#167 自启修正组） |
| C 网站时长读取时限幅 | #252 | S | 做 | 第一批 |
| D 设置说明和实际行为对不上 | #203、#192、#212、#113、#209 | S | 做 | 第一批（#167 自启修正组顺手改） |
| E 进程名匹配不区分大小写 | #387 | S | 做 | 第一批 |
| F 小时弹窗显示分类 | #148 | S | 做 | 第一批 |
| G 离开时长可以自己调 | #79 | S | 做 | 第一批（和 #99 改离开判断一起） |
| H 托盘提示显示今天用了多久 | #364 | S | 做 | 第一批（和 #206、#389 托盘一起） |
| I 托盘隐藏时少占 WebView2 内存 | #401 | S | 你来定（先量） | 第一批（和 #335 一起） |
| J 分类导出和导入 | #207 | S | 做 | 第二批（并进 #342） |
| K 按应用或网站清空任意时段 | #208 | S | 做 | 第二批 |
| L 网址白名单 | #325 | S | 做 | 第二批（和 #400 一起） |
| M 自定义应用图标 | #79 | S | 你来定 | 第二批 |
| N 分类图标支持任意 Windows 表情 | #374 | S | 你来定 | 第二批（可以和 M 一起做） |
| O 按进程是否在干活来计时 | #304 | S（在 #386 之上） | 你来定 | 第三批（#386 做完再定） |
| P 分类手动排序 | #84 | S–M | 不做（你拍板） | — |
| Q 界面背景、同步桌面壁纸 | #129 | S | 不做 | — |

### A 覆盖层窗口透传（#368 AMD 驱动被计时，#410 插帧软件顶掉游戏时长）

- **热度**：#368 有 2 个赞、0 条评论、1 人；#410 有 1 个赞、0 条评论、1 人。
- **2.0 现状**：只按前台窗口所属的进程计时（`crates/tai-core/src/win.rs:62` GetForegroundWindow，`:97`）。代码里没有 IsWindowVisible，也没有 DWMWA_CLOAKED，所以 AMD 覆盖层、插帧软件的全屏覆盖窗口拿到焦点时，时间就记给它们。忽略它们也没用：被忽略的程序在前台时什么都不记（`session.rs:192`，测试在 `:294`），时间不会回到游戏上。现在只能临时绕过：用 设置 › 关联（`Settings.vue:636`）把两者放进同一组，或者忽略覆盖层程序。
- **做什么**：改 `win.rs` 的 `foreground_app`。前台窗口满足下面任一条件时，沿 `GetWindow(GW_HWNDNEXT)` 往下找第一个可见、没被隐藏的普通顶层窗口，把时间记给它的进程：
  - 窗口不可见（`!IsWindowVisible`）；
  - 被 DWM 隐藏（`DwmGetWindowAttribute DWMWA_CLOAKED`）；
  - 尺寸为 0；
  - 带 `WS_EX_TRANSPARENT|WS_EX_LAYERED` 的鼠标穿透窗口；
  - 进程在内置或用户的「覆盖层程序」名单里（LosslessScaling、RadeonSoftware、AMDRSServ、NVIDIA Overlay 等），用户名单放在 设置 › 行为。

  `session.rs` 不用改，只改 Observed 的来源。
- **工作量**：S–M。
- **建议**：做。和 #99 游戏计时是同一类问题，回复里已经说了「打算」。需要用 Lossless Scaling 加全屏游戏实测。

### B 崩溃后自动重启（#422 建议定时自启，#426 睡眠后退出）

- **热度**：#422 有 1 个赞、0 条评论、1 人；#426 有 1 个赞、1 条评论（5 条回复）、2 人。#113 也反映过「运行一段时间自己退出」。
- **2.0 现状**：已经有这些保护：每次 tick 用 catch_unwind 包住（`tracker.rs:400`）；看门狗每 10 秒检查一次，线程挂了就重启（`diagnostics.rs:206-245`）；panic 写进日志（`diag.rs:399`）；单实例（`lib.rs:323`）。但整个进程退出后没有任何东西把它拉起来：`rust/` 里搜不到 RegisterApplicationRestart，issue-triage #82 也写了「崩溃后自动重启仍然没有」。
- **做什么**：
  1. 在 `rust/app/src-tauri/src/lib.rs` 的 `run()` 开头调用 `RegisterApplicationRestart`，参数带 `--selfStart`，不加 `RESTART_NO_CRASH` 和 `RESTART_NO_HANG`。#426 给的写法是 `RESTART_NO_PATCH | RESTART_NO_REBOOT`，两者可以一起用。需要 windows crate 的 `Win32_System_Recovery` feature。
  2. 托盘点「退出」前调用 `UnregisterApplicationRestart`。
  3. Rust 主线程 panic 是正常退出（退出码 101），不算 Windows 错误报告认定的崩溃，不会触发重启。所以要在 `diag.rs` 的 panic hook 里，把非追踪线程的 panic 改成 abort，或者自己带 `--selfStart` 拉起新进程再退出。
  4. 在 Data 里放一个退出标记：启动时写，正常退出时删。启动时发现上次没有正常退出，就写一条 warn，方便看诊断信息。
- **不用计划任务的原因**：计划任务要额外权限，1.x 的自启问题就出在这里；而且 `lib.rs:323` 的单实例回调不看参数，重复启动会直接弹出主界面。
- **工作量**：S。
- **建议**：做。这是「后台突然没了记录」最后一块没补上的。

### C 网站时长读取时限幅（#252 网页一天记了 50 小时）

- **热度**：1 个赞，1 条评论加 2 条回复（用户还发了日志邮件）。
- **2.0 现状**：新写入的数据已经修好：离开、锁屏、暂停、睡眠时会丢掉或截断网页记录（`webserver.rs:214-218`、`tracker.rs:113-123`），每个网址每小时最多 3600 秒（`web.rs:56-72` HOUR_CAP）。但读取时没有限幅：`web_totals`（`web.rs:208-216`）、`web_series`（`web.rs:219-236`）、`web_coverage`（`web_insights.rs:334-341`）都是直接 SUM。`legacy.rs` 导入时原样复制 1.x 的网页表，所以导入进来的异常记录在概览里仍可能超过 24 小时。
- **做什么**：
  1. 在上面三个函数里，先按 LogTime 汇总一层：`SELECT LogTime, MIN(SUM(COALESCE(Duration,0)), 3600) ... GROUP BY LogTime`，再求和。扩展同一时刻只计一个标签页，所以每个整点小时里全部网站合计不超过 3600 秒是成立的。
  2. 带站点过滤的 `web_series` 沿用按（SiteId, LogTime）限幅。
  3. 用 1.x 的异常行补一个测试，写法参照 `store.rs` 的 `merged_hours` 和 #375。
- **工作量**：S。
- **建议**：做。#252 的回复是按「已经修好」的口吻写的，必须等这一项发版后才能发。顺带把设置里的扩展链接改到本仓库，这件事并进第一批的「浏览器扩展发布」。

### D 设置说明和实际行为对不上（#203、#192、#212、#113，另有 #209）

- **热度**：#212 有 10 个赞、1 条评论、2 人以上；#203 有 4 个赞、1 条评论；#192 有 1 个赞；#209 有 2 个赞、1 条评论、1 人。
- **2.0 现状**：
  - 开机自启：`lib.rs:411` 写的是 `!self_start && is_startup_show_main_window`，所以开机自启时永远只在托盘运行，「启动时显示主界面」这个开关其实只影响手动启动。可是 `Settings.vue:528` 的说明写的是「关闭后，开机自启时只在托盘中运行」，而且没开自启时这个开关是灰的。`SettingsGlance.vue:128` 显示的「开启 / 仅托盘」也会误导。`docs/issue-triage.md:78` 关于 #182 的说法也不对。
  - 白名单：`Settings.vue:629` 写着「白名单为空时不统计任何应用」，但 `filter.rs:82` 是 `is_white_list && !list.is_empty()`，名单为空时其实什么都统计。
- **做什么**：
  1. 保留 `lib.rs:411` 的行为，这样 #203、#212、#192 的回复一直成立。
  2. 把 `Settings.vue:528` 的说明改成「关闭后，手动打开 Tai 时也只在托盘中运行；开机自启时始终只在托盘中运行」，去掉 `:disabled="!cfg.General.IsStartatboot"`，并把开关挪到不依赖自启的位置。
  3. `SettingsGlance.vue:128` 按新含义显示。
  4. 更正 `docs/issue-triage.md:78`。
  5. 白名单那一处，说明和代码二选一对齐，梳理里没有定改哪边。
  6. 如果你想反过来，让这个开关控制自启时弹不弹窗（`!self_start || show`），默认值 true（`config.rs:83`）会让自启默认弹窗，就必须把默认改成 false，同时改这几条回复。
- **工作量**：S。
- **建议**：做。都是文案和状态问题，用户看了会被误导。

### E 进程名匹配不区分大小写（#387 白名单加不上 Excel）

- **热度**：1 个赞、0 条评论、1 人。
- **2.0 现状**：名单按进程名精确匹配，而且区分大小写（`filter.rs:101`、`:111`，正则在 `:47` 也区分）。所以填「Excel」匹配不到 EXCEL。含「.」的条目会被当成正则（`filter.rs:31`）。
- **做什么**：
  1. `filter.rs` 的 `compile()` 存名称时转成小写，`should_track_app` 和 `is_app_ignored` 比较时也转小写；正则改用 `RegexBuilder::case_insensitive(true)`。
  2. StringList 输入时，如果名称和已记录的应用只差大小写或差 .exe，给出提示。
  3. 白名单开着时，明细页的行菜单 `appListMenu`（`actions.ts:160-182`）也加「加入白名单」，`appMenu` 里已经有（`actions.ts:112-114`）。
  4. 补 `filter.rs` 的测试。
- **工作量**：S。
- **建议**：做。Windows 文件名本来就不区分大小写，回复里也已经说了「打算」。

### F 小时弹窗显示分类（#148）

- **热度**：1 个赞、1 条评论、1 人。
- **2.0 现状**：在概览「屏幕时间」图上点某个小时，会弹出 HourPopover（`Overview.vue:395-397`、`:896`），每行只有图标、名称、时长，没有分类（`HourPopover.vue:61-72`）。
- **做什么**：在 `components/overview/HourPopover.vue` 每行名称后面加分类色点和分类名，复用 `listCols.ts:87-110` 的 CatLook 和 catList，未分类用空心圈。数据用 `r.app.categoryId`（`api.ts:10`）和 store 里的分类，不用改后端。网站的 `components/web/HourPopover.vue` 照样加。窗口窄时只显示色点，鼠标移上去再显示分类名。
- **工作量**：S，只改前端。
- **建议**：做。#148 的回复已经写了「打算加」，需要你确认。

### G 离开时长可以自己调（#79 征集帖里的建议④）

- **热度**：这是 #79 里的一条，整帖有 2 个赞、21 条评论加 15 条回复，约 15 个不同用户。
- **2.0 现状**：离开时长写死为 5 分钟（`session.rs:16`），`config.rs:95-103` 的 Behavior 里没有对应字段。
- **做什么**：
  1. `config.rs` 的 Behavior 加 `AwayMinutes`，默认 5，可选 1–30。
  2. `session.rs:16` 的常量改成 Engine 字段，从配置传进来；`tracker.rs:352` 判断要不要采样音频的阈值也一起改。
  3. `Settings.vue:580`「离开时停止计时」下面加一个下拉框，说明文案跟着分钟数变。
  4. 补 `session.rs` 的测试。
- **工作量**：S。
- **建议**：做。可以和 #99 改离开判断一起做。

### H 托盘提示显示今天用了多久（#364）

- **热度**：1 个赞、0 条评论、1 人。
- **2.0 现状**：鼠标停在托盘图标上时，提示只有「Tai」或「Tai · 已暂停」（`lib.rs:78-80`，`:375`）。
- **做什么**：每分钟写库后（`lib.rs:342` 会发 `tai://updated`），在外壳里用 `db.total_seconds(today, today)`（`store.rs:404`，已经去掉忽略的应用，有 24 小时上限）拼出「Tai · 今天 3 小时 12 分」，调用 `tray.set_tooltip`（`lib.rs:88` 已经有暂停状态的写法）。暂停时显示「Tai · 已暂停 · 今天 …」。
- **工作量**：S。
- **建议**：做。成本低，也不违背「安静待在托盘」的方向。做了之后，#364 的回复要改成指向托盘提示。

### I 托盘隐藏时少占 WebView2 内存（#401）

- **热度**：1 个赞、1 条评论、1 人。
- **2.0 现状**：关闭窗口时只是 hide（`lib.rs:424-427`），WebView2 进程一直常驻；`rust/` 里搜不到 TrySuspend 和 MemoryUsageTarget。计划第一批的 #335 只停掉隐藏时的刷新，不处理内存。
- **做什么**：
  1. 先在任务管理器里量一下 tai-app 和 msedgewebview2 子进程在隐藏前后的内存。
  2. 窗口隐藏后，通过 `webview.with_webview` 拿到 ICoreWebView2_19，把 MemoryUsageTargetLevel 设成 LOW，显示时（`lib.rs:137` show_main_window）改回 NORMAL。
  3. 更进一步的做法是隐藏超过 N 分钟就销毁主窗口，显示时重新创建，这要评估冷启动耗时。
- **工作量**：S。
- **建议**：你来定。先看测量结果再决定做哪一种。

### J 分类导出和导入（#207）

- **热度**：5 个赞、1 条评论、2 人。
- **2.0 现状**：只有 CSV 导出和整体替换式的「从 1.x 导入」。忽略名单和白名单能导入导出 JSON（StringList.vue），分类不能。
- **做什么**：设置 › 数据 加「导出分类」「导入分类」。JSON 里放分类名、颜色、图标、目录匹配，以及「应用进程名到分类名」「网站域名到分类名」的映射。导入时按名称合并，已经分过类的不覆盖。用 `categories.rs` 和 store 里现有的读写，不改表结构。
- **工作量**：S。
- **建议**：做。是 NEW 里赞最多的一项，正好并进第二批的 #342。

### K 按应用或网站清空任意时段（#208，先保留）

- **热度**：2 个赞、1 条评论（1 条回复，列了详细需求）、2 人。
- **2.0 现状**：应用只能按月或全部清空（`store.rs:598` `clear_app(app_id, month)`），网站只能全部清空（`web.rs:327` `clear_site`）。全局按日期范围清空是 设置 › 数据 ›「清空数据」（`store.rs:628` `clear_range`）。
- **做什么**：
  1. `clear_app` 的 month 参数换成 `Option<(NaiveDate, NaiveDate)>`，同时删 DailyLogModels、HoursLogModels、LinkLogModels 里的对应行，并重算 TotalTime。
  2. `clear_site` 也加范围，删 WebBrowseLogModels 里的对应行。
  3. `commands.rs` 透传参数。
  4. `IdentityCard.vue` 和 `SiteIdentity.vue` 的 ⋯ 菜单加「清空所选时段统计」，用页面当前的时间范围；确认框里显示会删掉多少时长，并写一条 info 日志。
  5. 按小时清空以后可以用同一个参数做。单条记录删除不做，因为数据库只存小时汇总。
- **工作量**：S。
- **建议**：做。和第二批的备份、合并导入同属数据管理。

### L 网址白名单（#325，先保留）

- **热度**：2 个赞、0 条评论、1 人。
- **2.0 现状**：只有「忽略网址」：`config.rs:99` 只有 IgnoreURLList，`filter.rs:114-119` 只查忽略名单，`commands.rs:393` 把 `white_listed` 写死为 false。
- **做什么**：
  1. Behavior 加 `IsURLWhiteList` 和 `URLWhiteList`。
  2. `filter.rs` 用 `compile(&b.url_white_list, looks_like_url_regex)` 编译；白名单模式下，不在名单里的网址由 `is_url_ignored` 返回 true（`webserver.rs:210` 已经在调用它）。
  3. `commands.rs:393` 改成真实值。
  4. `Settings.vue`「忽略网址」下面加「网址白名单模式」，写法和应用白名单（`:618`）一样。
  5. 「把网站当作单独应用统计」由第二批的 #400 覆盖。
- **工作量**：S。
- **建议**：做。和应用白名单对称，改动小。

### M 自定义应用图标（#79 征集帖里的建议②）

- **热度**：同 #79。
- **2.0 现状**：图标由 `tracker.rs:468` 的 `ensure_app` 自动提取，不能换。
- **做什么**：应用详情的 IdentityCard 加「更换图标…」，用 tauri-plugin-dialog 选 png、ico 或 exe，复制成 `AppIcons/custom_<id>.png` 后写进 `AppModels.IconFile`。`ensure_app` 刷新图标时跳过 `custom_` 开头的文件。再加一个「恢复默认图标」。
- **工作量**：S。
- **建议**：你来定。需求不算集中。

### N 分类图标支持任意 Windows 表情（#374，先保留）

- **热度**：1 个赞、0 条评论、1 人。
- **2.0 现状**：只有 44 个内置表情（`api.ts:627`，`CategoryEditor.vue:164-171`、`191-205`）。
- **做什么**：在表情网格下面加一个输入框，提示用户按 Win + . 插入表情。保存时前端用 canvas 以 Segoe UI Emoji 把这个字渲染成 64px 的 PNG，通过新命令 `save_category_icon` 写到 `AppIcons/Category/<hash>.png`。`iconUrl`（`api.ts:614`）已经能处理 `AppIcons/` 前缀。
- **工作量**：S。
- **建议**：你来定。可以和 M 一起做。

### O 按进程是否在干活来计时（#304）

- **热度**：1 个赞、2 条评论加 1 条回复、1 人（和 #142 是同一个人）。
- **2.0 现状**：只知道哪个程序在前台，不知道它是不是在工作。计划里的 #386 只要程序在运行就计时，也解决不了「开着但没在跑」。
- **做什么**：等 #386 做完，在「后台也计时的应用」每一项多加一个选项「有 CPU 活动时计时」：每 10 秒用 GetProcessTimes 取这个进程（含子进程）的 CPU 时间增量，超过阈值才记这 10 秒。代码放在 `win.rs`，结果写进计划中的 BackgroundLogModels 表。
- **工作量**：S（前提是 #386 已经做完）。
- **建议**：你来定。只有 1 人提过，等 #386 做完再看。

### P 分类手动排序（#84）

- **热度**：1 个赞、0 条评论、1 人。
- **2.0 现状**：分类已经不按加入顺序排：「未分类」在最上面，其余按本周期用时排（`categories.ts:338-341`）；分类里的应用也按用时排（`members.ts:96`）。只有分类下拉还按 ID 排（`CatPicker.vue:38`）。
- **做什么（如果要做）**：顺序存在 AppConfig.json 新加的 `CategoryOrder` 里；`CatPicker.vue:30` 和 `categories.ts:339-341` 用这个顺序；`CatLedger.vue:103` 的右键菜单加「上移 / 下移」。
- **工作量**：S–M。
- **建议**：不做，需要你拍板。已经按用时排，只有 1 个赞。

### Q 界面背景、同步桌面壁纸（#129）

- **热度**：1 个赞、1 条评论（原维护者说优先级靠后）、1 人。
- **做什么（如果要做）**：设置 › 外观 加「背景」；`win.rs` 用 `SystemParametersInfoW(SPI_GETDESKWALLPAPER)` 取壁纸路径；`api.ts:614` 放行这个路径；`style.css` 加背景图，卡片改成半透明。
- **工作量**：S。
- **建议**：不做。和一屏放下多张图表的界面冲突，会影响可读性。

### 顺手的小项（不单独立项）

- #118：自定义区间已经能选出「近半年」。如果想加一个快捷项，在 `RangePicker.vue:79-87` 加一行就行，工作量 XS。
- #11：评论里建议把长时间没有键鼠操作的时段标成异常、让用户自己决定算不算。梳理结论是小需求，不单独立项。

---

## 3. 能并入现有计划的讨论

| 讨论 | 标题 | 计划组 / issue | 现在怎么处理 | 功能上线后 |
|---|---|---|---|---|
| #210 | 有bug | 第一批 #99 游戏与手柄（读不到程序路径时按进程名记） | 按重复关 | — |
| #368 | AMD 驱动被统计 | 第一批 #99 组（NEW A） | 回答后关 | 可以补一句 |
| #410 | 开插帧软件后不记游戏 | 第一批 #99 组（NEW A） | 回复现在可以发，先不关 | 覆盖层透传发版后关 |
| #420 | 计时判定规则 | 第一批 #99 的第③条有影响（独占全屏不判离开） | 回答后关 | — |
| #124 | 番茄钟 | 第一批 #416 / #276 使用时长提醒 | 按重复关 | — |
| #361 | 软件时间限制 | 第一批 #416 / #276 | 按重复关 | — |
| #390 | 像 iPhone 一样限时 | 第一批 #416 / #276 | 按重复关 | — |
| #23 | 时间锁 | 第一批 #416（「按时间段限制」「超额执行命令」可作为第二步的备选） | 按重复关 | — |
| #339 | 合盖休眠后托盘消失 | 第一批 #167 自启修正 | 按重复关 | — |
| #168 | 有时不能自启 | 第一批 #167 | 按重复关 | — |
| #113 | 开机不显示，运行一段时间退出 | 第一批 #167 + NEW B | 按过时关 | — |
| #261 | 不会自启了 | 第一批 #167、#392 | 按过时关 | — |
| #422 | 定时自启 | 第一批 #167 组（NEW B） | 回复现在可以发，先不关 | 崩溃自动重启发版后关 |
| #426 | 睡眠后退出 | 相关 #167 + NEW B | 先真机验证 | 验证或修好后关 |
| #359 | 非管理员运行 | 第一批 #307 标准用户自启 | 回答后关 | — |
| #57 | Win11 管理员权限 | #307、#167、#99 | 回答后关 | — |
| #141 | 更新并保留数据 | 第一批 #294 检查更新 | 回答后关 | — |
| #54 | 界面大小 | 第一批 #115 界面缩放 | 按已解决关 | — |
| #401 | 内存占用 | 第一批 #335 + NEW I | 先验证 | 量完或做完后关 |
| #279 | 浏览器插件下载 | 第一批「浏览器扩展发布」（配合 #326） | 保留，直接编辑正文 | 扩展附进 Release、设置和 README 的链接改好后再决定 |
| #7 | 应忽略的系统进程 | 第二批 #125 规则归类 | 按已解决关 | — |
| #282 | 按文件夹分类 | 第二批 #125 | 按已解决关 | — |
| #219 | 分类里加文件夹 | 第二批 #125 | 按已解决关 | — |
| #207 | 分类、多设备同步 | 第二批 #221、#342（+ NEW J） | 按重复关 | — |
| #411 | 导入统计数据 | 第二批 #342（#393） | 按重复关 | — |
| #107 | 同步功能 | 第二批 #221、#342（#301 不做） | 按不计划关 | — |
| #215 | 手机版 | 第二批 #221、#342（#321、#301 不做） | 按不计划关 | — |
| #325 | 网址白名单 | 第二批 #400（部分）+ NEW L | 保留 | 网址白名单做完后关 |
| #303 | 修改每日起始时间 | 第三批 #169（#414） | 按重复关 | — |
| #106 | 时间轴 | 第三批 #243 时间线 | 先不发回复 | 时间线发版后发回复并关 |
| #314 | 后台应用计时（英文） | 第三批 #258、#386 | 按重复关 | — |
| #275 | 多显示器 | 第三批 #258、#386 | 回答后关 | — |
| #142 | 夜间自动化测试 | 第三批 #386 | 回答后关 | — |
| #304 | 关睡眠监测后计时 | 第三批 #386 + NEW O | 回答后关 | — |
| #79 | 功能需求调查 | #386、#258、#243、#169、#342 + NEW G、M | 按过时关 | — |

---

## 4. 不计划做的（来自讨论）

17 条整条不做的讨论：

| 讨论 | 想要什么 | 不做的理由 | 计划里是否已定 | 热度（赞 / 评论 / 人） |
|---|---|---|---|---|
| #97 | 导入 ManicTime 数据 | 各家格式不同，没有程序路径和图标，要长期跟着对方格式维护。原维护者当年答应过，回复里有道歉 | #157 已定不做 | 2 / 1 / — |
| #107 | OneDrive、坚果云同步 | 数据只存本机，不做账号；改用 #221、#342 | #301 已定不做 | 1 / 1+2 / 1 |
| #187 | 习惯打卡 | 和「如实记录时间」的方向不同，界面会变复杂。楼里还要过 roadmap，计划文档还没提交，不能链接 | #199 已定不做 | 3 / 2 / 2 |
| #313 | 分开统计 Edge Beta | 正式版和 Beta 进程同名 msedge，要分开就得改整个识别方式。原维护者当年说会处理，回复里有道歉 | #308 已定不做 | 1 / 1 / — |
| #366 | 上架 Steam、番茄钟 | 要交上架费、过审核、长期维护商店页 | #109、#362 已定不做 | 3 / 1 / 2 |
| #39 | 计时浮窗 | 和安静待在托盘的方向不一致 | #362、#298 已定不做 | 1 / 1 / 2 |
| #127 | 英文界面 | 没有 i18n，暂时维护不了两套文案。原维护者当年答应过 | #213 已定不做 | 2 / 1+2 / 3 |
| #291 | 有人主动帮忙做 i18n | 同上（有人愿意帮忙，你可以再考虑一下） | #213 已定不做 | 1 / 1+1 / 2 |
| #189 | 按窗口标题分类 | 隐私原则，不读窗口标题 | #47、#145 已定不做 | 1 / 0 / 1 |
| #344 | 桌面浮窗、小组件 | 同 #298、#362 | 已定不做 | 2 / 0 / 1 |
| #129 | 换背景、同步壁纸 | 影响图表可读性 | 计划外，需要你确认 | 1 / 1 / 1 |
| #215 | 安卓版 | 只做 Windows，手机版要完全重写 | #321（issue-triage 判为超出范围）、#301 | 1 / 2 / 1–2 |
| #84 | 分类手动排序 | 已经按用时排，只有 1 个赞 | 计划外，需要你确认 | 1 / 0 / 1 |
| #130 | 识别 VMware Unity 窗口 | 窗口属于 VMware 进程，不读标题；原维护者当年也说做不了 | 计划外（理由和 #308 同类） | 0 / 2 / 1 |
| #355 | Linux 版 | 识别窗口的部分要给每个系统单独实现，X11 和 Wayland 不一样 | #350 已定不做 | 2 / 0 / 1 |
| #364 | 任务栏实时显示用时 | 同 #298、#362。托盘提示显示今日用时可以做（NEW H） | 已定不做 | 1 / 0 / 1 |
| #379 | 模拟器按窗口分开统计 | 不读窗口标题 | 和 #308 同类 | 1 / 0 / 1 |

其他讨论里夹带的、建议不做的子需求：

- #79 ⑧ 手动记录屏幕外的活动（吃饭、睡觉）：超出 Tai 的定位，原维护者当年也这么看。
- #79 ⑨ 按「多个进程同时存在」标记一种行为：工作量 L，等 #125 做完再看有没有人要。
- #23、#361、#390 强制关闭或锁定程序：计划里写明不做。#23 楼主想要的「按时间段限制」，以及原维护者提过的「超额后执行 CMD 命令」，可以当作 #416 第二步的备选。
- #161 分出是哪个微信小程序：要读窗口标题，按 #145 的隐私理由不做。
- #208 删除单条记录：数据库只存小时汇总，做不了。
- #62 悬浮窗显示当前窗口计时：同 #298、#362。
- #422 用计划任务定时启动：改用 NEW B。
- #11 把长时间无操作的时段标成异常：不单独立项。

---

## 5. 现在就能关的（75 条）

「答案：是」表示发出回复后把它标为答案，只有 Q&A 分类能标。

### 已解决（RESOLVED，26 条）

| n | 标题 | 关闭方式 | 回复摘要 |
|---|---|---|---|
| 7 | 关于应该忽略的不必要系统进程 | RESOLVED | SearchApp、LockApp 和系统界面已内置不统计，其他用「忽略应用」，通配符归类见 #125 |
| 54 | 界面大小 | RESOLVED | 默认 1080×720 加「记住窗口大小」，界面缩放见 #115 |
| 146 | 请问这个UI使用的是什么框架？ | RESOLVED（开发者闲聊，不能标答案） | 1.x 是 WPF 手写，2.0 是 Vue 3 + Tauri；C# 推荐 WPF UI |
| 171 | 自定义软件名字 | RESOLVED | 点铅笔「设置别名」或右键「设置别名…」，最多 15 字 |
| 203 | 开机启动后显示初始页面 | RESOLVED | 开机自启只在托盘运行，不用改设置 |
| 222 | 支持 Brave 吗 | RESOLVED（Ideas，不能标答案） | 装 Chrome 版扩展即可，没有实测过 |
| 282 | 按文件夹地址分类 | RESOLVED | 分类「编辑…」里打开「目录匹配」 |
| 409 | 时间选择问题 | RESOLVED | 1 月点 ‹ 会跳到上一年 12 月，也可以用 ← → |
| 212 | 开机启动并最小化 | RESOLVED | 自启只在托盘运行，单击托盘打开 |
| 224 | 跟随系统深浅色 | RESOLVED | 「主题」选「跟随系统」 |
| 239 | 已解决 | RESOLVED（作者已关闭） | 不用回；要补的话说明只有 x64 版，ARM 走模拟 |
| 41 | 按选定期间求和 | RESOLVED | 「屏幕时间」卡片显示总时长和日均 |
| 62 | 自己调颜色 | RESOLVED | 分类「编辑…」里有预设色和自定义颜色；悬浮窗不做 |
| 104 | 在当前界面直接分类 | RESOLVED | 明细右键「改分类」，点分类格，或多选批量改 |
| 118 | 近半年统计 | RESOLVED | 用「自定义」区间，另有 6 个快捷项 |
| 190 | 支持 Firefox 吗 | RESOLVED | 在 Mozilla 商店装 Tai Sentry（社区维护），仓库源码只能临时载入 |
| 225 | 在应用详情里分组 | RESOLVED | 详情页左侧卡片的分类下拉 |
| 27 | 合并同名进程 | RESOLVED | 2.0 按进程名识别，更新换目录也会接着累计 |
| 43 | 数据导出 | RESOLVED | 「导出数据」一次导出三个 CSV，含未分类应用和网页 |
| 181 | 用浏览器插件统计网站 | RESOLVED | 已经改用扩展，Edge 崩溃的旧方式已去掉 |
| 192 | 1.5.0.1 自启弹主界面 | RESOLVED（已关闭） | 回复可发可不发 |
| 209 | 白名单 | RESOLVED | 设置 › 行为 ›「白名单模式」，名单可以导入导出 |
| 219 | 分类里添加文件夹 | RESOLVED | 「目录匹配」，通配符见 #125 |
| 230 | 强调色 | RESOLVED（已关闭） | 主题可跟随系统；不再单独设置强调色 |
| 263 | 网站备注 | RESOLVED | 网站「设置别名」，加上「忽略这个应用」 |
| 415 | 好久没更新了 | RESOLVED | 2.0 已经发布 |

### 回答后关闭（RESOLVED，18 条）

| n | 标题 | 关闭方式 | 回复摘要 |
|---|---|---|---|
| 78 | 效率模式影响统计吗 | RESOLVED，答案：是 | 不影响；不建议给 Tai 自己开效率模式 |
| 275 | 多显示器 | RESOLVED，答案：是 | 只计有焦点的窗口，可以用「关联」，后台计时见 #258 |
| 359 | 非管理员启动 | RESOLVED，答案：是 | 不需要管理员权限；还没在标准用户下实测，不行就留言 |
| 384 | 网页视频会统计吗 | RESOLVED，答案：是 | 有声音时最长 2 小时不判离开 |
| 420 | 计时判定规则 | RESOLVED，答案：是 | 讲清规则，闹钟可以加进「忽略应用」 |
| 11 | 统计时间出了问题 | RESOLVED，答案：是（可以改标新回复） | 离开判断已重写，每小时和每天有上限，请保持开关打开 |
| 57 | Win11 管理员权限 | RESOLVED，答案：是 | 不要再以管理员身份运行；记得「关掉 1.x 自启」 |
| 103 | 休眠后还统计吗 | RESOLVED，答案：否（已经有答案） | 补充 2.0 的规则 |
| 368 | AMD 驱动被统计 | RESOLVED（General，不能标答案） | 先「忽略这个应用」，打算识别覆盖层（#99） |
| 387 | 添加不上 Excel | RESOLVED，答案：是 | 进程名是 EXCEL / POWERPNT，区分大小写 |
| 141 | 更新时保留数据 | RESOLVED，答案：是 | 覆盖安装数据保留；检查更新见 #294；先备份 Data |
| 161 | 单独统计微信小程序 | RESOLVED，答案：是 | 小程序合在 WeChatAppEx 里，分不出是哪一个 |
| 349 | 能否参考该软件 | RESOLVED（开发者闲聊，不能标答案） | MIT 协议，可以参考 |
| 363 | 怎么计算使用时长 | RESOLVED（General，不能标答案） | 每秒看一次前台窗口 |
| 66 | data.db 的疑问 | RESOLVED，答案：是（标 noberumotto 2022-10-09 那条） | AppModelID=0 的行会被跳过 |
| 119 | 改系统时间后计时出错 | RESOLVED，答案：是 | 时间往回拨或往前跳超过 15 秒时会截断 |
| 142 | 夜间自动化测试 | RESOLVED（Ideas，不能标答案） | 关掉「离开时停止计时」，测试软件留在前台、不要锁屏；见 #386 |
| 304 | 关睡眠监测后计时 | RESOLVED，答案：是 | 分不出程序是否在干活，先用托盘「暂停记录」 |

### 过时（OUTDATED，20 条）

| n | 标题 | 关闭方式 | 回复摘要 |
|---|---|---|---|
| 34 | 资源管理器时间统计 | OUTDATED（已经有答案） | 桌面、任务栏不再计时 |
| 48 | 1.0.0.3 版本公告 | OUTDATED | 旧公告，指向 2.0 |
| 134 | 请避免在其他网站下载 | OUTDATED | 写明 2.0 官方地址和扩展的安装入口 |
| 238 | tai 闪退 | OUTDATED（已经有答案） | 网站服务已重写，崩溃会写日志 |
| 49 | 6 月份的统计 | OUTDATED | 1.x 的分享帖 |
| 79 | 功能需求调查 | OUTDATED | 列出已做的和对应的 issue |
| 113 | 开机不显示，运行后退出 | OUTDATED | 自启和后台统计重写，不要再以管理员身份运行 |
| 138 | Edge 卡顿 | OUTDATED | 1.x 读取浏览器界面导致，2.0 改用扩展 |
| 175 | 用久了卡 | OUTDATED | 加了索引，长列表只渲染看得见的部分 |
| 254 | 关于闪退（已关闭） | OUTDATED | 回复可发可不发 |
| 277 | 1.5.0.2 预览版公告 | OUTDATED | 网站可以「改分类」 |
| 51 | 1.0.0.3 升级崩溃方案 | OUTDATED | 不再需要修复包，用「从 1.x 导入」 |
| 81 | 浏览器调查 | OUTDATED | 投票结果已经落实 |
| 180 | 网站统计导致页面刷新 | OUTDATED | 扩展不会刷新页面 |
| 241 | 监视快捷键 | OUTDATED | 2.0 不再监听全局按键 |
| 261 | 不会自启了 | OUTDATED | 自启和窗口记忆都已重写，见 #167 |
| 318 | Firefox 用户请进 | OUTDATED | 改用商店的 Tai Sentry |
| 52 | 1.0.0.4 版本公告 | OUTDATED | 公告里的功能 2.0 都还在 |
| 250 | 后台闪退 | OUTDATED | 2.0 不再用 UIAutomation |
| 280 | 1.5.0.2 起需要扩展 | OUTDATED | 扩展入口在 设置 › 网站统计 |

### 重复（DUPLICATE，11 条）

| n | 标题 | 关闭方式 | 回复摘要 |
|---|---|---|---|
| 124 | 番茄钟 | DUPLICATE → #416 | 番茄钟不做，使用时长提醒见 #416 |
| 210 | 有bug | DUPLICATE → #99 | 日志入口；反作弊游戏的问题见 #99 |
| 339 | 休眠后托盘消失 | DUPLICATE → #167 | 单实例，托盘图标会重新注册 |
| 207 | 分类、多设备同步 | DUPLICATE → #221、#342 | 自动备份加合并导入 |
| 314 | 后台应用检测（英文） | DUPLICATE → #258 | 中英双语，初步想法 |
| 361 | 时间管理与限制 | DUPLICATE → #416 | 只提醒，不强制关闭 |
| 23 | 时间锁 | DUPLICATE → #416 | 首版按当天累计，不做强制锁定 |
| 303 | 修改每日起始时间 | DUPLICATE → #169 | 不承诺具体界面 |
| 390 | 软件时间限制 | DUPLICATE → #416 | 可以给自己建的「游戏」分类设上限 |
| 411 | 导入 tai 的统计数据 | DUPLICATE → #342 | 现在可以手动复制 Data 等文件夹 |
| 168 | 有时无法自启 | DUPLICATE → #167 | 不再用计划任务，每次启动都会检查 |

另外，第 4 节的 17 条你确认后按 OUTDATED 关闭；#427 处理方式见第 7 节。

---

## 6. 需要真机验证或要你决定的

### 真机验证

1. **#426 睡眠后退出**：睡眠唤醒后 Tai 会不会整个退出，还没在真机上测过。可以和 NEW B 一起看。
2. **#401 内存**：量一下隐藏到托盘前后 tai-app 和 WebView2 子进程的内存，再决定 NEW I 做不做。
3. **#339**：`docs/zero-issue-plan.md:112` 里 #167 的测试清单要补一项「合盖休眠后唤醒，托盘图标还在」。
4. **#359、#57**：标准用户账户下的开机自启（#307）还没实测，回复里已经留了「没生效就留言」。
5. **#252**：真实浏览器里的 sleep/wake 还没测过（`docs/issue-triage.md:356`）。这条的回复要等 NEW C 发版后再发。
6. **#222 Brave、#190 Firefox**：Brave 上没实测过；AMO 上的 Tai Sentry v0.2 比 4a8cc98 早，没有唤醒后马上恢复计时，和 2.0 的兼容性也没测过。
7. **#141**：安装版覆盖安装或卸载时不删 Data，这一点还没真机验证，所以回复里保留了「先备份 Data」。
8. **#410、#368**：覆盖层透传要用 Lossless Scaling 加全屏游戏实测。
9. **#78**：给 Tai 自己开效率模式会不会少记，没测过。
10. **#175**：没用 500 个应用的数据实测过，回复只说「会快很多」。
11. **#239**：2.0 只有 x64 版（`release.yml:110-113`），ARM 设备上没测过。

### 要你决定

1. **NEW 功能做不做**：第 2 节标「你来定」的有 I、M、N、O；P（#84）、Q（#129）建议不做，需要你确认。
2. **#148、#368、#387、#410、#422 的回复**里写了「打算」，等于对计划外的 NEW 做了表态，发之前请确认。
3. **NEW D 走哪条路**：建议保留「开机自启总是只在托盘」，只改文案；如果反过来让开关控制自启弹窗，要改默认值和几条回复。白名单为空的说明和代码，改哪一边也要你定。
4. **#314**：后台时长要不要算进排行，计划第 4 节还没定，回复里只写了「初步想法」。
5. **#303**：第三批还没最终定，#169 有可能收窄或不做，回复里没有承诺具体界面。
6. **#279**：建议直接编辑帖子正文，因为设置里的链接指向的就是正文，只发评论用户看不到。ryuujo1573 那条回复语气不友好，可以考虑隐藏。
7. **#11、#66 标哪条为答案**：#11 可以改标新回复；#66 建议标 noberumotto 2022-10-09 那条。
8. **#127、#291**：有人主动提出帮忙翻译，要不要重新考虑 i18n。
9. **#208、#325、#374 先保留**：做完对应的 NEW 再关，不做就按不计划关。

---

## 7. 风险

### 第三方推广和下载链接

| 位置 | 内容 | 处理 |
|---|---|---|
| #427 | 新账号推荐大家下载第三方二次开发版 NLick47/Taix | 发回复后关闭并锁定，不用删除。没有打开或下载链接里的安装包。它说的「掉后台能自动重启」，2.0 的统计线程已经有了 |
| #401（NLick47 本人）、#415（jhcgremo）、#426 的评论 | 同一个第三方仓库反复出现 | 回复里不提、不推荐，评论不用删 |
| #79、#106 | majianchuan 两次贴 ScreenTimeTracker，指向 GitHub 仓库，不是直接的 exe | 风险低，回复里不引用 |
| #279、#318 | PMisRIGHT 发的 xpi.zip（files/14470048），是第三方基于旧版 v0.1 重新打包的二进制，没有核实过 | 不要再推荐 |
| #279、#190 | AMO 上的 Tai Sentry 是 Mozilla 签名过的商店页，作者就是 ef1c0cc（Firefox 支持）的提交人 | 可以提，但要注明是社区维护 |
| #51 | 修复包 zip（files/8909995）是 1.x 的旧二进制 | 不要再引导下载 |
| #279 | 帖里的 zip（files/13178024）和 Chrome 商店版都是旧扩展，没有唤醒后马上恢复计时 | 第一批把扩展附进 Release 后替换 |

### 过时的公告和链接

- 过时公告：#48、#51、#52（Announcements 分类），以及 #134、#254、#277、#280、#318，都按 OUTDATED 关。
- #134 里的地址是旧仓库 Planshit/Tai，联系方式也是原作者的，已经过时。
- `Settings.vue:354` 的 EXT_CHROME 和 `README.md:91` 还指向旧地址 `https://github.com/Planshit/Tai/discussions/279`，所以 #279 现在是 2.0 的扩展安装入口，不能关。第一批把扩展发到本仓库 Release 后，先改这两处链接，再更新 #279。

### 建议给 2.0 发一条置顶公告，代替 #134

内容都来自梳理数据：

1. Tai 2.0 已经发布，用 Rust + Tauri 整个重写：https://github.com/woijfwefw/Tai/releases/tag/v2.0.0 。附件有 `Tai_2.0.0_x64-setup.exe`（安装版）和 `Tai_2.0.0_x64_portable.zip`（免安装版）。
2. 只从本仓库的 Releases 下载，下载地址应该以 `https://github.com/woijfwefw/Tai/releases/download/` 开头。其他网站和第三方分支的安装包不是官方发布的。
3. 从 1.x 升级：第一次启动一般会自动提示导入；没提示的话，在 设置 › 数据 ›「从 1.x 导入」手动选旧版文件夹，导入前会自动备份。导入后点「关掉 1.x 自启」，免得两个版本同时记录。
4. 不需要管理员权限，请不要给 Tai 勾选「以管理员身份运行」，不然自启会失效。开机自启在 设置 › 启动 ›「开机自启动」，自启时只在托盘运行。
5. 网站统计：在 设置 › 网站统计 打开「启用网站浏览统计」，扩展链接就在下面。Chrome / Edge 暂时用 #279 里的扩展，Firefox 在 Mozilla 商店搜 Tai Sentry（社区维护）。
6. 数据只存在本机，不做账号，也不连服务器。
7. 遇到问题请附上 设置 › 关于 ›「复制诊断信息」的内容。

---

## 8. 附录：每条讨论的处理数据

```json
[
{"n":7,"action":"close-resolved","close_reason":"RESOLVED","mark_answer":false,"maps_to":"#125","reply":"谢谢大家帮忙收集！楼里提到的 SearchApp（Windows 搜索）和 LockApp（锁屏）在 2.0 里都已经内置为不统计，开始菜单、任务栏、桌面这些系统界面也不会计时。其他不想统计的程序可以在 设置 › 行为 ›「忽略应用」里自己添加，支持进程名、完整路径和正则。按程序名通配符自动归类（比如把 Steam 游戏都归进「游戏」）在 #125 跟进。如果发现还有该默认忽略的系统进程，直接在这里留言就行。"},
{"n":34,"action":"close-outdated","close_reason":"OUTDATED","mark_answer":false,"maps_to":"","reply":"1.x 很可能把桌面、任务栏也算进了「Windows 资源管理器」。2.0 已经整个重写：桌面、任务栏、开始菜单和搜索都不再计时，只有你真正打开文件夹窗口用的时间才算进资源管理器。请升级到 v2.0.0：https://github.com/woijfwefw/Tai/releases/tag/v2.0.0 。如果还觉得偏多，直接在这里留言，并附上 设置 › 关于 ›「复制诊断信息」的内容。"},
{"n":48,"action":"close-outdated","close_reason":"OUTDATED","mark_answer":false,"maps_to":"","reply":"这是 1.0.0.3 的旧版本公告，内容已经过时。Tai 已经发布用 Rust 重写的 2.0，分类和统计图都重新做了，从 1.x 升级时会自动提示导入旧数据：https://github.com/woijfwefw/Tai/releases/tag/v2.0.0 。这条先关闭。"},
{"n":54,"action":"close-resolved","close_reason":"RESOLVED","mark_answer":false,"maps_to":"#115","reply":"2.0 的默认窗口已经放大到 1080×720，也可以在 设置 › 常规 打开「记住窗口大小」，下次打开会恢复你调整过的尺寸，最大化也会记住。觉得字和控件偏小的话，「界面缩放」在 #115 里做。欢迎升级 v2.0.0 试试：https://github.com/woijfwefw/Tai/releases/tag/v2.0.0 ，有问题直接在这里留言。"},
{"n":78,"action":"answer-and-close","close_reason":"RESOLVED","mark_answer":true,"maps_to":"","reply":"Tai 统计的是当前在前台、你正在用的那个窗口，和这个程序有没有开效率模式没有关系，所以给其他软件开效率模式不影响统计。不建议给 Tai 自己开效率模式：它每秒要看一次前台窗口，被系统限速后有可能少记一点时间（我们没有专门测过）。有问题直接在这里留言。"},
{"n":97,"action":"not-planned-close","close_reason":"OUTDATED","mark_answer":false,"maps_to":"#157","reply":"理解想把 ManicTime 的记录一起带过来的心情，也抱歉之前说会做却一直没有做。各家导出的格式都不一样，也没有程序路径和图标，导入后很难和 Tai 记录的应用对上，还要一直跟着对方的格式维护，所以暂不计划做第三方数据导入（详见 #157）。Tai 2.0 的数据都存在本机，可以在 设置 › 数据 ›「导出数据」导出 CSV。这条先关闭，谢谢支持。"},
{"n":107,"action":"not-planned-close","close_reason":"OUTDATED","mark_answer":false,"maps_to":"#301 #221 #342","reply":"谢谢建议。Tai 坚持数据只存在本机，不做账号，也不连服务器，所以账号式的实时同步不打算做（见 #301）。多台电脑的需求我们准备这样解决：自动备份到你自己选的文件夹（可以是 OneDrive、坚果云的同步目录），在 #221；把另一台电脑的数据合并导入，在 #342。进展请关注这两个 issue，这条先关闭。"},
{"n":124,"action":"close-duplicate","close_reason":"DUPLICATE","mark_answer":false,"maps_to":"#416 #276 #362","reply":"番茄钟、专注计时暂时不打算加进 Tai，楼里提到的 Win11「时钟」自带的专注时段就很好用。「某个软件或分类用太久了提醒我」正是我们计划做的使用时长提醒：给应用、网站或分类设每天的时长上限，超过就弹系统通知。这件事统一在 #416 跟进（分类提醒见 #276），这条按重复关闭，进展请关注 #416。"},
{"n":134,"action":"close-outdated","close_reason":"OUTDATED","mark_answer":false,"maps_to":"","reply":"这是 1.x 时期的提醒，里面的地址已经过时。Tai 现在只在本仓库的 Releases 页面发布，2.0 在这里：https://github.com/woijfwefw/Tai/releases/tag/v2.0.0 ，下载地址应该以 https://github.com/woijfwefw/Tai/releases/download/ 开头；浏览器扩展请用 设置 › 网站统计 里的链接安装。其他网站的安装包都不是我们发布的，可能捆绑恶意程序，请不要使用。这条先关闭，下载和安装说明见 README。"},
{"n":146,"action":"close-resolved","close_reason":"RESOLVED","mark_answer":false,"maps_to":"","reply":"1.x 用的是 WPF，没有用 UI 框架，样式都是手写的。2.0 已经用 Rust + Tauri 重写，界面用 Vue 3，组件是参照 shadcn/ui 的风格自己写的，代码在仓库的 rust/app/src 里，欢迎参考。C# 新项目要选框架的话，原作者当时推荐过 WPF UI（https://github.com/lepoco/wpfui）。这条先关闭，有问题直接在这里留言。"},
{"n":171,"action":"close-resolved","close_reason":"RESOLVED","mark_answer":false,"maps_to":"","reply":"2.0 已经支持了：在「明细」里点进应用，点名字旁边的铅笔「设置别名」，或者在列表里右键选「设置别名…」，就能把「xx 模拟器」改成「背单词」，最多 15 个字，留空就恢复原名。网站也可以这样设别名。欢迎升级 v2.0.0 试试：https://github.com/woijfwefw/Tai/releases/tag/v2.0.0 ，有问题直接在这里留言。"},
{"n":187,"action":"not-planned-close","close_reason":"OUTDATED","mark_answer":false,"maps_to":"#199","reply":"谢谢这么认真的反馈！Tai 想做的是如实记录时间花在了哪里，习惯打卡和目标这类功能和这个方向不太一样，也会让界面变复杂，所以暂不计划加入（原因和 #199 一样），可以搭配 uhabits 这类专门的工具一起用。你说的右键分类子菜单一移开就消失，是 1.x 的旧问题，2.0 的菜单已经重写了。2.0 在这里：https://github.com/woijfwefw/Tai/releases/tag/v2.0.0 ，这条先关闭。"},
{"n":203,"action":"close-resolved","close_reason":"RESOLVED","mark_answer":false,"maps_to":"NEW","reply":"2.0 已经是这样了：开机自启时 Tai 只在托盘里运行，不会弹出主界面，需要时单击托盘图标就能打开，不用改任何设置。欢迎升级 v2.0.0 试试：https://github.com/woijfwefw/Tai/releases/tag/v2.0.0 ，有问题直接在这里留言。"},
{"n":210,"action":"close-duplicate","close_reason":"DUPLICATE","mark_answer":false,"maps_to":"#99","reply":"2.0 可以在 设置 › 关于 点「打开日志目录」或「复制诊断信息」拿到日志。换了启动器就能统计，很可能是原来的方式启动的程序 Tai 读不到进程信息，那段时间就没记上。1.x 读不到以管理员身份运行的程序，2.0 换了读取方式，这类程序一般已经能记上了；剩下少数带反作弊保护的游戏还可能读不到，统一在 #99 里修（读不到程序路径时也按进程名照常记录）。这条按重复关闭，升级后还有漏记，直接在这里留言并附上诊断信息。"},
{"n":222,"action":"close-resolved","close_reason":"RESOLVED","mark_answer":false,"maps_to":"","reply":"可以。Brave 是 Chromium 内核，能直接装 Chrome 的扩展：先在 设置 › 网站统计 打开「启用网站浏览统计」，再点旁边的「Chrome / Edge」链接，按说明在 Brave 里安装扩展就行，2.0 也会把 Brave 识别成浏览器。我们没有在 Brave 上实测过，有问题直接在这里留言，并附上 设置 › 关于 ›「复制诊断信息」的内容。"},
{"n":238,"action":"close-outdated","close_reason":"OUTDATED","mark_answer":false,"maps_to":"","reply":"这是 1.x 开启网页统计后的闪退问题。2.0 已经整个重写了网站统计的本机服务，崩溃也会写进日志，统计线程出错会自动重启。请升级到 v2.0.0：https://github.com/woijfwefw/Tai/releases/tag/v2.0.0 。如果还会闪退，直接在这里留言，并附上 设置 › 关于 ›「复制诊断信息」的内容。"},
{"n":252,"action":"build-then-close","close_reason":null,"mark_answer":false,"maps_to":"NEW","reply":"1.x 网页时长偏多，主要是因为离开、锁屏时浏览器扩展没有停，一直在计时。2.0 会在离开、锁屏、暂停和睡眠时通知扩展停止计时，这段时间的网页记录也会丢掉或截断；新版读取网页时长时，每小时最多按 60 分钟算，从 1.x 导入的异常记录也不会再显示成一天 50 小时。请升级到最新版，已装的扩展不用重装，有问题直接在这里留言。"},
{"n":275,"action":"answer-and-close","close_reason":"RESOLVED","mark_answer":true,"maps_to":"#258 #386","reply":"Tai 统计的是有焦点的那个窗口，你在主屏打游戏时，副屏的视频不算在用，所以不计时。现在可以在 设置 › 关联 把游戏和视频软件放进同一组，打游戏时视频软件会同步计时，这部分显示在视频软件详情的「关联计时」里，不算进总时长。「后台播放声音时也计时」在 #258 跟进。有问题直接在这里留言。"},
{"n":282,"action":"close-resolved","close_reason":"RESOLVED","mark_answer":false,"maps_to":"#125","reply":"这个功能 2.0 里也有：在「分类」页右键一个分类选「编辑…」，打开「目录匹配」，再点「添加目录」选 Steam 的游戏目录或工作文件夹。之后从这些目录运行、还没分类的程序会自动归进这个分类。按程序名通配符自动归类（比如 steam*）在 #125 跟进。欢迎升级 v2.0.0：https://github.com/woijfwefw/Tai/releases/tag/v2.0.0 ，有问题直接在这里留言。"},
{"n":313,"action":"not-planned-close","close_reason":"OUTDATED","mark_answer":false,"maps_to":"#308","reply":"Edge 正式版和 Beta 版的进程都叫 msedge，Tai 一直按进程名识别应用，忽略、关联、分类和旧数据都依赖这一点，要分开就得改动整个识别方式，所以暂时不打算区分，两个版本的时间会合在一起（同 #308）。装了浏览器扩展的话，两个版本里看的网页都会照常记录网站时长。抱歉之前的回复没有兑现，这条先关闭，谢谢理解。"},
{"n":339,"action":"close-duplicate","close_reason":"DUPLICATE","mark_answer":false,"maps_to":"#167","reply":"这是 1.x 的问题。2.0 已经重写：Tai 同时只能运行一个，后台已经有 Tai 时再双击图标，会直接把窗口调出来，不会再卡在「加载中」；资源管理器重启后托盘图标也会重新出现。休眠唤醒、开机自启后托盘消失的问题统一在 #167 跟进验证，这条按重复关闭。请升级到 v2.0.0，还有问题直接在这里留言，并附上 设置 › 关于 ›「复制诊断信息」的内容。"},
{"n":359,"action":"answer-and-close","close_reason":"RESOLVED","mark_answer":true,"maps_to":"#307","reply":"2.0 不需要管理员权限：安装版默认装在当前用户目录，也可以用免安装 zip，开机自启写在当前用户自己的启动项里。装好后在 设置 › 启动 打开「开机自启动」就行。少数以管理员身份运行的软件可能统计不到。下载地址：https://github.com/woijfwefw/Tai/releases/tag/v2.0.0 。我们还没在没有管理员权限的账户上实测过自启，如果没生效，直接在这里留言。"},
{"n":366,"action":"not-planned-close","close_reason":"OUTDATED","mark_answer":false,"maps_to":"#109 #362","reply":"谢谢愿意付费支持！上架 Steam 需要交上架费、通过审核，还要长期维护商店页面，和上架微软商店（#109）一样，目前没有条件做。Tai 会继续在 GitHub 免费发布，之后也会支持 Scoop 和 winget 安装。番茄钟、专注计时暂不打算加入，Win11 自带的「时钟」里有专注时段可以用；「用太久了提醒我」在 #416 跟进。这条先关闭。"},
{"n":384,"action":"answer-and-close","close_reason":"RESOLVED","mark_answer":true,"maps_to":"#310","reply":"会统计。2.0 的规则是：5 分钟没有键鼠操作、电脑也没在放声音，才算离开；看网页视频有声音时，最长 2 小时不操作也会继续计时，网页时长也一起计。经常看静音视频的话，可以在 设置 › 行为 关掉「离开时停止计时」，锁屏和睡眠时仍然会停止。有问题直接在这里留言。"},
{"n":409,"action":"close-resolved","close_reason":"RESOLVED","mark_answer":false,"maps_to":"","reply":"2.0 已经可以了：选「月」时，在 1 月点 ‹ 会直接跳到上一年 12 月，「日」「周」也一样能跨年，也可以用键盘 ← → 切换。欢迎升级 v2.0.0 试试：https://github.com/woijfwefw/Tai/releases/tag/v2.0.0 ，有问题直接在这里留言。"},
{"n":420,"action":"answer-and-close","close_reason":"RESOLVED","mark_answer":true,"maps_to":"","reply":"2.0 重写了计时规则：Tai 每秒看一次前台窗口；5 分钟没有键鼠操作、电脑也没在放声音，就算离开，从最后一次操作的时间起不再计时；一直有声音的话最多也只多算 2 小时；锁屏和睡眠时马上停止。调暗屏幕不等于锁屏，但只要没在放声音，挂着闹钟睡觉也不会再一晚记 11 小时；不想统计闹钟，可以在 设置 › 行为 ›「忽略应用」里加上它。请升级到 v2.0.0 试试：https://github.com/woijfwefw/Tai/releases/tag/v2.0.0 ，有问题直接在这里留言。"},
{"n":11,"action":"answer-and-close","close_reason":"RESOLVED","mark_answer":true,"maps_to":"","reply":"谢谢反馈。2.0 已经整个重写了离开判断：5 分钟没有键鼠操作、电脑也没在放声音，就算离开，这 5 分钟也会扣掉；锁屏和睡眠会立刻停止计时；就算一直有声音，最多也只多算 2 小时。另外每个应用每小时最多记 60 分钟、每天最多 24 小时，不会再整夜都记上。这靠 设置 › 行为 ›「离开时停止计时」来控制，它默认开着，请保持打开。新版下载：https://github.com/woijfwefw/Tai/releases/tag/v2.0.0 ，有问题直接在这里留言。"},
{"n":39,"action":"not-planned-close","close_reason":"OUTDATED","mark_answer":false,"maps_to":"#362, #298","reply":"谢谢喜欢，也谢谢愿意帮忙！Tai 2.0 已经用 Rust + Tauri 重写，界面也全部重做了。置顶的计时浮窗和 Tai 安静待在托盘的设计方向不太一致，暂时不打算做，和 #362、#298 的处理一样。「某个应用用太久了提醒我」我们在 #416 跟进。新版下载：https://github.com/woijfwefw/Tai/releases/tag/v2.0.0 ，有想法直接在这里留言。"},
{"n":49,"action":"close-outdated","close_reason":"OUTDATED","mark_answer":false,"maps_to":"","reply":"这是 1.x 时期的统计分享。Tai 2.0 已经用 Rust + Tauri 重写，界面和统计都换了新版，欢迎来看看：https://github.com/woijfwefw/Tai/releases/tag/v2.0.0 。这条先按过时关闭，有问题直接在这里留言。"},
{"n":57,"action":"answer-and-close","close_reason":"RESOLVED","mark_answer":true,"maps_to":"#307, #167, #99","reply":"谢谢反馈。2.0 已经整个重写，不需要再用管理员身份运行：就算某个软件以管理员身份运行，Tai 也能识别并计时。开机自启改成写当前用户的启动项，每次启动都会检查，在 设置 › 启动 ›「开机自启动」里打开。请不要再给 Tai 勾选「以管理员身份运行」，不然 Windows 登录时会拦下它，自启就失效了。如果电脑上还装着 1.x，导入数据后记得点「关掉 1.x 自启」，免得两个版本同时记录。少数带反作弊保护的游戏可能还会少记，我们在 #99 跟进。新版下载：https://github.com/woijfwefw/Tai/releases/tag/v2.0.0 ，有问题直接在这里留言，并附上 设置 › 关于 里「复制诊断信息」的内容。"},
{"n":79,"action":"close-outdated","close_reason":"OUTDATED","mark_answer":false,"maps_to":"#386, #258, #243, #169, #342；NEW：离开时长可调、自定义应用图标；不建议做：手动记录屏幕外活动、多进程组合的行为规则","reply":"谢谢大家当时提的建议。这次征集是 1.x 时期的，2.0 已经用 Rust + Tauri 重写，很多建议已经做了：别名、网站时长、未分类、明细页「应用」「网站」一键切换、‹ › 按天和按周往回翻、自定义区间（含近 7 天），Tai 自己也不会被统计。还没做的在这些地方跟进：后台应用计时（#386、#258）、时间线（#243）、一天从几点开始（#169）、多台电脑合并数据（#342）。这条征集按过时关闭，新版下载：https://github.com/woijfwefw/Tai/releases/tag/v2.0.0 。对 2.0 有新想法，直接在这里留言或到 Issues 提。"},
{"n":103,"action":"answer-and-close","close_reason":"RESOLVED","mark_answer":false,"maps_to":"","reply":"补充一下 2.0 的情况：电脑睡眠或休眠时不会计时，Tai 会在睡眠前最后一秒结束统计，唤醒后重新开始。锁屏也会立刻停止计时；5 分钟没有键鼠操作、也没有声音在播放，同样会停止，并扣掉这 5 分钟。如果想离开时也继续计时，可以关掉 设置 › 行为 ›「离开时停止计时」，锁屏和睡眠时仍然不计时。新版下载：https://github.com/woijfwefw/Tai/releases/tag/v2.0.0"},
{"n":113,"action":"close-outdated","close_reason":"OUTDATED","mark_answer":false,"maps_to":"#167, #422","reply":"谢谢反馈。2.0 已经整个重写，1.x 负责自启和后台统计的代码都换掉了：开机自启写的是当前用户的启动项，每次启动都会检查、修正；后台统计出错时会自己恢复，崩溃信息也会写进日志。不需要、也请不要再给 Tai 设「以管理员身份运行」，那样反而会让自启失效。开机自启时 Tai 只在托盘里运行，不弹主界面，单击托盘图标就能打开。请升级到 v2.0.0：https://github.com/woijfwefw/Tai/releases/tag/v2.0.0 ，如果还会掉，直接在这里留言，并附上 设置 › 关于 里「复制诊断信息」的内容。"},
{"n":127,"action":"not-planned-close","close_reason":"OUTDATED","mark_answer":false,"maps_to":"#213","reply":"Thanks for your interest in Tai, and sorry the earlier promise wasn't kept. Tai 2.0 is a full rewrite (Rust + Tauri), and the UI is Chinese-only for now. Translating it means reworking every string, and we can't keep two languages in sync at the moment, so this is not planned for now (same as #213). If you have questions, just leave a comment here. 感谢关注，也抱歉之前答应的英文版没有兑现。2.0 已经整个重写，目前只有中文界面。多语言要改造全部文案，暂时没有精力长期维护两套语言，所以先不做（同 #213）。有问题直接在这里留言。"},
{"n":138,"action":"close-outdated","close_reason":"OUTDATED","mark_answer":false,"maps_to":"","reply":"谢谢反馈。1.x 那时是直接去读浏览器窗口上的内容来拿网址，收藏栏里的东西一多，就会把 Edge 拖慢。2.0 已经完全不这样做了，改成用浏览器扩展：扩展只申请标签页权限，只在切换和刷新标签页时记下当前网址，不会去碰收藏夹。请升级到 v2.0.0（https://github.com/woijfwefw/Tai/releases/tag/v2.0.0），然后按 设置 › 网站统计 里的链接装上扩展。如果 Edge 还卡，直接在这里留言，并附上 设置 › 关于 里「复制诊断信息」的内容。"},
{"n":148,"action":"build-then-close","close_reason":null,"mark_answer":false,"maps_to":"NEW","reply":"谢谢建议！2.0 里在概览的「屏幕时间」图上点某个小时，会弹出这个小时用了哪些应用，但目前还不显示分类。这个改动不大，我们打算在弹出列表里每个应用后面加上分类的颜色和名称，网站也一样。新版下载：https://github.com/woijfwefw/Tai/releases/tag/v2.0.0 ，有想法直接在这里留言。"},
{"n":175,"action":"close-outdated","close_reason":"OUTDATED","mark_answer":false,"maps_to":"","reply":"谢谢反馈。1.x 的界面在数据多了以后会越来越慢。2.0 已经用 Rust + Tauri 整个重写：数据库加了索引，长列表只显示看得见的那部分，应用和分类多的时候也会快很多。1.x 的数据可以在 设置 › 数据 ›「从 1.x 导入」里导进来。请升级到 v2.0.0：https://github.com/woijfwefw/Tai/releases/tag/v2.0.0 ，如果还觉得卡，直接在这里留言，并附上 设置 › 关于 里「复制诊断信息」的内容。"},
{"n":189,"action":"not-planned-close","close_reason":"OUTDATED","mark_answer":false,"maps_to":"#145, #47","reply":"谢谢建议。Tai 2.0 只记录前台是哪个程序，出于隐私考虑不读取窗口标题，所以没法把同一个程序打开的不同文档分到不同分类，暂时不打算做。浏览器里的网页是例外：装了扩展后，每个网站都可以单独分类。有问题直接在这里留言。"},
{"n":207,"action":"close-duplicate","close_reason":"DUPLICATE","mark_answer":false,"maps_to":"#221, #342（#301 不做）；单独导出、导入分类为 NEW","reply":"谢谢建议，也很高兴 Tai 帮你看清了时间花在了哪里。Tai 坚持数据只存在本机，不做账号同步（同 #301）。多台电脑的需求，我们打算分两步来解决：#221 自动备份到你自己选的文件夹（可以是坚果云或 OneDrive 的同步目录），#342 把另一台电脑的数据合并导入，本机已有的分类不会被覆盖。这条按重复关闭，进展请关注这两个 issue，有问题直接在这里留言。"},
{"n":212,"action":"close-resolved","close_reason":"RESOLVED","mark_answer":false,"maps_to":"","reply":"2.0 已经是这样了：开机自启时 Tai 只在托盘里运行，不会弹出主界面，需要时单击右下角的托盘图标就能打开。开机自启在 设置 › 启动 ›「开机自启动」里打开。新版下载：https://github.com/woijfwefw/Tai/releases/tag/v2.0.0 ，有问题直接在这里留言。"},
{"n":224,"action":"close-resolved","close_reason":"RESOLVED","mark_answer":false,"maps_to":"#122, #305","reply":"2.0 已经支持了：在 设置 › 外观 ›「主题」里选「跟随系统」，Windows 切换深浅色时 Tai 会马上跟着变。Auto Dark Mode 切换的是系统的应用深浅色，同样会生效。新版下载：https://github.com/woijfwefw/Tai/releases/tag/v2.0.0 ，有问题直接在这里留言。"},
{"n":239,"action":"close-resolved","close_reason":"RESOLVED","mark_answer":false,"maps_to":"","reply":"（讨论已由作者关闭，不需要回复。如果要补一句：2.0 目前只提供 x64 版本，Windows 11 的 ARM 设备可以通过系统自带的 x64 模拟运行；在 ARM 设备上遇到问题，直接在这里留言，并附上 设置 › 关于 里「复制诊断信息」的内容。）"},
{"n":254,"action":"close-outdated","close_reason":"OUTDATED","mark_answer":false,"maps_to":"","reply":"（讨论已经关闭。如果要补一句：这是 1.x 的公告，2.0 已经用 Rust 重写了网站统计服务，1.x 那套代码已经不用了。新版下载：https://github.com/woijfwefw/Tai/releases/tag/v2.0.0 ）"},
{"n":277,"action":"close-outdated","close_reason":"OUTDATED","mark_answer":false,"maps_to":"","reply":"这是 1.5.0.2 预览版的公告，现在已经过时了。Tai 2.0 已经用 Rust + Tauri 重写，下载：https://github.com/woijfwefw/Tai/releases/tag/v2.0.0 ；浏览器扩展的安装链接在 设置 › 网站统计 里。评论里问的网站分类，2.0 可以做：在明细页切到「网站」，右键网站，选「改分类」。有问题直接在这里留言。"},
{"n":291,"action":"not-planned-close","close_reason":"OUTDATED","mark_answer":false,"maps_to":"#213","reply":"Thank you very much for offering to help, and sorry this never moved forward. Tai 2.0 is a full rewrite: the UI is now Vue 3 (no longer C#) and Chinese-only. Even with help on the translation, keeping every string in sync in two languages is more than we can maintain right now, so i18n is not planned for now (see #213). If you have questions, just leave a comment here. 非常感谢愿意帮忙，也抱歉一直没有推进。2.0 已经整个重写，界面改用 Vue 3，目前只有中文。多语言要长期同步维护两套文案，暂时做不到，所以先不做（同 #213）。有问题直接在这里留言。"},
{"n":314,"action":"close-duplicate","close_reason":"DUPLICATE","mark_answer":false,"maps_to":"#258, #386","reply":"Thanks for the suggestion. Tai 2.0 still only counts the app in the foreground. Timing apps in the background (for example a music player while it plays) is tracked in #258, together with #386. The current idea is a list of apps you pick to be timed in the background too, kept apart from screen time. Closing this as a duplicate; please follow #258, and leave a comment here if you have questions. 谢谢建议。2.0 目前只统计前台的应用。音乐软件在后台播放也计时的需求，统一在 #258（和 #386 一起）跟进，初步想法是让你挑几个「后台也计时的应用」，和屏幕时间分开记。这条按重复关闭，有问题直接在这里留言。"},
{"n":344,"action":"not-planned-close","close_reason":"OUTDATED","mark_answer":false,"maps_to":"#298, #362","reply":"谢谢建议和截图，桌面上放一块统计确实好看。不过常驻桌面的浮窗或小组件，和 Tai 安静待在托盘的设计方向不太一致，和 #298、#362 一样，暂时不打算做。2.0 的概览页把今天的屏幕时间、分类和各时段的使用都放在一屏里，单击托盘图标就能打开看。新版下载：https://github.com/woijfwefw/Tai/releases/tag/v2.0.0 ，有问题直接在这里留言。"},
{"n":361,"action":"close-duplicate","close_reason":"DUPLICATE","mark_answer":false,"maps_to":"#416, #276","reply":"谢谢建议。我们计划在 #416 里做使用时长提醒：给应用、网站或分类设每天的上限（比如某个游戏每天 60 分钟），超过就弹出 Windows 通知。强制关闭或锁住程序容易让正在做的工作丢失，所以不打算做硬性限制。这条按重复关闭，进展请关注 #416，有问题直接在这里留言。"},
{"n":368,"action":"answer-and-close","close_reason":"RESOLVED","mark_answer":false,"maps_to":"NEW（和 #410 合并：前台是覆盖层窗口时，把时间记给下面的程序；可以放进 #99「游戏与手柄」组）","reply":"谢谢反馈。Tai 只统计在前台的窗口，AMD 驱动被记上，多半是它的覆盖层（比如游戏里按 Alt+R 打开的面板）或某个看不见的窗口拿到了焦点。在 2.0 里可以先到明细页右键它，选「忽略这个应用」，它就不会再出现在统计里，不过这段时间暂时也不会算给游戏。我们打算研究让 Tai 认出这类看不见的覆盖层窗口，把时间记给下面真正在用的程序，会和游戏计时的改进（#99）一起看。新版下载：https://github.com/woijfwefw/Tai/releases/tag/v2.0.0 ，有问题直接在这里留言。"},
{"n":387,"action":"answer-and-close","close_reason":"RESOLVED","mark_answer":true,"maps_to":"NEW（进程名匹配不区分大小写）","reply":"Excel 的进程名是「EXCEL」（全大写），PPT 是「POWERPNT」。白名单按进程名匹配，而且区分大小写，所以填「Excel」或「Microsoft Excel」都匹配不上。在 2.0 里打开 设置 › 行为 ›「白名单模式」，加上 EXCEL 和 POWERPNT 就能统计了。不确定进程名时，可以先关掉白名单用一下这个软件，再到明细页右键它，选「复制进程名」。我们也打算把匹配改成不区分大小写，免得再踩这个坑。新版下载：https://github.com/woijfwefw/Tai/releases/tag/v2.0.0 ，有问题直接在这里留言。"},
{"n":410,"action":"build-then-close","close_reason":null,"mark_answer":false,"maps_to":"NEW（和 #368 合并；可以放进第一批 #99「游戏与手柄」组）","reply":"谢谢反馈。Tai 每秒看一次当前的前台窗口属于哪个程序，插帧软件在游戏上面盖了一层自己的窗口，所以时间被记到了它头上。临时办法：在 设置 › 关联 里把插帧软件和游戏放进同一组，游戏会同步计时，这部分会显示在游戏详情的「关联计时」里，但不算进总时长。我们打算让 Tai 认出这类覆盖层窗口，把时间直接记给下面的游戏，会和游戏计时的改进（#99）一起做。新版下载：https://github.com/woijfwefw/Tai/releases/tag/v2.0.0 ，有问题直接在这里留言。"},
{"n":422,"action":"build-then-close","close_reason":null,"mark_answer":false,"maps_to":"NEW（挂在 #167 自启修正组）","reply":"谢谢建议，记录断掉好几天确实很糟心。2.0 已经整个重写：后台统计出错时会自己恢复，不会悄悄停掉，出错原因也会写进日志；开机自启每次启动都会检查、修正。我们不打算用计划任务定时启动：它需要额外权限（1.x 的自启问题就出在这里），而且重复启动会把主界面弹出来。我们在考虑让 Windows 在 Tai 意外退出后自动把它重新打开。请先升级到 v2.0.0 用一段时间：https://github.com/woijfwefw/Tai/releases/tag/v2.0.0 ，如果还会掉，直接在这里留言，并附上 设置 › 关于 里「复制诊断信息」的内容。"},
{"n":23,"action":"close-duplicate","close_reason":"DUPLICATE","mark_answer":false,"maps_to":"#416（#276）","reply":"谢谢大家的讨论！「用到一定时长就提醒」我们会做成使用时长提醒：可以给应用、网站或分类设每天的时长上限，超过后弹出系统通知，首版按当天累计时长算，进展在 #416 跟进。像评论里说的，Tai 不是监管软件，强制关闭或锁定程序容易丢掉正在做的工作，也很容易绕过，所以不打算做。这里先按重复关闭，有想法直接在这里留言。"},
{"n":41,"action":"close-resolved","close_reason":"RESOLVED","mark_answer":false,"maps_to":"","reply":"这个在 2.0 里已经有了：概览 页「屏幕时间」卡片的标题旁会显示所选时间段的总时长，多天时还会显示日均；顶栏右侧可以切换 日 / 周 / 月 / 年 / 自定义。选周或月时柱状图按天显示，「近 12 月」卡片按月显示每月日均。欢迎下载 v2.0.0 试试：https://github.com/woijfwefw/Tai/releases/tag/v2.0.0 ，有问题直接在这里留言。"},
{"n":51,"action":"close-outdated","close_reason":"OUTDATED","mark_answer":false,"maps_to":"","reply":"这是 1.0.0.3 时期的升级说明，已经过时了，帖子里的修复包也不再需要。Tai 2.0 已经用 Rust 重写，下载 v2.0.0（https://github.com/woijfwefw/Tai/releases/tag/v2.0.0）后，第一次启动一般会自动发现 1.x 的数据并提示导入；没找到的话，可以在 设置 › 数据 ›「从 1.x 导入」里手动选择旧版文件夹，不用再改 data.db.version。这里先关闭，有问题直接在这里留言。"},
{"n":62,"action":"close-resolved","close_reason":"RESOLVED","mark_answer":false,"maps_to":"#298 #362（悬浮窗，不做）","reply":"分类颜色 2.0 里也有：在 分类 页右键一个分类 ›「编辑…」，可以选预设颜色，也可以点「+」自定义任意颜色，图表里的这个分类都会用这个颜色。悬浮窗显示当前窗口计时这个想法，和 Tai 安静待在托盘的设计不太一致，暂不计划做。这里先关闭，欢迎下载 v2.0.0 试试，有问题直接在这里留言。"},
{"n":81,"action":"close-outdated","close_reason":"OUTDATED","mark_answer":false,"maps_to":"","reply":"感谢大家参与投票！结果已经落实：Tai 2.0 支持 Chrome、Edge 和 Firefox 的扩展；Vivaldi、百分浏览器这类 Chromium 内核的浏览器，一般可以直接安装 Chrome 版扩展。开关在 设置 › 网站统计 ›「启用网站浏览统计」，下面的说明里就有扩展链接。投票已经结束，先关闭，有问题直接在这里留言。"},
{"n":104,"action":"close-resolved","close_reason":"RESOLVED","mark_answer":false,"maps_to":"","reply":"2.0 里已经可以直接分类了：在 明细 页右键任意应用（包括未分类的）›「改分类」，选一个分类就行，最后还有「新建分类…」；直接点列表里的分类那一格也行，多选后还能一起改。打开应用详情页，左侧卡片里也有分类下拉框。欢迎下载 v2.0.0 试试：https://github.com/woijfwefw/Tai/releases/tag/v2.0.0 ，有问题直接在这里留言。"},
{"n":118,"action":"close-resolved","close_reason":"RESOLVED","mark_answer":false,"maps_to":"","reply":"2.0 支持任意时间段：在顶栏右侧选「自定义」，在日历上点开始和结束两天就生效，比如 10 月 25 日到 11 月 25 日。日历旁边还有 近 7 天、近 30 天、本月、上月、今年、去年 这些快捷选项，概览、明细、分类和详情页都能用，近半年也可以用自定义选出来。欢迎下载 v2.0.0 试试，有问题直接在这里留言。"},
{"n":129,"action":"not-planned-close","close_reason":"OUTDATED","mark_answer":false,"maps_to":"NEW","reply":"谢谢建议。2.0 的界面重新设计成一屏放下多张图表，加背景图会影响图表和文字的可读性，所以暂不计划做换背景或同步壁纸。目前可以在 设置 › 外观 ›「主题」里选浅色、深色或跟随系统。这里先关闭，有想法直接在这里留言。"},
{"n":141,"action":"answer-and-close","close_reason":"RESOLVED","mark_answer":true,"maps_to":"#294（检查更新）","reply":"Tai 2.0 的数据保存在程序所在文件夹的 Data 里，位置可以在 设置 › 数据 ›「数据目录」点「打开」查看。安装版直接运行新版的 setup.exe 覆盖安装就行，数据会保留；免安装版用新的 tai-app.exe 替换旧的即可。2.0 暂时还没有 1.x 那个一键检查更新，已经在计划里（#294）。从 1.x 升级到 2.0，可以在 设置 › 数据 ›「从 1.x 导入」里选择旧版文件夹；保险起见，升级前先从托盘退出 Tai，把 Data 文件夹复制一份。"},
{"n":161,"action":"answer-and-close","close_reason":"RESOLVED","mark_answer":true,"maps_to":"","reply":"2.0 里微信小程序的窗口属于 WeChatAppEx 这个进程，和微信主程序分开记录，显示为「微信小程序」。它默认算作后台程序，要在 明细 页列表的 ⋯ 菜单里打开「显示后台程序」才能看到。Tai 出于隐私不读取窗口标题，所以分不出具体是哪个小程序，所有小程序会合在一起算。不想统计微信本身的话，可以在 设置 › 行为 ›「忽略应用」里加上微信的进程名（WeChat 或 Weixin），之后就不再记录了。"},
{"n":180,"action":"close-outdated","close_reason":"OUTDATED","mark_answer":false,"maps_to":"","reply":"1.5.0.0 和 1.5.0.1 是通过读取浏览器界面来获取网址的，可能让浏览器变卡甚至无响应。之后的版本和 2.0 都改用浏览器扩展，扩展只读取当前标签页的网址和标题，不会刷新或改动页面。页面偶尔自动刷新，多半是浏览器在内存紧张时重新加载了休眠的标签页。请升级到 v2.0.0，并按 设置 › 网站统计 里的链接安装扩展，有问题直接在这里留言。"},
{"n":190,"action":"close-resolved","close_reason":"RESOLVED","mark_answer":false,"maps_to":"","reply":"已经支持了：Firefox 用户可以在 Mozilla 扩展商店搜索 Tai Sentry 安装，这个版本由社区成员上架维护。设置里的 Firefox 链接指向扩展源码，只能临时载入，重启浏览器后就没了，日常使用建议装商店版。装好后在 Tai 的 设置 › 网站统计 打开「启用网站浏览统计」，下面的「服务状态」显示运行中、扩展图标变成彩色，就说明连上了。有问题直接在这里留言。"},
{"n":208,"action":"keep-open","close_reason":null,"mark_answer":false,"maps_to":"NEW","reply":"2.0 里现在可以这样删：应用详情页左侧卡片的 ⋯ 里有「清空 12 月统计」这样的按月清空和「清空全部统计」，明细 页右键应用也能「清空统计」；网站详情页 ⋯ 里有「清空统计」；设置 › 数据 ›「清空数据」可以按日期范围清空所有应用和网站。只删除某一个应用在某几天或某个小时的记录，目前还做不到，这个想法我们记下了。这里先保留，有补充直接在这里留言。"},
{"n":215,"action":"not-planned-close","close_reason":"OUTDATED","mark_answer":false,"maps_to":"#321 #301（不做）；#221 #342","reply":"谢谢喜欢！Tai 只做 Windows 电脑上的统计，手机版要完全重写，而且安卓自带的「数字健康」就能看手机的使用时长，所以暂不计划做安卓版。Tai 也坚持数据只存在本机，不做账号和云同步；多台电脑之间汇总，我们准备用自动备份（#221）和合并导入（#342）来解决。这里先关闭，有问题直接在这里留言。"},
{"n":225,"action":"close-resolved","close_reason":"RESOLVED","mark_answer":false,"maps_to":"","reply":"2.0 已经可以了：打开应用详情页，左侧卡片里有一个分类下拉框，直接选分类就行，最后一项「新建分类…」还能当场建一个新分类。在 明细 页右键应用 ›「改分类」也可以。欢迎下载 v2.0.0 试试：https://github.com/woijfwefw/Tai/releases/tag/v2.0.0 ，有问题直接在这里留言。"},
{"n":241,"action":"close-outdated","close_reason":"OUTDATED","mark_answer":false,"maps_to":"","reply":"1.x 会全局监听键盘，所以在桌面按 F5 时 Tai 也跟着刷新。2.0 已经重写，不再监听任何全局按键，只看最后一次键鼠操作的时间来判断你是否离开；在 Tai 窗口里按 F5 也不会刷新界面。请升级到 v2.0.0：https://github.com/woijfwefw/Tai/releases/tag/v2.0.0 ，有问题直接在这里留言。"},
{"n":261,"action":"close-outdated","close_reason":"OUTDATED","mark_answer":false,"maps_to":"#167 #392","reply":"这两点 2.0 都重写了：开机自启改成写当前用户的启动项，每次启动都会检查启动项和设置是否一致，不一致会自动修正；设置 › 常规 ›「记住窗口大小」现在关到托盘、退出、关机时都会保存，也会记住是否最大化。数据丢失的原因你已经找到了，从 1.x 升级时可以在 设置 › 数据 ›「从 1.x 导入」把旧数据导进来。自启的后续验证统一在 #167 跟进，有问题直接在这里留言。"},
{"n":279,"action":"keep-open","close_reason":null,"mark_answer":false,"maps_to":"第一批「浏览器扩展发布」（配合 #326）","reply":"Tai 2.0 已经发布：https://github.com/woijfwefw/Tai/releases/tag/v2.0.0 。2.0 里开关改到了 设置 › 网站统计 ›「启用网站浏览统计」，下面的「服务状态」会显示本机服务是否在运行；扩展报 ERR_CONNECTION_REFUSED 说明 Tai 没在运行或者这个开关没打开（8908 是你电脑上的本机端口，不是服务器）。扩展只读取标签页的网址和标题，不会拦截网页加载。Chrome / Edge 暂时继续用本帖的扩展，Firefox 可以在 Mozilla 扩展商店搜索 Tai Sentry（社区成员维护）。配合 2.0 的新版扩展会随后附在 Release 里，到时会更新本帖，有问题直接在这里留言。"},
{"n":303,"action":"close-duplicate","close_reason":"DUPLICATE","mark_answer":false,"maps_to":"#169（#414）","reply":"谢谢建议！自定义一天从几点开始算（比如凌晨 6 点前的记录算进前一天）和 #169 是同一个需求，已经列在我们的计划里，统一在 #169 跟进。这里按重复关闭，进展请关注 #169，有补充直接在这里留言。"},
{"n":318,"action":"close-outdated","close_reason":"OUTDATED","mark_answer":false,"maps_to":"","reply":"感谢当初的分享，帮了不少 Firefox 用户！这里的 xpi 是 1.x 时期根据旧版扩展重新打包的，现在已经不需要了：Firefox 用户可以直接在 Mozilla 扩展商店搜索 Tai Sentry 安装，扩展源码也已经放进仓库的 WebExtensions/Firefox。建议同时升级到 Tai v2.0.0：https://github.com/woijfwefw/Tai/releases/tag/v2.0.0 。这里先按过时关闭，有问题直接在这里留言。"},
{"n":349,"action":"answer-and-close","close_reason":"RESOLVED","mark_answer":false,"maps_to":"","reply":"可以的。Tai 使用 MIT 协议，学习、参考 UI 和思路、用 Electron 重新实现都没问题；如果直接复制了代码，记得保留原来的版权和许可声明。顺带一提，2.0 已经用 Rust + Tauri 重写，源码在仓库的 rust 目录，界面是 Vue 3，也欢迎参考。祝练手顺利！"},
{"n":363,"action":"answer-and-close","close_reason":"RESOLVED","mark_answer":false,"maps_to":"","reply":"Tai 2.0 每秒看一次当前前台窗口属于哪个程序，就给这个程序计时；切换到别的窗口时，上一段就结束了。所以算的是「在前台停留了多久」，不是每个软件各有一个计时器。5 分钟没有键鼠操作、也没有声音在播放时算「离开」，从最后一次操作起不再计时（有声音时最长 2 小时）；锁屏和睡眠会立即停止。记录每分钟写入一次。如果想把离开前的这段也算进去，可以在 设置 › 行为 关掉「离开时停止计时」。"},
{"n":374,"action":"keep-open","close_reason":null,"mark_answer":false,"maps_to":"NEW","reply":"目前 2.0 的分类图标只能从自带的 44 个表情里选：在 分类 页右键分类 ›「编辑…」，点名称左边的图标就能换。支持任意 Windows 表情符号（比如用 Win + . 直接输入）这个想法我们记下了，这里先保留，有补充直接在这里留言。"},
{"n":390,"action":"close-duplicate","close_reason":"DUPLICATE","mark_answer":false,"maps_to":"#416（#276）","reply":"谢谢建议！给应用设每天的使用时长上限已经排进计划，统一在 #416 跟进：可以给单个游戏、网站，或者你自己建的「游戏」分类设分钟数，当天超过就弹出 Windows 通知。为了不丢失正在进行的游戏或工作，不会像手机那样强制关闭程序。这里按重复关闭，进展请关注 #416，有问题直接在这里留言。"},
{"n":411,"action":"close-duplicate","close_reason":"DUPLICATE","mark_answer":false,"maps_to":"#342（#393）","reply":"把几台电脑的数据合并到一起，和 #342 是同一个需求，已经排进计划，会支持选择合并还是替换。现在 2.0 的 设置 › 数据 ›「从 1.x 导入」只能整体替换，导入前会自动备份。如果只是换电脑，可以先从托盘退出 Tai，把旧电脑程序目录里的 Data、AppIcons、WebFavicons 文件夹复制到新电脑 Tai 的程序目录；目录位置在 设置 › 数据 ›「数据目录」点「打开」就能看到。这里按重复关闭，进展请关注 #342，有问题直接在这里留言。"},
{"n":426,"action":"verify-then-close","close_reason":null,"mark_answer":false,"maps_to":"NEW（相关 #167 真机验证、1.x #385）","reply":"谢谢反馈。1.x 在睡眠唤醒后有已知的闪退问题。2.0 已经用 Rust 重写，能识别睡眠并在唤醒后接着记录，统计线程出错也会自动恢复，并把错误写进日志。请下载 v2.0.0 试试：https://github.com/woijfwefw/Tai/releases/tag/v2.0.0 ，旧数据可以在 设置 › 数据 ›「从 1.x 导入」里导进来。如果睡眠后 Tai 还是退出了，请直接在这里留言，并附上 设置 › 关于 里「复制诊断信息」的内容。"},
{"n":27,"action":"close-resolved","close_reason":"RESOLVED","mark_answer":false,"maps_to":"","reply":"2.0 只按进程名来识别应用，Logseq 更新后目录从 app-0.5.7 换成 app-0.5.8，也还是同一个「Logseq」，时长会接着累计，Tai 只把记录的程序路径改成新的。下载：https://github.com/woijfwefw/Tai/releases/tag/v2.0.0 。这条先关闭，有问题直接在这里留言。"},
{"n":43,"action":"close-resolved","close_reason":"RESOLVED","mark_answer":false,"maps_to":"","reply":"2.0 在 设置 › 数据 ›「导出数据」里选好日期范围就能导出，一次生成三个 CSV：每日、时段、网页。评论里提到的两个问题也改了：没分类的应用会标成「未分类」照常导出，网页浏览记录单独导出一个文件。文件用 Excel 能直接打开，中文不会乱码。下载：https://github.com/woijfwefw/Tai/releases/tag/v2.0.0 ，有问题直接在这里留言。"},
{"n":52,"action":"close-outdated","close_reason":"OUTDATED","mark_answer":false,"maps_to":"","reply":"这是 1.x 时期的更新公告，现在已经过时了。Tai 2.0 已经用 Rust + Tauri 整个重写，下载：https://github.com/woijfwefw/Tai/releases/tag/v2.0.0 。公告里的功能 2.0 都还在：设置 › 数据 ›「清空数据」可以选日期范围，设置 › 行为 ›「忽略应用」支持正则表达式。有问题直接在这里留言。"},
{"n":66,"action":"answer-and-close","close_reason":"RESOLVED","mark_answer":true,"maps_to":"","reply":"补充一下：这些 AppModelID 为 0 的行是很早的版本升级时没迁移成功留下的，不对应任何应用。2.0 读取时会直接跳过它们，不显示，也不算进总时长，所以不用手动删除。维护者上面的回复会标为答案，有问题直接在这里留言。（建议把 noberumotto 2022-10-09 那条评论标为答案）"},
{"n":84,"action":"not-planned-close","close_reason":"OUTDATED","mark_answer":false,"maps_to":"NEW","reply":"2.0 的分类页已经不按加入顺序排了：「未分类」在最上面，其他分类按这段时间的用时从多到少排；分类里的应用也按用时排，常用的会自动排在前面。手动拖动排序目前没有计划，这条先关闭。如果按用时排还是不顺手，直接在这里留言说说你的用法。"},
{"n":106,"action":"build-then-close","close_reason":null,"mark_answer":false,"maps_to":"#243（第三批：时间线）","reply":"新版在概览里加了「时间线」卡片：选某一天时，可以看到从早到晚每一段在用哪个应用。这项数据从这个版本开始记录，之前的日子仍然按小时显示。谢谢大家画的草图，对应的 issue 是 #243，有问题直接在这里留言。（时间线功能发版后再发这条回复并关闭）"},
{"n":119,"action":"answer-and-close","close_reason":"RESOLVED","mark_answer":true,"maps_to":"","reply":"2.0 重写了计时：Tai 每秒看一次时间，发现系统时间被往回调，或者一下子往前跳了 15 秒以上，就先把正在记的这一段结束，调时间造成的差值不计入。每个应用每小时、每天的时长也有上限，不会再因为改时间多出一大截。下载：https://github.com/woijfwefw/Tai/releases/tag/v2.0.0 ，如果还遇到，直接在这里留言，并附上 设置 › 关于 里「复制诊断信息」的内容。"},
{"n":130,"action":"not-planned-close","close_reason":"OUTDATED","mark_answer":false,"maps_to":"","reply":"Unity 模式下的窗口在 Windows 看来都属于 VMware 自己的进程。Tai 只记录前台是哪个程序，出于隐私也不读窗口标题，所以分不出虚拟机里具体是哪个应用。虚拟机里的程序本来就属于另一台系统，所以 2.0 也不打算单独拆开统计，这条先关闭。可以在 VMware 的详情页点名字旁边的铅笔设个别名（比如「虚拟机」），有问题直接在这里留言。"},
{"n":142,"action":"answer-and-close","close_reason":"RESOLVED","mark_answer":false,"maps_to":"#386（第三批：后台计时）","reply":"可以：在 2.0 的 设置 › 行为 里关掉「离开时停止计时」，没有键鼠操作时也会继续计前台程序的时间。要注意两点：锁屏或睡眠时一定会停止计时；Tai 只计当前在前台的那个程序。所以夜里跑测试时，要把测试软件留在前台，也不要锁屏。程序不在前台、只要在运行就计时的功能在 #386 跟进（锁屏时同样不计）。下载：https://github.com/woijfwefw/Tai/releases/tag/v2.0.0 ，有问题直接在这里留言。"},
{"n":168,"action":"close-duplicate","close_reason":"DUPLICATE","mark_answer":false,"maps_to":"#167（第一批：自启修正，真机验证后关闭）","reply":"这个问题统一在 issue #167 跟进，这里按重复关闭。2.0 已经整个重写：开机自启改成写当前用户的启动项，不再用 1.x 的计划任务；每次启动都会检查启动项，丢了会自动补上；后台已经有 Tai 时再双击图标，会直接调出窗口。升级后如果还不能自启，请在 #167 留言，并附上 设置 › 关于 里「复制诊断信息」的内容。下载：https://github.com/woijfwefw/Tai/releases/tag/v2.0.0"},
{"n":181,"action":"close-resolved","close_reason":"RESOLVED","mark_answer":false,"maps_to":"","reply":"已经这么做了：从 1.5.0.2 开始，网站统计改由浏览器扩展完成，2.0 也是一样。在 设置 › 网站统计 打开「启用网站浏览统计」，再按旁边的链接装 Chrome / Edge 或 Firefox 扩展。扩展只和本机的 Tai 通信，不经过外部服务器。评论里说的 Edge 崩溃是旧版读取浏览器的方式导致的，2.0 已经不用那种方式了。下载：https://github.com/woijfwefw/Tai/releases/tag/v2.0.0 ，有问题直接在这里留言。"},
{"n":192,"action":"close-resolved","close_reason":"RESOLVED","mark_answer":false,"maps_to":"","reply":"补充一下：2.0 开机自启时只在托盘里运行，不会弹出主界面，需要时单击托盘图标打开就行。下载：https://github.com/woijfwefw/Tai/releases/tag/v2.0.0 ，有问题直接在这里留言。（讨论已经关闭，这条回复可发可不发）"},
{"n":209,"action":"close-resolved","close_reason":"RESOLVED","mark_answer":false,"maps_to":"","reply":"2.0 里也有：在 设置 › 行为 打开「白名单模式」，把要统计的进程名加进去（也支持正则表达式），之后只会记录名单里的应用。名单可以导入或导出成文件，方便换电脑时带走。下载：https://github.com/woijfwefw/Tai/releases/tag/v2.0.0 ，有问题直接在这里留言。"},
{"n":219,"action":"close-resolved","close_reason":"RESOLVED","mark_answer":false,"maps_to":"#125（按通配符归类在第二批做）","reply":"2.0 里叫「目录匹配」：在分类页右键一个分类 ›「编辑…」，打开「目录匹配」开关，点「添加目录」选 Steam 的游戏安装目录。之后从这个目录里运行、还没分类的程序会自动归进这个分类，已经手动分过类的不会被改。按程序名通配符归类的功能在 #125 跟进。下载：https://github.com/woijfwefw/Tai/releases/tag/v2.0.0 ，有问题直接在这里留言。"},
{"n":230,"action":"close-resolved","close_reason":"RESOLVED","mark_answer":false,"maps_to":"","reply":"补充一下：2.0 的 设置 › 外观 ›「主题」可以选「跟随系统」，会随 Windows 的深浅色自动切换。界面也整个重做了，不再单独设置强调色：整体配色取自 Tai 的 logo，图表里应用和网站的颜色取自各自的图标，所以各页面的颜色是一致的。下载：https://github.com/woijfwefw/Tai/releases/tag/v2.0.0 （讨论已经关闭，这条回复可发可不发）"},
{"n":250,"action":"close-outdated","close_reason":"OUTDATED","mark_answer":false,"maps_to":"","reply":"谢谢当时提供的崩溃信息。出错的 UIAutomationCore.dll 是 Windows 的界面自动化组件，1.x 早期版本用它读取浏览器网址，很可能就是这里出的问题；2.0 已经用 Rust + Tauri 整个重写，网站统计改用浏览器扩展，不再用这个组件。2.0 的统计线程就算出错，也会自动重启，并写进日志。请升级到 https://github.com/woijfwefw/Tai/releases/tag/v2.0.0 ，如果还闪退，直接在这里留言，并附上 设置 › 关于 里「复制诊断信息」的内容。"},
{"n":263,"action":"close-resolved","close_reason":"RESOLVED","mark_answer":false,"maps_to":"","reply":"两个需求 2.0 都有了。备注：打开网站详情，点名字旁边的铅笔「设置别名」，概览和排行里都会显示这个名字。不想看到的系统应用：在应用上右键选「忽略这个应用」，或者加到 设置 › 行为 ›「忽略应用」里，之后就不再记录它；「统计里不算已忽略的应用」默认开着，旧记录也不会出现在概览、排行和分类的未分类列表里，还可以用「清空已忽略应用的记录」把旧数据删掉。下载：https://github.com/woijfwefw/Tai/releases/tag/v2.0.0 ，有问题直接在这里留言。"},
{"n":280,"action":"close-outdated","close_reason":"OUTDATED","mark_answer":false,"maps_to":"","reply":"这是 1.x 时期的公告。2.0 统计网站同样要装浏览器扩展，现在入口在 设置 › 网站统计：打开「启用网站浏览统计」，旁边就有 Chrome / Edge 和 Firefox 扩展的链接；服务没启动时也会提示原因。2.0 下载：https://github.com/woijfwefw/Tai/releases/tag/v2.0.0 。这条公告先关闭，有问题直接在这里留言。"},
{"n":304,"action":"answer-and-close","close_reason":"RESOLVED","mark_answer":true,"maps_to":"NEW","reply":"是的，在 2.0 里关掉 设置 › 行为 ›「离开时停止计时」后，没人操作也会继续计前台程序的时间（锁屏和睡眠时还是会停止）。你说的「软件开着但没在跑也会一直计」目前确实分不出来：Tai 只知道哪个程序在前台，不知道它是不是在干活。按程序是否真的在工作来计时，这个需求我们记下了，暂时还没排进计划。眼下可以在不跑测试的时候，右键托盘图标点「暂停记录」，开始跑之前再点「继续记录」。这条先关闭，有问题直接在这里留言。"},
{"n":325,"action":"keep-open","close_reason":null,"mark_answer":false,"maps_to":"NEW","reply":"谢谢建议。2.0 现在网址只有 设置 › 行为 ›「忽略网址」（支持正则），还没有「只统计这些网址」的白名单模式，我们先记下来，这条先留着。你说的「把网站当作单独的应用来统计」，可以关注 #400：我们准备让网站也能直接归进应用分类，和应用一起汇总。"},
{"n":355,"action":"not-planned-close","close_reason":"OUTDATED","mark_answer":false,"maps_to":"#350（不做）","reply":"谢谢需求！2.0 的统计内核用 Rust 写成，但识别当前窗口的部分要给每个系统单独实现；Linux 上 X11、Wayland 和各个桌面的做法都不一样，工作量很大，目前我们先专注做好 Windows 版，暂不计划出 Linux 版（同 #350），这条先关闭。有问题直接在这里留言。"},
{"n":364,"action":"not-planned-close","close_reason":"OUTDATED","mark_answer":false,"maps_to":"#298 / #362（悬浮计时不做）；托盘提示显示今日时长是 NEW","reply":"谢谢建议！Tai 想一直安静地待在托盘里，桌面或任务栏上的实时悬浮显示和这个方向不太一致，暂时不打算做（和 #298、#362 的考虑一样），这条先关闭。想看今天用了多久，单击托盘图标打开主界面就能看到；有问题直接在这里留言。"},
{"n":379,"action":"not-planned-close","close_reason":"OUTDATED","mark_answer":false,"maps_to":"#308（同名进程不区分，不做）","reply":"Tai 只看前台是哪个程序，出于隐私不读窗口标题，所以同一个模拟器程序开两个窗口，会记成同一个应用。按窗口拆开需要读取窗口内容，和 Tai 的隐私原则冲突，暂时不打算做，这条先关闭。如果两个模拟器是不同的程序，2.0 会分开统计，可以在详情页点铅笔给它们分别设别名。有问题直接在这里留言。"},
{"n":401,"action":"verify-then-close","close_reason":null,"mark_answer":false,"maps_to":"NEW（和 #335 一起做）","reply":"谢谢反馈。2.0 已经整个重写：后台统计改成 Rust，界面由系统的 WebView2 组件显示，和 1.x 的旧框架不一样了。请升级到 https://github.com/woijfwefw/Tai/releases/tag/v2.0.0 ，把窗口关到托盘一段时间后，看看任务管理器里 Tai（连同它下面的 WebView2 进程）一共用了多少内存，直接在这里留言告诉我们。窗口隐藏时能不能再省一些内存，我们也在看。"},
{"n":415,"action":"close-resolved","close_reason":"RESOLVED","mark_answer":false,"maps_to":"","reply":"谢谢一直关心 Tai！Tai 2.0 已经发布，用 Rust + Tauri 整个重写：新界面、分类页，还能自动导入 1.x 的数据。下载：https://github.com/woijfwefw/Tai/releases/tag/v2.0.0 。用的时候遇到问题或者有建议，直接在这里留言，或者到 Issues 提。"},
{"n":427,"action":"delete-or-lock","close_reason":"OUTDATED","mark_answer":false,"maps_to":"","reply":"谢谢分享。提醒大家：第三方分支不是本项目维护的，我们没法确认它的安装包是否安全，下载前请自己判断。官方的 Tai 2.0 已经发布：https://github.com/woijfwefw/Tai/releases/tag/v2.0.0 ，统计线程出错后也会自动重启，并把原因写进日志。这条先关闭并锁定，Tai 本身的问题欢迎到 Issues 反馈。（建议发完回复后关闭并锁定，不用删除；不要推荐外部下载）"}
]
```

JSON 说明：

- 「不计划做」的 17 条，close_reason 填的是 OUTDATED，因为 Discussions 没有「不做」这个理由。这是按梳理里的说明统一套用的，关闭前请你确认。
- #427 的 close_reason 也填了 OUTDATED，这是我选的：先以 OUTDATED 关闭，再锁定。
- 「做完再关」「先保留」「先验证」这几类，close_reason 为 null。