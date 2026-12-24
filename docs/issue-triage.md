# Tai 未关闭 issue 梳理（对照 2.0 / Rust + Tauri）

> 更新（2026-12）：窗口标题已决定读取，用来区分同一个应用里的文档、小程序和模拟器窗口。下面写着“不读窗口标题”的地方是当时的结论，已经作废。
>
> 更新（2026-12）：任务栏计时和桌面统计已决定做，放在 设置 › 实时显示，默认关闭。#298（网站计时悬浮窗）和 #362（倒计时）仍然不做：任务栏计时只管应用，没有倒计时。

> 梳理日期：2026-12-21。范围：`woijfwefw/Tai` 当时所有未关闭的 issue，共 152 个。对照代码：`rust/` 目录（commit 8c951b8）。
> 本文只做分析：没有改代码，没有在 GitHub 上评论、关 issue 或打标签。
> 标了“待验证”的条目是按代码推断应该已经解决，但还没在真机或对应环境里试过。

## 一、结论速览

| 分类 | 数量 | 说明 |
|---|---|---|
| 仍存在 | 41 | 2.0 里 bug 还能复现，或者功能还没有 |
| 已解决 | 45 | 2.0 已经修好或重写掉了（其中一部分待验证） |
| 不适用 | 43 | WPF 或 .NET 特有的崩溃、1.x 的崩溃日志、和 Tai 定位不符的建议、信息不够的 issue |
| 建议做 | 23 | 值得排进计划的新功能或优化 |

**最需要先处理的 3 个问题**（第 1 个是 2.0 相对 1.x 的退步，另外两个会让数据明显不对）：

1. **网站计时不跟随离开、锁屏和暂停**（[#326](https://github.com/woijfwefw/Tai/issues/326)）。
   - 1.x 在睡眠时会给浏览器扩展发 `sleep`，唤醒时发 `wake`（`Core/Servicers/Instances/Main.cs:254/266`）。
   - 2.0 的 `WebServer::broadcast` 一直没有被调用过（`rust/crates/tai-core/src/webserver.rs:62`），只有测试里用到。
   - 结果是：用户离开、锁屏或者睡眠时，扩展仍然认为浏览器有焦点，继续累计时间。网页时长因此会比浏览器的应用时长还长。
   - 另外，用户在 Tai 里点了“暂停记录”，`handle_text` 也不检查暂停状态，网站数据照样写进库（`webserver.rs:136` 起）。
2. **1.x 遗留的异常按天数据在读取时没有限幅**（[#375](https://github.com/woijfwefw/Tai/issues/375)，2 月里“设置”统计出 10000 小时）。
   - 写入时每个应用每天最多 86400 秒（`store.rs:219`），但读取时 `app_usage`、`daily`、`category_totals` 都是直接 `SUM(Time)`（`store.rs:236/356/450`）。
   - 1.x 写坏的数据导入以后会原样显示出来。
   - 按小时的数据已经做了“每个应用每小时最多 3600 秒”的读取限幅（`merged_hours`，`store.rs:61-66`），按天的数据还没有。
3. **“关联”会让一个小时的总和超过 60 分钟**（[#323](https://github.com/woijfwefw/Tai/issues/323)、[#407](https://github.com/woijfwefw/Tai/issues/407)）。
   - 关联组里的应用都会被记上同样的时长（`tracker.rs:289-300`），而限幅只针对单个应用。
   - 所以按小时、按天的总和会超过真实时间，柱状图、“今日总时长”都会偏高。
   - 需要先决定关联时长要不要算进总时长。

---

## 二、总表

分类说明：**仍存在**＝2.0 里还有这个问题或者还缺这个功能；**已解决**＝2.0 已经修好或者重写掉了；**不适用**＝WPF 或 .NET 特有的问题、1.x 的崩溃日志、不符合定位的建议、信息不够；**建议做**＝建议排进计划。括号里的 P0–P3 是建议的优先级，见第四节。

| # | 标题 | 分类 | 理由 |
|---|---|---|---|
| [#21](https://github.com/woijfwefw/Tai/issues/21) | 页面渲染有问题 | 不适用 | WPF 被 Nahimic 注入导致的渲染问题；2.0 用 WebView2 渲染，不受影响 |
| [#29](https://github.com/woijfwefw/Tai/issues/29) | readme中可加入使用scoop安装 | 建议做 | Scoop 安装；2.0 发布稳定后写一个 manifest 就行，工作量小（P2） |
| [#47](https://github.com/woijfwefw/Tai/issues/47) | Feature Request: 关于加入编程语言时间汇总功能的建议 | 仍存在 | 按编程语言统计时长；需要 IDE 插件或本地 API，2.0 没有。建议跟 #88 一起考虑（P3） |
| [#82](https://github.com/woijfwefw/Tai/issues/82) | [Feature Request] 发布安装程序 | 已解决 | 2.0 发布了 NSIS 安装包（tauri.conf.json bundle.targets=nsis）；崩溃后自动重启仍然没有 |
| [#88](https://github.com/woijfwefw/Tai/issues/88) | [Feature Request] 能否开放软件 API，以此支持更多软件 | 仍存在 | 开放本地 API；2.0 只有给浏览器扩展用的 8908 WebSocket（webserver.rs），没有通用的上报接口（P3） |
| [#92](https://github.com/woijfwefw/Tai/issues/92) | 破界我不是很理解 | 已解决 | 柱条超出卡片是 WPF 图表的问题，图表已经重写（ScreenTimeBars.vue） |
| [#93](https://github.com/woijfwefw/Tai/issues/93) | 软件动画感觉有点别扭 | 不适用 | WPF 侧栏动画，界面已经重写 |
| [#95](https://github.com/woijfwefw/Tai/issues/95) | 打开设置页面但选框没有过去 | 不适用 | WPF 设置页导航高亮问题，界面已经重写 |
| [#96](https://github.com/woijfwefw/Tai/issues/96) | 新功能：导出为 Excel | 已解决 | 2.0 能导出 CSV（UTF-8 BOM，Excel 能直接打开，export.rs）；没有 xlsx，也不能按分类筛选 |
| [#98](https://github.com/woijfwefw/Tai/issues/98) | win7系统开机自启动托盘有时不会显示。 | 不适用 | Win7 托盘问题；2.0 依赖 WebView2，已经不支持 Win7。Win10 上的“有进程没托盘”见 #167 |
| [#99](https://github.com/woijfwefw/Tai/issues/99) | 无法统计 Steam 游戏时长，而是算在了其他软件上 | 仍存在 | 全屏游戏记到别的进程上；2.0 每秒轮询前台窗口，应该比 WinEvent 钩子可靠，但没在独占全屏游戏上实测。另外手柄输入不算键鼠操作，静音超过 5 分钟或者有声音超过 2 小时会被判成离开（session.rs AWAY_AFTER_MS / AUDIO_AWAY_AFTER） |
| [#109](https://github.com/woijfwefw/Tai/issues/109) | 打包 Appx 并上传微软商店 | 建议做 | 上架微软商店；2.0 有安装包以后可以做（P3） |
| [#110](https://github.com/woijfwefw/Tai/issues/110) | 无法自启动 | 已解决 | 自启改用 tauri-plugin-autostart，写当前用户的启动项，带 --selfStart 参数；插拔电源闪退是 1.x 的崩溃。待真机验证 |
| [#111](https://github.com/woijfwefw/Tai/issues/111) | 程序崩溃 | 已解决 | 相对路径导致找不到文件；2.0 所有路径都基于 current_exe()（lib.rs root_dir） |
| [#115](https://github.com/woijfwefw/Tai/issues/115) | 图标和字体 | 仍存在 | 字体和界面缩放；2.0 没有缩放或字号设置（P3） |
| [#120](https://github.com/woijfwefw/Tai/issues/120) | .net版本会影响程序正常运行？ | 不适用 | .NET 运行时问题，2.0 不依赖 .NET |
| [#122](https://github.com/woijfwefw/Tai/issues/122) | 佬，增加一下随系统更改深色浅色模式呗 | 已解决 | 跟随系统深浅色：Theme=2（config.rs，设置 › 外观） |
| [#125](https://github.com/woijfwefw/Tai/issues/125) | 是否能增加功能：根据程序名（支持通配符）自动进行分类。 | 建议做 | 按进程名（通配符或正则）自动分类；2.0 只有按目录匹配（tracker.rs match_category）。P1，和 #337 一起做 |
| [#126](https://github.com/woijfwefw/Tai/issues/126) | 统计图显示问题 | 已解决 | 统计图文字溢出窗口，图表已经重写 |
| [#131](https://github.com/woijfwefw/Tai/issues/131) | 希望增加两个快速切换日期的按钮 | 已解决 | PeriodNav 有 ‹ › 和“今天”按钮 |
| [#143](https://github.com/woijfwefw/Tai/issues/143) | 分类中添加应用后左上角按键返回后不更新数量 | 不适用 | WPF 分类页数量不刷新，分类页已经重写 |
| [#144](https://github.com/woijfwefw/Tai/issues/144) | 建议分类详情界面支持通过点击xx分类文字返回上级菜单 | 不适用 | WPF 面包屑交互，界面已经重写 |
| [#145](https://github.com/woijfwefw/Tai/issues/145) | 展示打开过的Chrome和office文档 | 仍存在 | 显示打开过的文档；2.0 不记录窗口标题，涉及隐私，不建议做 |
| [#149](https://github.com/woijfwefw/Tai/issues/149) | 分类能否增加网站功能 | 建议做 | 网站也能放进应用分类；应用分类和网站分类仍然是两张表（CategoryModels / WebSiteCategoryModels）。P2，和 #400 合并 |
| [#151](https://github.com/woijfwefw/Tai/issues/151) | 类似wakatime的对代码时间的统计功能 | 仍存在 | 类似 WakaTime 的代码时长统计，同 #47（P3） |
| [#153](https://github.com/woijfwefw/Tai/issues/153) | 详细界面=无法用鼠标点击选择进行分类 | 不适用 | WPF 右键二级菜单一移就消失，菜单已经重写 |
| [#155](https://github.com/woijfwefw/Tai/issues/155) | 可以参考manictime网页端 | 不适用 | 参考 ManicTime 的建议，没有具体问题 |
| [#156](https://github.com/woijfwefw/Tai/issues/156) | 应用、网页可以合并统计 | 建议做 | 应用和网站合并显示（网站折叠在浏览器下面）；同 #400（P2） |
| [#157](https://github.com/woijfwefw/Tai/issues/157) | tai时间管理移动  导入其他时间管理软件数据 | 仍存在 | 导入 ManicTime 或 RescueTime 的数据；面向的用户少（P3） |
| [#158](https://github.com/woijfwefw/Tai/issues/158) | 怎么网站还要分类啊？网站不能用软件应用分类吗？ | 建议做 | 网站分类和应用分类统一，同 #400（P2） |
| [#160](https://github.com/woijfwefw/Tai/issues/160) | 右键设置分类时添加“新建分类”选项 | 仍存在 | 选分类时直接新建分类；CatPicker.vue 只能选已有的分类，“新建分类”在分类详情的菜单里（P3，小改） |
| [#166](https://github.com/woijfwefw/Tai/issues/166) | 未知原因崩溃 | 不适用 | 1.x 崩溃日志（附件），2.0 是重写的代码 |
| [#167](https://github.com/woijfwefw/Tai/issues/167) | 设置了开机自启动，但有时会无法正常自启动。 | 已解决 | 自启后有进程没界面；2.0 用了 single-instance，再次启动会把窗口叫出来，托盘左键也能打开（lib.rs）。待真机验证 |
| [#169](https://github.com/woijfwefw/Tai/issues/169) | 自定义每天的起始时间 | 建议做 | 自定义一天从几点开始；2.0 按自然日切分（timeutil.rs split_days），所有查询都按日期取。P2，工作量大 |
| [#172](https://github.com/woijfwefw/Tai/issues/172) | 点击任务栏图标打不开 | 已解决 | 点任务栏固定的图标打不开；2.0 第二次启动走 single-instance 回调 show_main_window |
| [#173](https://github.com/woijfwefw/Tai/issues/173) | tai崩溃了，怎么办 | 不适用 | .NET 程序集缺失，2.0 不依赖 .NET |
| [#174](https://github.com/woijfwefw/Tai/issues/174) | 程序打不开，小图标一直显示加载中请稍后... | 不适用 | 1.x 没解压导致加载卡住 |
| [#178](https://github.com/woijfwefw/Tai/issues/178) | 开机启动是打开的，任务管理器里tai是运行的，但在右下角看不到图标，结束进程，重新双击打开出错 | 已解决 | 同 #167 |
| [#182](https://github.com/woijfwefw/Tai/issues/182) | 点击固定在任务栏的图标无法打开 | 已解决 | 同 #172；开机自启时始终只在托盘中运行，「启动时显示主界面」只影响自己打开 Tai 的时候 |
| [#183](https://github.com/woijfwefw/Tai/issues/183) | tai数据导出没manictime方便 | 仍存在 | 复制数据给大模型分析；只有 CSV 导出，没有复制到剪贴板（P3） |
| [#185](https://github.com/woijfwefw/Tai/issues/185) | 周、月、年时间统计的自动计算 | 仍存在 | 周/月/年平均；详情页有“用的那天平均”（facts.ts），概览和分类页没有周期平均（P3） |
| [#188](https://github.com/woijfwefw/Tai/issues/188) | 统计窗口空闲时长需求 | 不适用 | 统计应用在后台空闲的时长，超出 Tai 只统计前台使用的定位 |
| [#193](https://github.com/woijfwefw/Tai/issues/193) | 概况里面点击本周显示的仍然是今日的 | 不适用 | 1.x 概览点“本周”还是显示今天，概览已经重写 |
| [#194](https://github.com/woijfwefw/Tai/issues/194) | 批量分类 | 已解决 | 批量分类：应用页可以多选再“改分类”（CatalogList.vue） |
| [#195](https://github.com/woijfwefw/Tai/issues/195) | tai+可参考硬盘类工具 | 不适用 | 硬盘读写统计，超出 Tai 的定位 |
| [#196](https://github.com/woijfwefw/Tai/issues/196) | tai+参考流量统计glasswire | 不适用 | 流量统计，超出 Tai 的定位 |
| [#197](https://github.com/woijfwefw/Tai/issues/197) | tai+参考键盘鼠标点击统计WhatPulse | 不适用 | 键鼠点击统计，超出 Tai 的定位 |
| [#198](https://github.com/woijfwefw/Tai/issues/198) | 参考键盘鼠标点击统计 | 不适用 | 同 #197 |
| [#199](https://github.com/woijfwefw/Tai/issues/199) | 目前有活动类型，没有生产力分类 | 仍存在 | 生产力评分和目标；没有这个功能，可以放在提醒或目标功能里一起考虑（P3） |
| [#202](https://github.com/woijfwefw/Tai/issues/202) | [Feature Request]将统计统计应用时间的模块独立出来，作为一个服务端 | 已解决 | 统计模块独立：tai-core 是不依赖界面的独立 crate；但没有对外的服务接口 |
| [#204](https://github.com/woijfwefw/Tai/issues/204) | [Feature Request] 取消对某一软件的分类 | 已解决 | 取消分类：分类成员表可以“移出”回到未分类，分类选择器里也有“未分类” |
| [#205](https://github.com/woijfwefw/Tai/issues/205) | 是否可以增加一些国内浏览器的支持 | 已解决 | Firefox 扩展已经有了（WebExtensions/Firefox）；QQ、360 极速 X 是 Chromium 内核，能装 Chrome 扩展，但没验证过 |
| [#206](https://github.com/woijfwefw/Tai/issues/206) | 用一段时间后，状态栏的图标会变模糊 | 不适用 | WinForms 托盘图标在 DPI 变化后变模糊；2.0 用 Tauri 托盘，待验证 |
| [#213](https://github.com/woijfwefw/Tai/issues/213) | Please release in english language. | 建议做 | 英文界面；前端没有 i18n，文案都写死在代码里。P2 |
| [#220](https://github.com/woijfwefw/Tai/issues/220) | 自定义站点名称，多个应用合并记录 | 仍存在 | IP 或 localhost 的站点名显示成“0 127”；2.0 的 url.rs site_name 还是取前两段。可以设别名（已解决一半），小修（P1） |
| [#221](https://github.com/woijfwefw/Tai/issues/221) | 定期备份功能=数据同步到阿里云盘 | 建议做 | 定期备份；2.0 没有自动备份。P1：定期备份到用户指定的目录（可以放在云盘里同步） |
| [#223](https://github.com/woijfwefw/Tai/issues/223) | [程序崩溃异常] ---> System.Data.SQLite.SQLiteException: database is locked | 已解决 | database is locked；2.0 只用一个连接加互斥锁，busy_timeout 10s（db.rs） |
| [#226](https://github.com/woijfwefw/Tai/issues/226) | 1.5.1版本更新后默认视图和汇总视图的最耗时分类不在底部,并依次往上递减 | 不适用 | 1.x 分类堆叠的排序，图表已经重写 |
| [#227](https://github.com/woijfwefw/Tai/issues/227) | 能导入其他时间统计记录软件的数据吗 | 仍存在 | 同 #157 |
| [#229](https://github.com/woijfwefw/Tai/issues/229) | 希望支持下火狐浏览器 | 已解决 | Firefox 扩展已经提供 |
| [#231](https://github.com/woijfwefw/Tai/issues/231) | ActivityWatch、procrastitracker、WhatPulse可参考或者尝试 | 不适用 | 推荐其他软件，没有具体问题 |
| [#232](https://github.com/woijfwefw/Tai/issues/232) | 影响更改显示模式 | 不适用 | 只有一张截图，像是 1.x 影响了显示模式切换，信息不够 |
| [#233](https://github.com/woijfwefw/Tai/issues/233) | 能不能在分类界面单独显示未分类 | 已解决 | 单独显示未分类：分类页有“未分类”卡片（CatUncCard.vue），应用页可以按未分类筛选 |
| [#234](https://github.com/woijfwefw/Tai/issues/234) | 最近有需求想统计某个时间到某个时间的数据，不知道可行么？ | 仍存在 | 只统计每天某个时段（比如上班时间）；没有这个功能（P3） |
| [#235](https://github.com/woijfwefw/Tai/issues/235) | 不能统计全屏状态下yuzu的使用时长 | 仍存在 | 全屏 yuzu 统计不到，同 #99，需要实测 |
| [#243](https://github.com/woijfwefw/Tai/issues/243) | 能否添加时间线视图 | 仍存在 | 时间线视图；概览的“什么时候用的”泳道（AppLanes.vue）只精确到小时。数据库只存了小时汇总，真正的时间线要新加一张会话表（P3） |
| [#244](https://github.com/woijfwefw/Tai/issues/244) | 发现电脑休眠后软件进程没了 | 已解决 | 休眠后进程消失是 1.x 崩溃；2.0 用 tick 间隔判断休眠（session.rs SUSPEND_GAP_SECS）。但 2.0 也没有 panic 记录，见日志章节 |
| [#246](https://github.com/woijfwefw/Tai/issues/246) | 不支持火狐浏览器 | 已解决 | Firefox 扩展已经提供 |
| [#251](https://github.com/woijfwefw/Tai/issues/251) | 支持火狐浏览器的总时间，但不支持火狐下的网站时间 | 已解决 | Firefox 网站统计已经支持 |
| [#258](https://github.com/woijfwefw/Tai/issues/258) | 希望能改进一下对音乐软件的统计，后台播放也能算运行 | 仍存在 | 后台播放音乐算时长；2.0 只把声音当作“没离开”的依据，不按进程统计后台时间（P3） |
| [#259](https://github.com/woijfwefw/Tai/issues/259) | manictime的持续时间=时间碎片化的统计计算 | 仍存在 | 统计连续使用时长、碎片化程度；没有（P3） |
| [#260](https://github.com/woijfwefw/Tai/issues/260) | 未分类的程序、网页，在右键菜单中无法选项分类 | 不适用 | 同 #153，WPF 菜单 |
| [#264](https://github.com/woijfwefw/Tai/issues/264) | 能不能加入一个音乐播放时长统计 | 仍存在 | 同 #258 |
| [#265](https://github.com/woijfwefw/Tai/issues/265) | 希望添加一个时间轴功能以及时间使用过长提醒 | 建议做 | 时间轴见 #243；超时提醒见 #416（P1） |
| [#266](https://github.com/woijfwefw/Tai/issues/266) | 一打开月或者年的详细统计就会崩溃 | 不适用 | 1.x 打开月/年详情崩溃，详情页已经重写 |
| [#267](https://github.com/woijfwefw/Tai/issues/267) | 希望能加一个总时间的统计（可以跨年），这个貌似最多只能统计按年 | 已解决 | 跨年总时长：应用详情页“一共”统计的是全部历史（facts.ts） |
| [#276](https://github.com/woijfwefw/Tai/issues/276) | 希望支持 某个标签下所有软件 的 某天使用时常 超过设定值时 的提醒功能 | 建议做 | 分类每日超时提醒；没有通知功能。P1，见 #416 |
| [#288](https://github.com/woijfwefw/Tai/issues/288) | 提供64位版 ？ | 已解决 | 2.0 是 x64 构建 |
| [#293](https://github.com/woijfwefw/Tai/issues/293) | [Bug] 目录匹配按钮 UI问题 | 不适用 | WPF 开关样式问题，分类编辑器已经重写 |
| [#294](https://github.com/woijfwefw/Tai/issues/294) | 几个小建议 | 建议做 | 自动更新（没有 updater 插件，P1）、扩展商店链接（设置页只写了“需要安装浏览器扩展”，没有链接，P1 小改）、云备份（见 #221） |
| [#295](https://github.com/woijfwefw/Tai/issues/295) | 希望可以上架微软商店，付费也可 | 建议做 | 同 #109 |
| [#296](https://github.com/woijfwefw/Tai/issues/296) | 自定义字体 | 仍存在 | 字体固定为 Segoe UI Variable / 微软雅黑（style.css --font），没有自定义字体（P3） |
| [#298](https://github.com/woijfwefw/Tai/issues/298) | [Feature]加入网站置顶计时悬浮窗 | 仍存在 | 网站计时悬浮窗；P3，提醒部分并到 #416 |
| [#301](https://github.com/woijfwefw/Tai/issues/301) | 请求添加多设备云同步 | 仍存在 | 多设备云同步；工作量大（P3）。可以先做“自动备份到云盘目录”加“合并导入” |
| [#305](https://github.com/woijfwefw/Tai/issues/305) | 建议加一个主题色跟随系统的功能 | 已解决 | 同 #122 |
| [#307](https://github.com/woijfwefw/Tai/issues/307) | 能否去除Admin运行权限要求 | 已解决 | 自启不需要管理员：安装模式是 currentUser，自启写当前用户的启动项。待用标准用户实测 |
| [#308](https://github.com/woijfwefw/Tai/issues/308) | 似乎把edge浏览器和edge dev浏览器认为是一个了，以及“目录匹配”这一功能是什么作用？ | 仍存在 | Edge 和 Edge Dev 合并成一个；2.0 仍然按进程名识别应用（store.rs app_by_name），P2 |
| [#309](https://github.com/woijfwefw/Tai/issues/309) | 1个小时统计出来了90分钟…… | 已解决 | 睡眠后 1 小时统计出 90 分钟；2.0 每个应用每小时最多 3600 秒，并且能识别休眠间隔。但“关联”会让一个小时的总和超过 60 分钟，见 #323 |
| [#310](https://github.com/woijfwefw/Tai/issues/310) | 我现在每天看视频课程学习，以及用chrome网页做题，但是tai经常无法准确统计到我用的时间 | 已解决 | 看视频统计偏少；2.0 播放声音时最长 2 小时不判离开，可以关掉“离开时停止计时”。待用户反馈 |
| [#311](https://github.com/woijfwefw/Tai/issues/311) | Please support the package distributor | 建议做 | winget/choco；发布稳定后提交 winget manifest，工作量小（P2） |
| [#315](https://github.com/woijfwefw/Tai/issues/315) | 马上要换电脑了，Tai的数据是存储在本地的，请问一下有没有办法迁移数据呢？ | 已解决 | 换电脑迁移：复制整个目录仍然可以，2.0 还有“从 1.x 导入”；合并两台机器的数据见 #393 |
| [#316](https://github.com/woijfwefw/Tai/issues/316) | 第一次启动崩溃 | 不适用 | WPF AutomationPeer 崩溃 |
| [#317](https://github.com/woijfwefw/Tai/issues/317) | 无法将Tai本身分类 | 不适用 | Tai 自己在默认忽略列表里（filter.rs DEFAULT_IGNORE_PROCESS），不会被记录，也就不用分类 |
| [#319](https://github.com/woijfwefw/Tai/issues/319) | 是否支持NVIDIA显示模式自动切换？ | 仍存在 | NVIDIA 显示模式切换被 tai.exe 阻止；WebView2 也会占用 GPU，2.0 可能还有这个问题，待验证 |
| [#320](https://github.com/woijfwefw/Tai/issues/320) | 有没有办法导入https://www.rescuetime.com/的数据 | 仍存在 | 同 #157 |
| [#321](https://github.com/woijfwefw/Tai/issues/321) | 什么时候会出App | 不适用 | 手机 App，超出范围 |
| [#322](https://github.com/woijfwefw/Tai/issues/322) | 能否导入rescuetime文件=损失2.5年的时间数据记录 | 仍存在 | 同 #157 |
| [#323](https://github.com/woijfwefw/Tai/issues/323) | 统计界面显示柱状图问题，超出高度，并且按小时统计，超过1小时的情况。 | 仍存在 | 柱子超出高度已经修了。但“关联”给同组的应用记同样的时长，按小时求和就会超过 60 分钟（tracker.rs write；store.rs merged_hours 只按单个应用限幅），P1 |
| [#326](https://github.com/woijfwefw/Tai/issues/326) | 浏览器与网站统计时间有误 | 仍存在 | 网站时长比浏览器还长；2.0 从不向扩展发 sleep/wake（webserver.rs broadcast 没有调用方），离开、锁屏、暂停时扩展还在计时，暂停时 handle_text 也照样写入。P0 |
| [#327](https://github.com/woijfwefw/Tai/issues/327) | 从3月份开始，统计网页使用时间一直为0 | 仍存在 | 网站时长一直是 0；可能是扩展或端口问题。2.0 有服务状态提示，但连上/断开没有日志，没法排查，见日志章节 |
| [#328](https://github.com/woijfwefw/Tai/issues/328) | 最近似乎发现有时候莫名其妙老是红色的原因了=可能是因为火绒自动拦截了 | 不适用 | 火绒拦截，是用户环境的问题；以后做代码签名能缓解 |
| [#329](https://github.com/woijfwefw/Tai/issues/329) | tai崩溃，可能是我系统的原因 | 不适用 | 1.x 崩溃日志（附件） |
| [#331](https://github.com/woijfwefw/Tai/issues/331) | There occurred a problem with the application Tai. | 不适用 | 1.x 崩溃日志（附件） |
| [#332](https://github.com/woijfwefw/Tai/issues/332) | 启动时出现崩溃，提交日志。 | 不适用 | 1.x 崩溃日志（附件） |
| [#334](https://github.com/woijfwefw/Tai/issues/334) | 运行时出现崩溃提交日志 | 不适用 | 1.x 旧版本崩溃日志 |
| [#335](https://github.com/woijfwefw/Tai/issues/335) | tai一直在后台读取数据 | 已解决 | 后台持续读盘；2.0 每秒只调几个 Win32 接口，每分钟写一次库，每个进程每天才刷新一次图标。待实测 I/O |
| [#337](https://github.com/woijfwefw/Tai/issues/337) | 正则分类网站 | 建议做 | 按正则给网站分类（比如 *.github.com），P1，和 #125 一起做“规则分类” |
| [#342](https://github.com/woijfwefw/Tai/issues/342) | 导入数据到另一台电脑 | 建议做 | 把导出的数据导入另一台机器；2.0 只能导入 1.x 的库，而且是整体替换（legacy.rs import_data），没有合并导入。P2 |
| [#343](https://github.com/woijfwefw/Tai/issues/343) | 部分网页无法显示图标 | 已解决 | favicon 损坏：0 字节时会用同站点其他月份的图标（lib.rs newest_sibling），加载失败时退回显示首字母（charts.ts） |
| [#345](https://github.com/woijfwefw/Tai/issues/345) | 右键菜单反应太慢，要等好久 | 已解决 | 托盘右键慢；2.0 用的是系统原生菜单 |
| [#347](https://github.com/woijfwefw/Tai/issues/347) | 唤起的方式比较麻烦 | 已解决 | 重复启动多开；有 single-instance |
| [#348](https://github.com/woijfwefw/Tai/issues/348) | 可以设置时间不进行统计，或者统计的数据做特殊展示吗？ | 仍存在 | 某个时段不统计或者特殊显示；没有，可以和 #234 一起做（P3） |
| [#350](https://github.com/woijfwefw/Tai/issues/350) | 请求添加Linux版本 | 仍存在 | Linux 版；tai-core 在非 Windows 平台只有空实现（tracker.rs cfg(not(windows))），P3 |
| [#352](https://github.com/woijfwefw/Tai/issues/352) | 一些改进建议 | 仍存在 | 1 忽略的应用在概览统计里仍然显示（store.rs app_usage 不过滤），仍存在；2 已解决；3 已解决（别名留空恢复默认名）；4 别名上限从 10 字提到 15 字；5 托盘单击已解决；6 合并导入见 #342 |
| [#353](https://github.com/woijfwefw/Tai/issues/353) | tai 后台运行托盘无显示 | 已解决 | 下载 favicon 时路径非法；2.0 会清理文件名（webserver.rs download_favicon），托盘由 Tauri 管理 |
| [#357](https://github.com/woijfwefw/Tai/issues/357) | 使用时长数据不准确啊！ | 仍存在 | 游戏时长偏少，同 #99（手柄输入、独占全屏），需要实测 |
| [#358](https://github.com/woijfwefw/Tai/issues/358) | 建议可以显示每个窗口的激活时长，而不是只是窗口智能算出的使用时长，因为不大准。 | 已解决 | 要看“激活时长”：关掉设置里的“离开时停止计时”，统计的就是全部前台时间 |
| [#362](https://github.com/woijfwefw/Tai/issues/362) | 希望增加倒计时功能 | 仍存在 | 倒计时悬浮窗；P3 |
| [#365](https://github.com/woijfwefw/Tai/issues/365) | 统计页面的统计条有时会超出整个柱状图 | 已解决 | 统计条超出柱状图，图表已经重写 |
| [#367](https://github.com/woijfwefw/Tai/issues/367) | 崩溃日志 | 不适用 | 1.x 崩溃日志（附件） |
| [#372](https://github.com/woijfwefw/Tai/issues/372) | [Bug] 右键菜单二级菜单关闭过快导致无法选择 | 不适用 | 同 #153 |
| [#373](https://github.com/woijfwefw/Tai/issues/373) | 任务管理器里面经常显示无响应。 | 不适用 | WPF 界面无响应 |
| [#375](https://github.com/woijfwefw/Tai/issues/375) | Windows10内置软件设置的时长统计错误 | 仍存在 | 1 “设置”一个月 10000 小时：1.x 写坏的 DailyLog 行导入后还在，2.0 读取按天汇总时不限幅（store.rs app_usage/daily 直接 SUM）；2 已忽略的应用还出现在排行里，同 #352。P0（读取时限幅） |
| [#378](https://github.com/woijfwefw/Tai/issues/378) | 警告，不建议将 Tai 更新到 Tai 1.5.0.6 ！ | 已解决 | 1.5.0.6 迁移卡死；2.0 的迁移只做 CREATE/ALTER IF NOT EXISTS 加建索引。大库第一次建索引可能要几秒，期间没有界面也没有日志，建议记录耗时 |
| [#380](https://github.com/woijfwefw/Tai/issues/380) | 使用git 私有仓库进行数据备份（只提供方法，不推荐这样做） | 建议做 | 用 git 备份数据（用户分享的方法）；内置自动备份见 #221 |
| [#381](https://github.com/woijfwefw/Tai/issues/381) | 是只能统计最上层应用使用时长吗？我还想着能够统计其他最小化或者窗口化的软件 | 仍存在 | 统计最小化或后台的软件；Tai 只统计前台，不计划做 |
| [#382](https://github.com/woijfwefw/Tai/issues/382) | 您好，这是程序崩溃日志 | 不适用 | 1.x 崩溃日志 |
| [#383](https://github.com/woijfwefw/Tai/issues/383) | 希望能添加"删除已忽略应用时长统计"的按钮 | 建议做 | 一键删除已忽略应用的数据；2.0 只能一个一个清空（clear_app）。P2，小功能 |
| [#385](https://github.com/woijfwefw/Tai/issues/385) | 启动电脑时，Tai自启动崩溃。 | 不适用 | 1.x 睡眠时 AppTimerServicer.Stop 空引用崩溃，2.0 是重写的代码 |
| [#386](https://github.com/woijfwefw/Tai/issues/386) | [Feature]记录VR应用的使用时间 | 仍存在 | VR 应用不在前台也要统计；可以考虑按进程白名单统计后台时间，P3。有人愿意提 PR |
| [#388](https://github.com/woijfwefw/Tai/issues/388) | 拓展无法连接服务器 | 已解决 | 扩展连不上服务器；2.0 设置页有服务状态（运行中/端口被占用）。网站统计默认是关的，要引导用户打开 |
| [#389](https://github.com/woijfwefw/Tai/issues/389) | 楼主，能加个隐藏右下角图标功能吗，按设置的快捷键可显示主窗口，谢谢 | 仍存在 | 隐藏托盘图标并用快捷键唤起；没有全局快捷键，P3 |
| [#391](https://github.com/woijfwefw/Tai/issues/391) | 无法启动并运行 | 不适用 | 1.x 无法启动，没有信息 |
| [#392](https://github.com/woijfwefw/Tai/issues/392) | 窗口调整后，开启了保留窗口大小，再次启动仍是默认窗口大小 | 仍存在 | 窗口大小只在点关闭（隐藏到托盘）时保存（lib.rs remember_size），从托盘退出或关机时不保存，也不记最大化。P1，小修 |
| [#393](https://github.com/woijfwefw/Tai/issues/393) | 数据迁移的问题 | 建议做 | 合并新旧设备的数据，同 #342（P2） |
| [#395](https://github.com/woijfwefw/Tai/issues/395) | 对网站的分类无法使用 | 已解决 | 网站右键设置分类没反应，网站页已经重写 |
| [#396](https://github.com/woijfwefw/Tai/issues/396) | 希望在统计界面进行一些优化 | 仍存在 | 应用和网站合并统计，同 #400；日期选择现在点一下就生效，不用确认（RangePicker.vue），已解决 |
| [#397](https://github.com/woijfwefw/Tai/issues/397) | 浏览器扩展无法使用 | 已解决 | 同 #388 |
| [#398](https://github.com/woijfwefw/Tai/issues/398) | bug | 不适用 | 1.x 崩溃日志（附件） |
| [#399](https://github.com/woijfwefw/Tai/issues/399) | 本来可以用再开电脑就打不开了 | 已解决 | 同 #167 |
| [#400](https://github.com/woijfwefw/Tai/issues/400) | 功能建议：分类同时包含应用与网站 | 建议做 | 分类同时包含应用和网站；需要统一的分类模型，还要保证 1.x 能读的库结构不变，工作量中等偏大。P2 |
| [#403](https://github.com/woijfwefw/Tai/issues/403) | nice work my body | 不适用 | 没有内容 |
| [#404](https://github.com/woijfwefw/Tai/issues/404) | 功能建议：在分类界面中，每个分类上能直接显示总用时 | 已解决 | 分类页每个分类都显示总时长（CatLedger.vue） |
| [#406](https://github.com/woijfwefw/Tai/issues/406) | 能否增加一个版本不可以忽略应用和清空本月统计 | 不适用 | 不能忽略、不能清空的防作弊版本，不在计划内 |
| [#407](https://github.com/woijfwefw/Tai/issues/407) | 【BUG】我一天能工作30个小时？ | 已解决 | 一个小时里干了 30 小时：2.0 读取时把每个应用每小时限制在 3600 秒以内（store.rs merged_hours），1.x 的重复行不会再叠加。剩下的是“关联”导致小时总和超过 60 分钟，见 #323 |
| [#408](https://github.com/woijfwefw/Tai/issues/408) | 没有使用过远程桌面 却有远程桌面的时长统计 | 仍存在 | WSL 的应用记成“远程桌面”（msrdc）；只能拿到进程名，可以给 msrdc 加个说明或默认别名，P3 |
| [#412](https://github.com/woijfwefw/Tai/issues/412) | 锁屏依然记录软件使用时间 | 已解决 | 锁屏后还在计时；2.0 锁屏会立刻结束会话（session.rs 规则 3，win.rs is_session_locked） |
| [#414](https://github.com/woijfwefw/Tai/issues/414) | 统计应用使用总时长 | 建议做 | 同 #169 |
| [#416](https://github.com/woijfwefw/Tai/issues/416) | 软件功能添加（提供通知服务） | 建议做 | 超过使用时长弹窗提醒；没有通知能力，需要通知插件和规则配置。多个 issue 都在要（#276 #421 #265 #298），P1 |
| [#421](https://github.com/woijfwefw/Tai/issues/421) | 防止过度娱乐 | 建议做 | 同 #416 |
| [#423](https://github.com/woijfwefw/Tai/issues/423) | 二三年后都没有更新版本了吗 | 已解决 | 2.0 发布后就算解决 |
| [#425](https://github.com/woijfwefw/Tai/issues/425) | 启动崩溃 | 不适用 | 1.x 启动崩溃（附件） |

---

## 三、日志系统评估

### 3.1 现状

- **初始化**：`rust/app/src-tauri/src/lib.rs:102-115` 的 `init_log`。
  - 用 simplelog 的 `CombinedLogger`，把日志追加写入 `<root>/Log/yyyy-MM-dd.log`，级别是 Info，时间用本地时间（沙盒日志里的时间和文件修改时间对得上）。
  - debug 构建还会用 `TermLogger` 把 Debug 级别输出到终端。
  - release 构建设置了 `windows_subsystem = "windows"`（`main.rs:2`），没有控制台，stderr 的输出会直接丢掉。
- **日志量**：
  - tai-core 一共只有 14 处日志调用：categories 2、config 1、filter 1、legacy 3、tracker 3、webserver 4。
  - 外壳（src-tauri）有 19 处。
  - 沙盒里一天的日志只有 30 多行，基本都是 “starting” 和 “sandbox: skip autostart”。

### 3.2 问题

| # | 问题 | 依据 | 影响 |
|---|---|---|---|
| L1 | **panic 不会被记录** | 全仓库没有 `panic::set_hook`；release 没有控制台 | 崩溃以后日志里什么都没有，用户只能说“闪退”，1.x 的很多 issue 就是这样卡住的 |
| L2 | **追踪线程 panic 后会悄悄停掉** | `Tracker::start` 起了一个独立线程（`tracker.rs:119`），只在退出时 join | 托盘和界面都还在，但已经不再记录了。用户要到第二天看数据才会发现（就是 #82、#244 抱怨的“数据丢了”） |
| L3 | **按天分文件实际上不成立** | 文件名在启动时就定了（`lib.rs:106`），之后一直往这个文件里写 | Tai 会常驻托盘好几天，之后几天的日志全写在启动那天的文件里，按日期找日志会找错 |
| L4 | **日志从不清理，也不轮转** | 只有 create 加 append | 现在日志量很小，问题不大。但以后加了 Debug 日志或者有循环报错时，文件会一直增长 |
| L5 | **级别固定为 Info** | `LevelFilter::Info` 写死了 | 现有的 `log::debug!`（握手失败、扩展发来的坏消息）在 release 里永远看不到，用户也没办法临时打开详细日志 |
| L6 | **关键路径没有日志** | 见 3.3 | 网站统计是 0、自启失败、数据不对这类问题都没法排查 |
| L7 | **IPC 错误不落日志** | `commands.rs:17` 的 `e()` 只把错误转成字符串返回给前端 | 后端出错只在前端弹一个 toast（或者没人处理），日志里没有记录 |
| L8 | **前端错误不落日志** | 只有几处 `console.error`（`main.ts:13/51`、`LegacyImport.vue:93`）；没有 `app.config.errorHandler`，也没有监听 `window.onerror` 和 `unhandledrejection` | release 的 WebView 控制台用户看不到，前端白屏、报错完全没有记录 |
| L9 | **反馈问题时拿日志不方便** | 设置 › 数据 只有“数据目录”路径，设置 › 关于 只有“问题反馈”链接 | 用户得自己找到 `Log` 文件夹，再挑出对应日期的文件；加上 L3，常常还挑错 |
| L10 | **启动失败时用户什么都看不到** | 数据库打不开时 `panic!`（`lib.rs:267`） | 日志里有一行 error，但界面没有任何提示，进程就退出了 |
| L11 | **启动信息太少** | 只记了版本号和 root | 没有系统版本、WebView2 版本、是不是自启、关键开关（网站统计、离开检测、白名单），读日志时缺少背景 |

### 3.3 tai-core 里缺日志的关键路径

| 路径 | 位置 | 建议记录的内容 | 级别 |
|---|---|---|---|
| 追踪状态变化（Tracking、Away、Locked、Paused，检测到休眠间隔） | `session.rs` 的 `tick` 和 `tracker.rs` 的 `publish_status` | 状态从什么变成什么、时间、前台进程；检测到休眠间隔时记录间隔长度 | Info（状态变化频率很低） |
| 写入的时间段 | `tracker.rs` 的 `write` | 进程、开始时间、秒数；关联组额外记了哪些应用 | Debug |
| 写库失败 | `tracker.rs:286/296` | 已经有了 | Error |
| 新应用入库、图标提取失败 | `tracker.rs` 的 `ensure_app`、`win.rs` 的 `extract_icon_png` | 新应用的名称和路径；图标提取失败的路径 | Info / Warn |
| WebSocket 服务启动成功、扩展连上和断开 | `webserver.rs` 的 `start`、`handle_client` | 端口；连接数变化；扩展断开的原因 | Info |
| 扩展消息被丢弃（暂停、被忽略、解析失败） | `webserver.rs` 的 `handle_text` | 原因和域名，不记完整 URL，保护隐私 | Debug |
| favicon 下载失败 | `webserver.rs` 的 `download_favicon` 里全是 `.ok()?` | 域名和 HTTP 状态 | Debug |
| 数据库打开、迁移、建索引的耗时 | `db.rs` 的 `open` 和 `migrate` | 补了哪些列、耗时多少毫秒（对应 #378 的“迁移卡住”） | Info |
| 会删数据的操作 | `store.rs` 的 `clear_app`、`clear_range`，`web.rs` 的 `clear_site`，删除分类 | 操作对象和范围 | Info（以后用户说“数据没了”时能查到原因） |
| 配置保存 | `config.rs` 的 `save`、`commands.rs` 的 `save_config` | 改了哪些开关（只记 diff，不记名单内容） | Info |
| 导出 | `export.rs` 的 `export` | 时间范围、写出的行数 | Info |
| 自启状态 | `lib.rs` 的 `set_autostart` | 已经有失败日志；建议启动时也记一下“系统里的自启项和设置是否一致” | Info |

### 3.4 改进建议

按“投入小、收益大”的顺序排：

1. **加 panic hook（L1）**：在 `run()` 开头用 `std::panic::set_hook` 写一条 `log::error!`，内容包括线程名、`PanicHookInfo` 里的位置和消息，以及 `Backtrace::force_capture()`。
   - release 是 strip 过的，回溯里没有符号，但“哪个文件第几行”这个信息已经很有用。
   - 写完之后要 flush。
2. **监督追踪线程（L2）**：用 `catch_unwind` 包住 `tracker::run` 里每一次 tick 的处理。panic 时记日志，然后继续跑或者重建 `Engine`。
   - 也可以改成：线程退出时由外壳检测到，再重启 `Tracker`。
   - 同时把状态设成 Error，推给界面。
3. **跨天换文件，顺便清理（L3、L4）**：写一个大约 50 行的 `DailyFile: Write`，每次写之前检查日期，日期变了就换一个新文件；启动时删掉 30 天以前的 `*.log`。这样不用换掉 simplelog。
   - 如果想顺便解决前端日志（L8），也可以换成 `tauri-plugin-log`。它支持写到指定目录（`TargetKind::Folder`），也提供前端绑定（`@tauri-apps/plugin-log`）。
   - 但它对 Rust 最低版本的要求和轮转参数，要按实际要用的版本核对一下。当前 workspace 的 `rust-version` 是 1.85。
4. **级别可以调（L5）**：读环境变量 `TAI_LOG=debug`，或者在 `AppConfig.json` 里加一个隐藏字段 `General.LogLevel`。默认 Info，用户反馈问题时再临时打开 Debug。
5. **IPC 错误落日志（L7）**：在 `commands.rs` 的 `e()` 里加一行 `log::warn!`，一处改动就能覆盖所有命令。
   - `insight_app.rs`、`insight_web.rs`、`detail.rs`、`legacy.rs` 如果有自己的错误转换，也一起改。
6. **前端错误落日志（L8）**：新增一个 IPC 命令 `log_frontend(level, msg)`。在 `main.ts` 里注册 `app.config.errorHandler`，并监听 `window` 的 `error` 和 `unhandledrejection`，统一调这个命令；`boot failed` 也走这条路。
7. **方便导出（L9）**：在 设置 › 关于 里加两项：
   - “打开日志目录”：调 `open_path`，现成的命令。
   - “复制诊断信息”：版本、系统版本、WebView2 版本、数据目录、关键开关、最近 200 行日志，复制到剪贴板，用户可以直接贴到 issue 里。
   - 要提醒用户：日志里可能有进程名。
8. **启动信息和致命错误提示（L10、L11）**：
   - 启动时多记一行：系统版本、WebView2 版本、是不是 `--selfStart`、关键开关。
   - 数据库打不开时先弹一个 `MessageBoxW`，说明原因和日志位置，再退出，不要直接 panic。
9. **补上 3.3 列出的日志**，优先补追踪状态变化、扩展连接、会删数据的操作和数据库迁移耗时这几项。

**结论**：现在的日志系统只能算“能写文件”。没有崩溃记录、追踪线程会悄悄停掉、跨天不换文件，这三点会让 2.0 重演 1.x“闪退、没日志、没法查”的局面。**建议第 1、2、3、5 条在 2.0 正式发布之前做完**，加起来大约半天到一天的工作量。

---

## 四、建议的下一步（按优先级）

### P0：2.0 正式发布前

| 事项 | 相关 issue | 做法 | 工作量 |
|---|---|---|---|
| 网站计时跟随离开、锁屏、睡眠和暂停 | [#326](https://github.com/woijfwefw/Tai/issues/326) | 在 `lib.rs` 的 `on_status` 回调里，状态变成 Away、Locked、Paused 时广播 `sleep`，回到 Tracking 或 Idle 时广播 `wake`；检测到休眠间隔时也补发一次。`handle_text` 在暂停时直接丢弃消息。顺便确认扩展在 `wake` 后能不能正确重新开始计时（扩展代码里 `wake` 只把 `isSleep` 置回 false，不会重新 `setActive`，可能要等到下一次切换标签页才恢复） | 小 |
| 按天数据读取时限幅 | [#375](https://github.com/woijfwefw/Tai/issues/375) | 参照 `merged_hours` 写一个 `merged_days`，按（日期、应用）汇总后取 `MIN(SUM, 86400)`，替换 `app_usage`、`daily`、`category_*`、`total_seconds` 里的直接 `SUM` | 小 |
| 日志基础 | 第三节 | 第 1、2、3、5 条 | 小 |
| 关联时长怎么算 | [#323](https://github.com/woijfwefw/Tai/issues/323)、[#407](https://github.com/woijfwefw/Tai/issues/407) | **需要你来定**：A. 关联时长不算进“总时长”和小时柱（只在应用自己的详情里显示）；B. 照现在这样算，但 UI 上标注出来。推荐 A | 中 |
| 真机验证 | #99 #235 #357 #307 #319 #206 | 独占全屏游戏和手柄（不用键鼠）、标准用户自启、NVIDIA 自动切换显卡、托盘图标在 DPI 变化后是否模糊；另外确认 NSIS 卸载时**不会删掉安装目录下的 Data/** | 中 |

### P1：发布后第一批

| 事项 | 相关 issue | 说明 |
|---|---|---|
| 自动更新 | #294 #423 | 接入 `tauri-plugin-updater`，`release.yml` 生成签名和 `latest.json` |
| 使用时长提醒 | #416 #276 #421 #265 #298 | 某个应用、网站或分类当天累计超过 N 分钟就发一条系统通知。需要通知插件和一个规则设置页；最常被提的功能 |
| 规则分类 | #125 #337 | 应用按进程名或路径的正则、网站按域名通配或正则自动归类。在现有“目录匹配”的基础上扩展，规则存到 `CategoryModels.Directories` 或一张新表（不要改 1.x 能读的列） |
| 自动备份 | #221 #380 #301 | 每天或每周用 `Db::backup_to` 备份到用户选的目录（可以是云盘同步目录），保留最近 N 份 |
| 关闭时保存窗口大小 | #392 | 在托盘“退出”和 `RunEvent::Exit` 时也调用 `remember_size`，同时记住是否最大化 |
| 统计里隐藏已忽略的应用 | #352 #375 | 加一个开关：概览、排行、柱图里不算已忽略的应用 |
| IP 和 localhost 的站点名 | #220 | `url::site_name` 遇到 IP 或 `localhost:port` 时原样返回 |
| 设置页给出扩展下载链接 | #294 #388 #397 | 在“启用网站浏览统计”旁边放上 Chrome、Edge、Firefox 商店的链接；服务没启动时给出排查提示 |

### P2

- 应用和网站统一分类，网站也能放进应用分类：#400 #149 #156 #158 #396
- 自定义一天的起始时间：#169 #414（会影响所有按天的查询，工作量大）
- 英文界面（i18n）：#213
- 合并导入（两台机器的数据合到一起，不是整体替换）：#342 #393 #315
- 区分同名进程（比如 Edge 和 Edge Dev）：#308
- 一键清除已忽略应用的数据：#383
- 发布到包管理器 Scoop 和 winget：#29 #311

### P3（量力而行）

时间线视图（需要新增一张会话表）#243、按时段统计 #234 #348、周期平均 #185、复制到剪贴板 #183、生产力评分 #199、后台音乐和 VR 计时 #258 #264 #386、全局快捷键或隐藏托盘 #389、字体和缩放 #115 #296、倒计时 #362、碎片化统计 #259、开放本地 API 和 IDE 插件 #88 #47 #151、导入第三方数据 #157 #227 #320 #322、微软商店 #109 #295、Linux #350、WSL 应用说明 #408。

### 对外操作（需要你确认后再做）

- 2.0 正式发布后，可以给“不适用”和“已解决”的 88 个 issue 留一段统一的说明（2.0 已重写，请升级后重新反馈），然后关闭。“待验证”的几个建议先留着，等用户回复。
- 建议加几个标签：`2.0-仍存在`、`2.0-待验证`、`P0`/`P1`，方便以后筛选。
- 本文没有做任何 GitHub 操作。

---

## 五、修复记录（2026-12-21）

上面一到四节是修复前的分析，保持原样。下面是按这份分析做的三轮修改（都在 `rust-tauri` 分支的工作区里，还没提交）。

### 5.1 已修复

| issue | 改了什么 |
|---|---|
| [#326](https://github.com/woijfwefw/Tai/issues/326) | 离开、锁屏、暂停、睡眠时给扩展发 `sleep`，恢复时发 `wake`；暂停或不计时期间收到的网页记录会丢掉或截断；扩展收到 `wake` 后马上重新计当前标签页。真实浏览器里还没试过 |
| [#375](https://github.com/woijfwefw/Tai/issues/375) | 读取按天数据时按（日期、应用）汇总，每个应用每天最多 24 小时（`store.rs merged_days`），所有按天的统计都改用它 |
| [#323](https://github.com/woijfwefw/Tai/issues/323) / [#407](https://github.com/woijfwefw/Tai/issues/407) | 关联时长（选项 A）写进新表 `LinkLogModels`，不算进总时长、小时柱和排行，只在应用详情里显示“关联计时” |
| [#352](https://github.com/woijfwefw/Tai/issues/352) / [#375](https://github.com/woijfwefw/Tai/issues/375) | 新开关“统计里不算已忽略的应用”（默认开）：概览、排行、图表、分类合计里去掉忽略名单中的应用 |
| [#220](https://github.com/woijfwefw/Tai/issues/220) | IP 和 localhost 的站点名显示成“主机:端口”（如 `127.0.0.1:5173`），旧数据里的“0 127”也按这条规则改显示 |
| 第三节 L1–L11 | 记录 panic；追踪线程出错后不停，外壳还有看门狗；每天一个日志文件，保留 30 天；`TAI_LOG` / `General.LogLevel` 调级别；IPC 和前端错误写进日志；设置 › 关于 新增“打开日志目录”“复制诊断信息”；启动信息更全，打不开数据库时弹提示框；补上 3.3 列出的日志 |
| [#392](https://github.com/woijfwefw/Tai/issues/392) | 窗口大小在关到托盘、托盘退出、设置里退出、关机或重启时都会保存，也记住是否最大化（新字段 `General.IsWindowMaximized`），启动时恢复 |
| [#294](https://github.com/woijfwefw/Tai/issues/294) / [#388](https://github.com/woijfwefw/Tai/issues/388) / [#397](https://github.com/woijfwefw/Tai/issues/397) | 设置 › 网站统计 加了扩展安装链接（Chrome / Edge、Firefox）；服务没启动时分开提示“端口被其他程序占用”和“端口被系统保留或无权限”（WSL / Hyper-V 的保留端口段），点刷新会重新启动服务。1.x 在 0.0.0.0:8908 上监听且不独占，2.0 绑 127.0.0.1:8908 照样成功，所以 1.x 在运行不会让服务启动失败 |
| [#160](https://github.com/woijfwefw/Tai/issues/160) | 改分类的地方（列表的分类下拉、批量改分类、右键“改分类”、应用和网站详情的分类选择）最后都加了“新建分类…”，保存后直接把新分类分给它 |
| [#383](https://github.com/woijfwefw/Tai/issues/383) | 设置 › 行为 新增“清空已忽略应用的记录”：先列出会删多少个应用、网站和多少时长，确认后删除忽略名单匹配到的应用和网址的记录，写一条日志 |
| [#408](https://github.com/woijfwefw/Tai/issues/408) | msrdc 显示说明“WSL 或远程桌面窗口”（只改显示，不写库） |

### 5.2 还没做的

> 更新（2026-12-23）：下面大部分已经在 2.1 到 2.5 里做完，现在还剩哪些见 5.4。

大功能，留到以后：

- 自动更新（#294 #423）
- 使用时长提醒和通知（#416 #276 #421 #265 #298）
- 规则分类，按进程名或域名的通配、正则自动归类（#125 #337）
- 自动备份（#221 #380 #301）
- 英文界面（#213）
- 应用和网站统一分类（#400 #149 #156 #158 #396）
- 自定义一天的起始时间（#169 #414）
- 区分 Edge 和 Edge Dev 这类同名进程（#308）
- 合并导入（#342 #393）
- Linux 版（#350）
- 第四节 P3 里的其余各项：时间线、按时段统计、周期平均、复制到剪贴板、全局快捷键、字体和缩放、开放 API、导入第三方数据、微软商店、Scoop / winget 等

还需要真机验证的：

- 第四节 P0 的“真机验证”一行（全屏游戏和手柄、标准用户自启、NVIDIA 显卡切换、托盘图标 DPI、NSIS 卸载不删 Data）

### 5.3 GitHub 上的处理（2026-12-21）

- 2.0 发布后，给 82 个 issue 回复了说明并关闭：
  - 「已解决」按 completed 关闭；
  - 「不适用」按 not planned 关闭；
  - #178、#399 和 #167 是同一个问题，按 duplicate 关闭，统一在 #167 跟进。
- 每条回复都写明 2.0 里怎么解决或为什么不适用，附上 v2.0.0 下载链接，并请用户在 2.0 里还能复现时重新打开，附上「复制诊断信息」。
- 标了「待验证」的 6 个先不关，等真机验证或用户反馈：#110、#167、#206、#307、#310、#335。
- 「仍存在」和「建议做」的 64 个保持打开。
- 回复内容和关闭记录在 `tai_tools/triage/replies.py`、`close_log.jsonl`（本地，不在仓库里）。

### 5.4 复查和补漏（2026-12-23，对照 2.5.0）

逐条核对了 5.1 的修复和第三节的日志清单，又看了正式安装的日志和数据库副本。5.1 里的改动都在，但有几处没修到底：

| 问题 | 怎么发现的 | 改法 |
|---|---|---|
| 网站时长仍会超过浏览器（[#326](https://github.com/woijfwefw/Tai/issues/326)） | 装上 2.0 之后还有几个小时对不上，例如 12-23 09 点：网站 38 分钟，浏览器 5 分钟。原因在扩展：浏览器在后台时，网页一加载完就开始计时 | Tai 每秒记下前台是哪个程序，网页时长只算这个浏览器在前台的时段，旧版扩展也适用 |
| 开两个浏览器窗口时，时长记到错的网页上，或者漏记 | 模拟和真实 Chrome | 扩展 0.1.3 改为每秒看一次有焦点的窗口；一直停在同一页时每分钟记一次，关掉浏览器最多丢一分钟 |
| 写库失败，那段时长就丢了 | 正式日志里 12-22 19:01 有一次 `disk I/O error` | 新增 `pending.rs`：失败的记录留在内存里重试，连续失败一分钟后顶栏显示“出错了”。只有个别记录写不进去时（数据库局部损坏），其他记录照常写，那几条试约 10 分钟后放弃并写进日志 |
| 数据库被占用时，等待的那几十秒被当成睡眠扣掉 | 沙盒里锁住数据库 100 秒 | 上一轮自己花了这么久就不算睡眠，最多认 2 分钟 |
| 导出的 CSV 没有限幅（[#375](https://github.com/woijfwefw/Tai/issues/375)） | 读代码 | 每天、每小时的上限和页面一致 |
| 页面进程崩溃后窗口一直空白，日志里也没有记录 | 沙盒里让它崩溃 | 写日志并重新载入页面；WebView2 整个退出时只重建窗口，记录不中断。电脑上没有 WebView2 时启动会弹出说明，以前是直接崩溃 |
| 三处前端报错只打印到控制台 | 读代码 | 改为写进日志 |
| “关掉 1.x 自启”的按钮总是失败 | 正式日志里连着 11 次“拒绝访问” | 1.x 的计划任务是用管理员权限建的，所以没有权限时改为弹出 Windows 的管理员确认；已经导入过的人，在 设置 › 启动 里也能关 |

发版前又做了两轮独立复查，查出的问题也在这一版里修掉。第一轮：

- 扩展 0.1.3 每分钟记一次，离开电脑前没有操作的那几分钟会先被算进网站时长。现在网页记录先等着，确定人还在才写进去（`web_gate.rs`）；睡眠期间的时长也不会算进去。
- 数据库里有一处损坏时，写不进去的那条记录会挡住后面所有记录。
- WebView2 反复退出时，Tai 会跟着无限重启。
- 导入数据时，还在等待重试的记录会被清空。
- 图标下载失败的网站，每分钟会重新请求一次。现在失败后一小时内不再请求。
- 夏令时结束或时钟往回调时，网页时长会算错。

第二轮，看的是上面这些改动：

- 数据库局部损坏时，同一个应用攒下三条写不进去的记录，仍会挡住其他应用。现在没失败过的先写，失败过的轮流重试，一条也挡不住别的。
- 硬盘整个读不到时，有些记录会被误当成“只有它写不进去”而放弃。现在只有别的记录确实写进去了，才算它一次失败。
- 数据库被占用时，除了写入，用量提醒和页面刷新也各等一次，加起来超过两分钟，仍会被当成睡眠。现在写不进去就不再查。
- 写不进去的那条放弃之后，顶栏的“出错了”不会消失。
- 本机的其他程序连上扩展用的端口、发来离谱的时长时，同一批正常的网页记录会一起丢掉。
- WebView2 退出时如果窗口是最小化的，重建后任务栏里看不到它；窗口在别的程序后面时，会跳到最前面抢走焦点。

验证：tai-core 测试、clippy 和界面检查都通过；扩展在真实的 Chrome、Edge 和 Firefox 162 里测过（两个窗口、离开再回来、长时间停在一页），每个网页的时长都对得上；页面崩溃、WebView2 退出或缺失、数据库被锁或损坏在沙盒里测过。

2.5.1 之后又补了一处：扩展用的 8908 端口以前只检查路径，本机打开的网页（例如 localhost 上的）也能连上来写假的网站记录。现在按浏览器带上的 `Origin` 判断，只放行扩展和本机程序，网页一律拒绝，并在日志里写一行。在真实的 Chrome、Edge、Firefox 130 和 162 里测过，各个版本的扩展都照常能用。

还没在真机上试过：电脑真正睡眠再唤醒；关掉 1.x 自启时 Windows 弹出的管理员确认；重建的窗口在别的程序后面时不抢焦点。

还没做的功能，排在第三批：自定义一天的起始时间 #169、按时段统计 #234、时间线 #243、后台计时 #258 #386。

### 5.5 摄像头启动失败 0xC00D36B4（2026-12-23，v2.0.4，本分支）

用户反馈“摄像头启动失败”，错误是 `为此媒体类型指定的数据无效、不一致，或不受此对象的支持 (0xC00D36B4)`，并说明已经用管理员权限运行。查 `Mferror.h`：`0xC00D36B4 = MF_E_INVALIDMEDIATYPE`，与权限无关——是我们要求的媒体类型设备给不出来。两个原因都在 2.0.1 的 `win.rs::Camera::open` 里：

1. 只用 `MF_MT_MAJOR_TYPE` + `MF_MT_SUBTYPE` 拼了个 RGB32 类型就 `SetCurrentMediaType`。这不是 sane media type（缺帧尺寸、stride、交织方式），不少 UVC 驱动对裸类型一律打回。
2. `MFCreateSourceReaderFromMediaSource` 传的是空属性集，没开 `MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING`。压缩格式摄像头（MJPG / H.264，Windows Hello 红外那类）因此没有解码—转换链可用。

顺带还有一个会误导排查的行为：`list.get(index).or_else(|| list.first())` 会在序号对不上时悄悄换一台摄像头，用户以为“开起来了”，其实画面来自另一台机器。

**改法**：读设备的原生类型列表 → 按「用户点名 → 装得下 `MaxW` → 转换便宜 → 接近 640×480」排序 → 每条先原样设上（属性齐全），再以它为模板 `CopyAllItems` 后只换 subtype 请求 RGB32，让系统挂转换器；都不行就留在原生格式上，本模块自己转 RGBA（`RGB24` / `YUY2` / `UYVY` / `NV12` / `NV21`，纯函数 + 单元测试）。最多试 8 条，最后把 HRESULT 和该怎么做一起报出来。

**给用户留的逃生口**（因为打不开的真实原因常常只有用户自己试得出来）：`Presence.Device`（MF symbolic link，比序号稳）、`Presence.Format`（点名像素格式）、`Presence.MaxW`（宽度上限，默认 1280）；设置页可扫描设备、读取每台支持的格式，状态行显示实际取帧路径（`640×480 NV12 → RGB32（系统转换）` / `… → 自己转（MJPG）`）。摄像头线程比对这四项的指纹，改了立刻重开。

错误码 → 建议（`win.rs::hint_of`，同一份表也写进了 release 说明）：

| HRESULT | 含义 / 该怎么做 |
|---|---|
| `0xC00D36B4` | 要求的像素类型不被接受：换一种格式点名，或换一台 |
| `0xC00D36B5` | 设备此刻不肯改格式：多半正被别的程序占用 |
| `0xC00D36B9` | 设备一个媒体类型都没报：驱动问题 |
| `0x80070005` | 被占用，或“设置 › 隐私和安全 › 摄像头 › 让桌面应用访问摄像头”没开 |
| `0x80070490` | 设备已经不在了（拔掉了） |

待真机验证：只有 H.264 流的 Windows Hello 红外摄像头能不能靠系统解码器转成 RGB32；`probe_formats` 在设备被自家线程占着时会不会读不到格式（现象是列表为空，此时先关掉功能再点“读取支持格式”）。

### 5.6 摄像头独占与照片落盘（2026-12-23，v2.0.5，本分支）

2.0.4 能开起来以后用户提了两条很实在的意见，都属于「能用了但用得不安心」：

1. **应用会把摄像头一直占着**。旧的摄像头线程在空闲期间保持设备打开（`keep_secs` 秒内不关），
   于是一次判定期间微信 / Teams / 系统相机都拿不到设备。改成「拍照式」会话：
   `want` / 抓拍请求到来才 `Camera::open` → 丢掉热身帧（自动对焦与自动曝光要 1 秒左右，否则第一帧是黑的）
   → 取最后一帧 → 立刻 `drop(cam)`（`Drop` 里 `Shutdown` 源）。没请求时线程根本不碰设备。
   `Presence.KeepSecs` 因此换义为「一次拍照最多允许开着设备多少秒」（代码里 `clamp(5, 20)`，旧配置 45 会被收敛）。
2. **标定图会写在磁盘上**（`Data/Presence/calibrate.png`）。改成只在内存里编码 PNG，随 `presence_snapshot`
   返回字节，前端 `URL.createObjectURL` 显示、关窗 `revokeObjectURL`；`Live::reset()`（关掉功能）时清掉内存里的那张；
   抓拍前顺手删除老版本留下的文件与空目录。顺带底图按比例缩到 640 宽以内（标定框用比例坐标，不影响画框）。

设置窗口（标定区域与参数）同时重排：左侧画面 + 动作 + 状态读数，右侧「取景设备 / 判定与参考值 / 什么时候拍一张」三组，
顶部一条隐私说明。原来的问题是设备、格式、参数、状态混在两条横排里，出问题时用户不知道该看哪一行。

### 5.7 标定页看不见预览图（2026-12-24，v2.6.91）

用户报「拍摄后无法显示预览图像」。2.0.5 把底图从磁盘文件改成内存字节 + `URL.createObjectURL`，
之后预览就没出来过。逐个排了拍摄 / 判断 / 删除三条时序，实际有两个独立原因：

1. **CSP 挡掉了 object URL**（决定性）。外壳 `tauri.conf.json` 的 CSP 是
   `img-src 'self' data: taiicon: http://taiicon.localhost`，没有 `blob:`；
   `createObjectURL` 给出的是 `blob:http://tauri.localhost/…`，`<img>` 直接被拒 —— 抓拍本身是成功的，
   字节也回到了前端，只是画不出来。**改法**：不改 CSP（那是主仓库的安全边界），把 PNG 字节编成
   `data:image/png;base64,…` 显示，`data:` 本来就在白名单里。分块 `String.fromCharCode` 再 `btoa`，
   免得几十万字节把调用栈撑爆。
2. **上一张冒充新的一张**（时序）。摄像头线程收尾时写的是 `snapshot_finish(live.snap_seq_load())`：
   它把「此刻已登记的所有请求」一次结清，于是拍摄期间新按的那次也就算了完成；外壳又是
   `shot.unwrap_or_default()`，拿到的往往是上一轮留在内存里的那张。表现是画面不动 / 时好时坏。
   **改法**：本轮开头就记下要服务的是第几号（`snap_seq`），`set_shot` 把号存进 `LiveState.shot`，
   收尾只结这一号；外壳 `presence_snapshot` 先 `clear_shot()` 再登记请求，并只接受
   `shot_seq >= seq` 的那一帧，否则按「这一帧没拍成」报错。
3. 顺带两处会让预览「刚刚还在又没了」的：`presence_check()`（立即检测）把 `snap.png` 置空、宽高写 0，
   前端于是丢掉画面却仍按老尺寸画区域框 —— 改成保留 png/宽高，只更新数值；
   重开标定窗口时先问一次 `presence_shot()`（纯内存，不开设备），上一次那张还在就直接画出来并标明是旧的。

**调试用的例外**：`Presence.DebugFrame`（默认关）开着时，每次抓到的**整帧原尺寸**画面覆盖写到
`Data\Presence\last-frame.png`，判错了能拿图对现场。它只有一张、永远最新、关掉本项或关掉功能即删除
（`remove_debug_frame`），是用户明确要求留给排查用的口子，不改变「平时一张图片都不落地」的规则。

待真机验证：`data:` URL 在 WebView2 里对 640 宽 PNG（约 100~200 KB）的解码耗时；连续快点「抓拍一帧」
时后一次是否总能在 16 秒内拿到属于自己那一帧（`wait_done` 的超时值）。

### 5.8 版本号规则：本分支一律用 `x.y.9n`（2026-12-24，v2.6.91 起）

上游 2.6.0 之后自己也发布了 2.6.1，与本分支原本想用的 `2.6.1` 撞号：同号不同内容，用户无法从版本号分辨
装的是哪一个，更新检查也没法判断「有没有新版」。因此从现在起本分支的版本号规则固定为：

> **取上游当前的 主.次，补丁位写成 `9` 拼接上游的补丁号。**
> 上游 2.6.0 → 本分支 2.6.90；上游 2.6.1 → 本分支 **2.6.91**；上游若出 3.0.0 → 本分支 **3.0.90**。

这样保证：主/次版本号与上游一致（看得出同步到了哪一版），而补丁位永远大于上游同号版本
（`9n` ≥ 90 > 上游的个/两位数），任何比较版本的地方都不会把上游的号误当成我们的、也不会反过来。
上游补丁号进到两位数（如 2.6.12）时仍写作 `2.6.912`，规则不变。

配套改动：`tai_core::update` 的检查地址由上游仓库改为本仓库 `Vslogan/Tai2health` —— 安装包与更新说明
都只发在本仓库的 Releases 页面，指回上游会让用户下载到不含本分支功能的另一套程序。
本仓库的发布只走 Releases 页面；README 里 Scoop / winget 那几处仍是上游的清单，不要用它们安装本分支版本。

### 5.9 合并 2.6.x 后本分支两个在座测试的期望值（2026-12-24，v2.6.91）

`cargo test -p tai-core` 在合并后只剩两个失败，都是本分支 2.0.1 写的在座检测测试，上游 501 个测试全过。原因是**上游 2.6.0 收紧了「空闲期间的定期落库」规则**（`session.rs` 第 6 步）：

- `FLUSH_IDLE_MS` 从 2.0.5 的「空闲满 60 秒才当空闲」改成 **1 秒**：只要有一秒钟没键鼠输入，flush 就只写到「最后一次输入」那一刻，这些人后来被判定离座的话，空闲里写进去的每一秒都算多了；
- 新增 `idle_counted_to`：靠「还在放声音」这条借口已经写进库的时长**不再回收**，离座时刻取 `max(已写入的最后一刻, 最后一次输入)`。

于是两条断言站不住了（改的是断言，不是行为）：

| 测试 | 原来 | 现在 | 为什么 |
| --- | --- | --- | --- |
| `presence_absent_ends_the_session_early` | `total == 60` | `total == 0` | 空闲一秒都没写进库，提前离座只是把它截在这里 |
| `presence_absent_beats_the_audio_excuse` | `asleep_since == 10:01:00` | `== 10:02:00` | 音乐借口期间已经刷到 10:02:00，上游不回收 |

本分支要的两件事仍然成立，也仍由这两条测试守着：**摄像头确认无人时不必等满空闲门槛就提前离座**、**压过「还在放声音」的借口**（`sound` 与 `audio_keeps` 里都带 `!o.presence_absent`）。差别只是上游把「空闲时间到底算不算使用」的口径收紧了，按约定跟着主仓库走。

同一次合并还留下几处编译错（`Config` 多了节、`Observation` 少 `presence_absent`、`Observed` 少 `title`、`switch_diff` 里闭包占着 `out` 的可变借用），见提交 `8cced75`。

---

## 附：分类原则

- **不适用**：WPF、.NET、WinForms 特有的崩溃或渲染问题；只附了 1.x 崩溃日志、2.0 已经重写的模块；超出“前台应用和网站时长统计”定位的需求（流量、硬盘、键鼠、手机 App）；没有内容或信息不够的。
- **已解决**：2.0 的代码里能找到对应的实现或修复（理由里给了位置）；凭代码推断应该已经解决、但还没在真机上试过的，标了“待验证”。
- **仍存在**：2.0 里还能复现的 bug，或者用户要的功能还没有、而且优先级一般（P2 以下）的。
- **建议做**：功能还没有，但价值明显、被很多人提过，或者工作量很小的。
- 一个 issue 里提了好几件事的（比如 #352），在理由里逐条说明，分类按最主要的未解决项。
