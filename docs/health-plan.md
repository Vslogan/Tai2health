# 功能二设计：健康提醒（软提醒，形式与位置完全可自定义）

> **2.6.1 起的命名**：主仓库 2.6.0 自己有一套「使用时长提醒」（`tai_core::reminders`，配置节 `Reminders` 是一个数组），
> 与本文件的软提醒撞名。因此本功能的模块 / 类型 / 配置节统一改叫 **health**：
> `tai_core::health`、`Health` 结构、`Config.Health`、外壳命令 `health_*`、设置分区 `id="health"`。
> 下文出现的 `Reminders` 节、`reminder_status()` 等名字是设计当时的写法；旧配置文件里的对象形状 `Reminders`
> 会在 `Config::parse` 中自动搬到 `Health`，用户不需要改任何东西。

目标版本：`v2.0.2`（只递增第三段版本号；发布沿用 `.github/workflows/release.yml` 打 tag 的机制，
NSIS `installMode: currentUser` + 同一 `identifier` + 不改数据库结构 → 覆盖安装旧版、数据全保留）。

前提：功能一（摄像头在座检测）已在 `v2.0.1` 发布，`tai-core::presence` 提供 `Live::snap()` / `observe()`，
`session.rs` 已有 `presence_absent` 旁路。提醒要用到"人到底在不在"，所以必须复用功能一的结论。

## 1. 原则（硬性）

1. **软提醒**：默认绝不抢焦点、不阻塞输入、不挡住工作区；只有用户显式选择「遮罩」形式时才允许覆盖屏幕，
   并且必须自动淡出（可配时长），任何时候 Esc / 点一下即可关掉。
2. **形式、位置、声音全部可自定义**，而且每一类提醒都能单独覆盖全局默认值。
3. **不改变原有统计口径**：提醒只是"读"跟踪结果，不写库（除了提醒自身的计数，见 §5）。
4. **安静条件优先**：离座 / 锁屏 / 暂停记录 / 全屏应用（游戏、演示）期间一律不打扰，可配置。
5. 不新增 Cargo / npm 依赖（沙箱里编译不了，CI 的 `Cargo.lock` 会漂移）。系统通知走 `Shell_NotifyIcon` 的
   balloon（`Win32_UI_Shell` 已启用），其余形式全在 WebView 里画。

## 2. 提醒种类

| id | 名称 | 触发（默认） | 文案里的变量 |
| --- | --- | --- | --- |
| `sedentary` | 久坐不动 | 连续使用满 45 分钟（期间没有离座过 5 分钟以上） | `{min}` 已连续多久 |
| `stand` | 起身走走 | 连续使用满 90 分钟，且当天累计站立次数为 0 时提前提醒 | `{min}` |
| `eyes` | 远眺 20-20-20 | 连续使用满 20 分钟 | `{min}` |
| `typing` | 连续打字（腱鞘炎） | 连续按键不中断满 25 分钟（允许 30 秒空隙） | `{min}` |
| `appdrift` | 同一应用待太久（专注度涣散） | 同一应用连续满 60 分钟，或 15 分钟内切换 > 20 次（涣散） | `{app}` `{min}` |
| `backfromaway` | 回来时播报离开多久 | 从 Away/Locked 回到使用的第一个 tick | `{away}` 离开了多久 |
| `water` | 喝水 | 每 2 小时（可选，默认关） | — |
| `late` | 夜深了 | 本地时间过 23:30 且仍在使用（默认关） | — |

`typing` 需要键盘节奏：`win.rs` 已有低级键盘钩子（`install_hooks` / `HookBus`，用于统计），
在它上面加两个原子计数（最近一次按键时刻、本段按键总数）即可，不额外开钩子。

## 3. 呈现形式（`form`）

| 值 | 外观 | 焦点 | 说明 |
| --- | --- | --- | --- |
| `banner` | 屏幕角落的一条圆角横幅，几秒后自动收起 | 不抢 | 最像系统通知，但完全自绘，位置/尺寸/配色可控 |
| `card` | 置顶小卡片，带图标 + 文案 + 「我知道了 / 10 分钟后再说」 | 不抢 | 常驻直到用户处理或超时 |
| `sheet` | 半透明遮罩（整屏或选定区域），文案居中 | 可选抢焦点 | 唯一"强行看到"的形式，默认 8 秒自动淡出 |
| `os` | Windows 托盘气泡（`Shell_NotifyIcon` NIF_INFO） | 不抢 | 走系统通知中心；失败自动退回 `banner` |

同一套 `ReminderWindow` 前端页面渲染三种（`banner`/`card`/`sheet`），差异只在窗口样式与 CSS。

## 4. 位置与外观参数（全局默认 + 每条覆盖）

```jsonc
"Reminders": {
  "IsEnabled": true,
  "Default": {                       // 全局默认呈现
    "Form": "banner",                // banner | card | sheet | os
    "Anchor": "bottom-right",        // 九宫格：top-left … bottom-right | mouse（跟随鼠标）| custom
    "MarginX": 24, "MarginY": 24,    // Anchor=custom 时是绝对坐标（左上角，像素）
    "Width": 340, "Height": 0,       // 0 = 按内容自适应
    "Seconds": 8,                    // 自动消失时间（sheet 也用它淡出）
    "Opacity": 0.96,                 // 0.5–1
    "Sound": "none",                 // none | chime | soft | custom（custom 用 SoundFile）
    "SoundFile": "",                 // 绝对路径，支持 wav/mp3/ogg
    "Bell": true,                    // 响铃总开关（关了则 Sound 无效）
    "AlwaysOnTop": true,
    "ShowProgress": true             // 卡片右下角显示"还剩几秒"
  },
  "Quiet": { "WhenAway": true, "WhenLocked": true, "WhenPaused": true, "WhenFullscreen": true, "DoNotDisturb": [] },
  "Rules": { "sedentary": { "IsEnabled": true, "Minutes": 45, "Form": "card", "…" : "只覆盖想改的字段" } }
}
```

Rust 侧 `#[serde(rename_all = "PascalCase", default)]`，与 `Presence` 同一套路：1.x 读到未知节直接忽略，
2.0.2 读到没有这一节的旧配置补默认值 → 覆盖安装不炸。

## 5. 内核结构（`tai-core::reminders`）

- `Rules::tick(&mut self, obs: &Observation, presence: &Snap, now) -> Vec<Fired>`：纯状态机，
  每秒由跟踪线程调用（和 `session::Engine` 同一个 tick 入口），只依赖注入的时间，方便单测。
- `Fired { id, title, body, at, level }` → 写进 `Shared::reminders: Mutex<VecDeque<Fired>>`（容量 8，满了丢最旧），
  同时 `on_reminder` 回调通知外壳（与 `on_status` 同一模式）。
- 外壳命令：`reminders_poll()`（前端窗口取件，取走即出队）、`reminders_preview(form)`（设置页试显示）、
  `reminders_log()`（今天已经提醒过什么，设置页底部显示，不写库）。
- 前端：第二个 `WebviewWindow`（label `reminder`，`url = #/reminder`），`transparent + decorations(false) +
  skip_taskbar(true) + always_on_top + focus(false)`；窗口位置/尺寸由外壳按 `Anchor` 算，支持 `mouse` 跟随。
  主窗口只负责轮询到 pending 之后调用 `reminders_poll()` 并把内容 emit 给 `reminder` 窗口。
  这样即使主窗口被隐藏，提醒照样出现。

## 6. 设置页

`设置 › 健康提醒`（新分区，带搜索关键词 久坐/站立/打字/眼睛/喝水/提醒/闹钟）：

- 总开关 + 「先试一下」下拉（四种形式各点一次，立刻在屏幕上看到效果，5 秒后自动消失）。
- 每条规则一行：开关、阈值（分钟）、"单独样式…"（打开与该规则绑定的样式面板）。
- 样式面板：形式、锚点（九宫格可视化 + 跟随鼠标 + 自由拖拽）、尺寸、透明度、时长、声音（试听按钮）、置顶。
- 安静条件与勿扰时段（HH:MM–HH:MM，可多条）。

拖拽定位：在设置页里放一个"屏幕预览"矩形，拖动小框即时改 `Anchor=custom` + `MarginX/Y`，
同时调用 `reminders_preview` 在真机上试显示。

## 7. 待确认

1. 「通知」是否必须是系统通知中心那种（`form=os`）？我会做成 best-effort：托盘气泡失败就退回横幅。
2. 遮罩是否需要"必须点确认才能继续工作"的硬模式？（默认不做硬模式，符合"软提醒"）
3. `backfromaway` 的文案：只显示"你离开了 23 分钟"，还是同时给一句起身/喝水建议？

## 8. 与功能三（cron 闹钟）复用

功能三要的「到期前 1 分钟置顶倒计时」正好是同一套 `reminder` 窗口的第三种用法：一个常驻（不自动淡出）、
显示倒计时数字、可拖动定位的 `card`。所以提醒窗口的外壳层（建窗、定位、透明、置顶、免抢焦点）先在本功能里建好，
`v2.0.3` 的闹钟只加自己的调度（cron 解析 + 到点行为：自动关闭 / 只能手动关闭）与样式覆盖，不动窗口层。
按用户要求，闹钟与 Tai 的健康统计逻辑互不相干：独立配置节 `Alarm`，独立命令，不进 `reminders` 状态机。

## 9. 发布

代码合并进 PR #2（功能二与功能三一起走，所以版本号直接取 2.0.3）→ `node rust/scripts/set-version.mjs 2.0.3` → 打 `v2.0.3` → Release 工作流自动出
`Tai_2.0.3_x64-setup.exe` + `Tai_2.0.3_x64_portable.zip` 草稿 release（同 v2.0.1 的流程，已验证可用）。

## 10. 实际实现（v2.0.2 落地的样子，与设计不同的地方）

- **`Quiet` 三个开关的真实含义**：不是「这段时间要不要静音」——离开 / 锁屏 / 暂停期间一律静音（人在别处，弹了也看不见）。
  开关决定的是**这段时间算不算休息**：开着 = 清零连续计时，回来从头算（并播报「回来了」）；关掉 = 期间安静但时间继续走，
  回到电脑前立刻收到那条已经超时的提醒。
- **配置 JSON 的键是 PascalCase**（`Rules.Sedentary`、`Style.MarginX`…），而引擎内部的规则 id 是小写
  （`sedentary`，`Fired.id` / `reminder_snooze(id)` / `Style` 覆盖都用它）。前端两套都要认。
- **尺寸与边距按逻辑像素理解**：建窗后用 `window.scale_factor()` 换算成物理像素，再按主屏工作区（`SPI_GETWORKAREA`，已扣任务栏）
  摆放并夹紧，所以高分屏不会跑到屏幕外。`sheet` 忽略锚点（`normalized()` 强制 `center`），且 `Width/Height = 0` 时铺满整个工作区。
- **窗口只有一个**：label `reminder`，按需创建、收掉即 `destroy()`。前端是独立入口 `reminder.html` + `src/reminder.ts`
  （vite 多入口，不用 Vue，产物 2 kB），所以提醒窗口不会跑主界面的启动流程、不占 IPC 轮询。
  capabilities 的 `windows` 里必须有 `reminder`，否则页面没有 IPC 权限。
- **卡片也不抢焦点**：只有遮罩 `set_focus()`。横幅和卡片建好后统一 `SetWindowLongPtrW(GWL_EXSTYLE, WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW)`
  + `ShowWindow(SW_SHOWNOACTIVATE)`，正在打字的手不会被打断（点按钮照样有效，第一次点击即生效：`accept_first_mouse`）。
- **`hard` 只在 `sheet` 上有意义**：开着它时 ✕ 被藏起来、`set_closable(false)`、`Esc` / `Enter` 一律不关——
  硬模式就是「必须回应」。但「知道了」按钮永远画在面板上，所以不存在关不掉的东西；真出意外（webview 挂了），
  托盘的收起项与「安静 10 分钟」照样能把窗口清掉。
- **系统通知的宿主图标**：`Balloon::register` 用固定 GUID 注册一个隐藏托盘图标（`NIF_GUID | NIF_TIP`），进程内复用；
  注册或 `NIM_MODIFY` 被拒（用户关了通知、组策略禁了）就退回横幅，不额外提示。
- **「稍后」固定 10 分钟**（弹层上的按钮），托盘另有一项「安静 10 分钟」= `Engine::hush_all`，把所有规则一起静音。
- 提醒记录 `Engine::today()` 只存内存、最多 20 条、不入库；设置页轮询 `reminder_status()` 看「今天说过几次 / 连续坐了多久 / 勿扰中 / 钩子在不在跑」。

---

## 11. 功能三：定时闹钟（v2.0.3 实际落地）

设计里说的「复用同一套窗口」兑现了，其它都按新写的来。要点：

- **配置节 `Alarm`**（`Data/AppConfig.json`，旧版本忽略未知键，新版本缺字段自动补默认）：
  `IsEnabled` / `Style`（到点那条）/ `Card`（倒计时卡片）/ `Items[]`。每条 `Item = {Name, Cron, Ahead, Action, IsEnabled}`，
  `Action` 只有 `auto`（到点弹一条、按 `Style.Seconds` 自己走）和 `manual`（必须点「知道了」，`Seconds` 被无视）。
  默认 `Style.Anchor = center`、`Card.Anchor = bottom-right`、`Card.Seconds = 0`（常驻）。
- **cron 引擎在 `tai-core/src/alarms.rs`**，纯计算、可在 CI 里测：标准五段 `分 时 日 月 周`，支持 `*`、`a`、`a-b`、`-n`、
  `a/n`、`*/n`、逗号列表，月与周接受英文名（jan..dec / sun..sat），周允许写 `7 = 周日`；不支持秒、年、`@daily`。
  取值用 `u64` 位掩码存，解析失败返回**一句中文原因**，设置页直接显示。
- **只按本机墙上时间算**（`NaiveDateTime`），从「下一分钟」起找，所以同一分钟绝不重复触发；日和周**都**限定时取并集
  （Vixie cron 的规则），`0 8 1 * 1` = 每月 1 号**或**每周一。往后 400 天找不到 occurrence（如 `0 0 30 2 *`）就当这条没配，
  并在 `alarm_hint()` 里说明「这条在可预见的 400 天里不会触发」。
- **状态机 `Engine::tick(items, on, now)` 只发三种事件**：`Show{idx,due}`（挂倒计时）、`Ring{idx,due}`（到点）、`Clear`（收掉）。
  卡片只给**最接近的那一条**，多条同时接近时切换上屏；`dismiss(idx)` = 关掉这次卡片但到点照响（只对**正在显示卡片**的那条生效，
  响完之后再点「知道了」不会顺手把下一次的倒计时也静音掉——那时 `next` 已经指向明天了），
  `hush(idx, now)` = 「安静到下次」，把这一次连同提示音一起跳过（下一次 occurrence 之后自动恢复）；
  保存配置时 `forget()` 作废缓存时刻并收掉卡片，所以改 cron / 增删条目既不会「按旧时刻补响」，也不会留下一张指向旧条目的僵尸卡片
  （收卡片走 `hide_kind("alarm")`，只动闹钟，绝不顺手把屏幕上正挂着的健康横幅关掉）。
- **不补响**：应用没开着、或总开关关着的时候过点，就让它过去——闹钟弹一条「你错过了 X 小时前的 Y」毫无意义。
- **同一分钟多条一起到点会合并成一条弹层**（「交表 等 2 条闹钟」，正文把所有名字都列出来，`ids` 带回全部下标，
  点一次「知道了」把它们一起确认掉）。不合并的话第二条会把第一条顶掉，用户只听见两声响、看见一张卡。
- **`alarm_close(ids, hush, card)` 收的是下标数组**：卡片只有一个，合并弹层有多个。`hush = true` 是「安静到下次」，
  对每一条都调 `Engine::hush`（本次到点连提示音一起跳过）；`card = true` 才记 `dismiss`（弹层是不是倒计时卡片，
  前端用 `id` 前缀判断）。
- **外壳每秒推一次**（在提醒工作线程里，跟窗口轮询同一个循环），所以不需要额外的线程与定时器；
  倒计时的数字由前端本地走秒，Rust 只在挂卡片时给一次真值，看起来才顺。
- **弹层用一个 `Popup{payload, style, kind}` 入口**（`Msg::Popup`）：健康提醒填 `kind = "reminder"`，闹钟填 `"alarm"`。
  `kind` 存在的意义是闹钟的 `Clear` 不能顺手把刚弹出来的健康横幅收掉，反之亦然。
- **必须手动关的那条不留键盘后门**（`Esc` / `Enter` 都不关，✕ 也不画，`set_closable(false)`），只剩「知道了」一个出口——
  闹钟的意义就在于必须回应。`Style.Form = os` 对手动条目自动退回 `card`，因为系统通知会被系统自己收掉，与「必须点掉」矛盾。
- **新命令**：`alarm_status()`（每条的下一次时刻 + 说明）、`alarm_hint(cron)`（输入框旁边的即时校验）、
  `alarm_close(ids, hush, card)`、`alarm_preview(idx)`（设置页「试一下」，不动任何排程，但按条目自己的 `manual` 决定要不要留成必须点掉）。
- **入口**：`设置 › 定时闹钟`（新分区，搜索关键词 闹钟/cron/定时/倒计时/交表/每小时）。
