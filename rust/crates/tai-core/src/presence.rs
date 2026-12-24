//! 摄像头在座检测（可选，默认关闭）。
//!
//! 原版的离座判定要等满 5 分钟键鼠无输入（[`crate::session::AWAY_AFTER_MS`]）。上班族在电脑前看代码、读文档、
//! 打电话时常常几分钟不碰键鼠；反过来人真的走开了，也要 5 分钟后才停止计时。这里加一条更快的旁路：
//! 键鼠只空闲了几十秒就在后台抓一帧摄像头，判断**标定区域**里有没有人，连续几次都判无人 → 立刻按离座处理
//! （时间仍然截到"最后一次键鼠输入"，与原版规则一致，不影响已有统计口径）。
//!
//! 判定用的是一个刻意做小的模型（无第三方依赖、无下载、单帧即可）：
//! 1. 把标定区域切成 `GRID_X × GRID_Y` 的网格；
//! 2. 每格按 YCbCr 阈值统计肤色像素，够多的格子记为"有人体部位"；
//! 3. 占比 = 有肤色的格子数 / 格子数，与**标定时记下的人在场占比**比较，明显低于参考值 → 无人；
//! 4. 再比较相邻两帧每格的平均亮度，区域内有明显动静 → 一律算"有人"（宁可晚判离座，不可错判）。
//!
//! 隐私与占用：像素只在内存里参与计算，**任何画面都不写盘、不联网**；设置页要用的标定底图也是
//! 现拍现给（内存里的 PNG，随命令返回），关掉窗口就没有了。
//!
//! 摄像头按「拍照」的方式用：需要判断时开设备 → 丢掉热身帧（等自动对焦与自动曝光稳定）→ 取一张
//! → 立刻关闭，一次大约 1~2 秒。空闲时设备完全是释放的，微信 / Teams / 系统相机随时能用，
//! 指示灯不会长亮。`KeepSecs` 因此变成「一次拍照最多允许开着设备多少秒」的硬超时（代码里收在 5~12 秒）。
//!
//! 判不出来（没有摄像头、被其他程序占用、驱动不给 RGB32、画面过暗）一律返回 [`Guess::Unknown`]，
//! 此时完全退回原版的 5 分钟规则，统计结果不受影响。

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::{Local, NaiveDateTime};
use serde::Serialize;

use crate::config::Presence;

/// 标定区域被切成多少个格子（列 × 行）。
pub const GRID_X: u32 = 12;
/// 标定区域被切成多少个格子（列 × 行）。
pub const GRID_Y: u32 = 9;
/// 一格里肤色像素至少要占这个比例，该格才算"有人体部位"。
const CELL_SKIN_PART: f64 = 0.18;
/// 同上，绝对下限（防止格子太小时一片噪声就算有人）。
const CELL_SKIN_MIN: u32 = 5;
/// 区域平均亮度低于此值（0-255）时不判定：可能是关灯、摄像头被遮或红外夜视。
pub const DARK_LUMA: f64 = 24.0;
/// 每格平均亮度的平均变化量超过此值视为"区域内有动静"。
pub const MOTION_PRESENT: f64 = 12.0;
/// 没有标定参考值时使用的"人在场"默认占比。
pub const DEFAULT_REFERENCE: f64 = 0.09;
/// 占比低于 `参考值 × ratio` 才算无人（[`Presence::absent_ratio`] 的默认值）。
///
/// 取 0.65：标定区域里的人只剩三分之二以下的占比（挪了位子、被东西挡住）时才开始往"无人"靠，
/// 而人走开（占比接近 0）必然越过这条线。调大更容易判离座，调小更难误判。
pub const DEFAULT_RATIO: f64 = 0.65;
/// 结果超过 `recheck_secs × 3 + 10` 秒视为过期（摄像头被打断后必须退回原规则）。
fn stale_after(cfg: &Presence) -> Duration {
    Duration::from_secs(cfg.recheck_secs.max(5) as u64 * 3 + 10)
}

/// 一帧画面：RGBA，`rgba.len() == width * height * 4`。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Frame {
    /// 尺寸与像素数不符时返回 None（摄像头给出的行距千奇百怪，宁可不判）。
    pub fn new(width: u32, height: u32, rgba: Vec<u8>) -> Option<Self> {
        if width == 0 || height == 0 || rgba.len() != width as usize * height as usize * 4 {
            return None;
        }
        Some(Self { width, height, rgba })
    }
}

/// 从整帧里取出的区域特征。
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Feat {
    /// 参与统计的格子数（0 = 区域太小）。
    pub cells: u32,
    /// 判为"有人体部位"的格子数。
    pub skin_cells: u32,
    /// `skin_cells / cells`。
    pub score: f64,
    /// 区域平均亮度（0-255）。
    pub luma: f64,
    /// 与上一帧每格平均亮度的平均差值（没有上一帧时为 0）。
    pub motion: f64,
    /// 本次是否有可比较的上一帧。
    pub has_prev: bool,
}

/// 肤色判定（YCbCr 硬阈值：Cb∈[77,127]、Cr∈[133,173]，并排除过暗像素）。整数运算，结果确定。
pub fn is_skin(r: u8, g: u8, b: u8) -> bool {
    let (r, g, b) = (r as i32, g as i32, b as i32);
    let y = (r * 299 + g * 587 + b * 114) / 1000;
    let cb = 128_000 - r * 169 - g * 331 + b * 500;
    let cr = 128_000 + r * 500 - g * 419 - b * 81;
    y >= 30 && (77_000..=127_000).contains(&cb) && (133_000..=173_000).contains(&cr)
}

/// 一帧亮度（0-255）。
pub fn luma_of(r: u8, g: u8, b: u8) -> u32 {
    (r as u32 * 299 + g as u32 * 587 + b as u32 * 114) / 1000
}

/// 计算 `cfg.roi` 内的格子特征，并返回每格的平均亮度（长度 `GRID_X*GRID_Y`，供下次算动静）。
///
/// `prev` 是上一次返回的同长向量；长度不符就当作没有上一帧。
pub fn measure(frame: &Frame, cfg: &Presence, prev: Option<&[u32]>) -> (Feat, Vec<u32>) {
    let (x0, y0, x1, y1) = cfg.roi.rect(frame.width, frame.height);
    let (w, h) = ((x1 - x0) as u32, (y1 - y0) as u32);
    let (cw, ch) = (w / GRID_X, h / GRID_Y);
    if cw < 3 || ch < 3 {
        return (Feat::default(), Vec::new());
    }
    let n_cells = (GRID_X * GRID_Y) as usize;
    let mut cell_luma = vec![0u32; n_cells];
    let mut cell_skin = vec![0u32; n_cells];
    let mut cell_px = vec![0u32; n_cells];
    let mut sum_luma = 0u64;
    let stride = frame.width as usize * 4;
    for gy in 0..GRID_Y {
        let ys = (y0 + (gy * ch) as i64) as usize;
        let ye = ys + ch as usize;
        for row in frame.rgba[ys * stride..ye * stride].chunks_exact(stride) {
            for gx in 0..GRID_X {
                let xs = ((x0 + (gx * cw) as i64) as usize) * 4;
                let xe = xs + (cw as usize) * 4;
                for px in row[xs..xe].chunks_exact(4) {
                    let (r, g, b) = (px[0], px[1], px[2]);
                    let i = (gy * GRID_X + gx) as usize;
                    cell_luma[i] += luma_of(r, g, b);
                    cell_px[i] += 1;
                    sum_luma += luma_of(r, g, b) as u64;
                    if is_skin(r, g, b) {
                        cell_skin[i] += 1;
                    }
                }
            }
        }
    }
    let area = cw * ch;
    let need = (area as f64 * CELL_SKIN_PART) as u32;
    let need = need.max(CELL_SKIN_MIN);
    let mut skin_cells = 0u32;
    let mut counted = 0u32;
    for i in 0..n_cells {
        if cell_px[i] == 0 {
            continue;
        }
        counted += 1;
        if cell_skin[i] >= need {
            skin_cells += 1;
        }
        cell_luma[i] /= cell_px[i];
    }
    let mut motion = 0f64;
    let has_prev = prev.is_some_and(|p| p.len() == n_cells);
    if let Some(p) = prev.filter(|p| p.len() == n_cells) {
        let acc: u64 = (0..n_cells).map(|i| cell_luma[i].abs_diff(p[i]) as u64).sum();
        motion = acc as f64 / n_cells as f64;
    }
    let px: u64 = cell_px.iter().map(|v| *v as u64).sum();
    let luma = if px > 0 { sum_luma as f64 / px as f64 } else { 0.0 };
    let score = if counted > 0 { skin_cells as f64 / counted as f64 } else { 0.0 };
    (Feat { cells: counted, skin_cells, score, luma, motion, has_prev }, cell_luma)
}

/// 无法判断的原因（写日志、给设置页显示）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unknown {
    /// 标定区域太小。
    Roi,
    /// 画面太暗。
    Dark,
}

/// 一帧的结论。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Guess {
    /// 无法判断（区域太小 / 太暗 / 没有画面）。
    Unknown(Unknown),
    Present,
    Absent,
}

/// 由特征得出单帧结论。`reference` = 标定时的人在场占比（≤ 0.02 视为没标定，用 [`DEFAULT_REFERENCE`]）。
pub fn guess(f: &Feat, reference: f64, ratio: f64) -> Guess {
    if f.cells == 0 {
        return Guess::Unknown(Unknown::Roi);
    }
    if f.luma < DARK_LUMA {
        return Guess::Unknown(Unknown::Dark);
    }
    let base = if reference > 0.02 { reference } else { DEFAULT_REFERENCE };
    let th = (base * ratio.clamp(0.05, 0.95)).max(0.02);
    if f.score >= th {
        Guess::Present
    } else if f.has_prev && f.motion >= MOTION_PRESENT {
        Guess::Present
    } else {
        Guess::Absent
    }
}

/// 连续几帧的判定过程（纯状态机，方便测试）。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Track {
    /// 连续判为无人的帧数。
    pub negatives: u32,
    /// 已确认无人。
    absent: bool,
    /// 确认无人的时刻。
    since: Option<NaiveDateTime>,
    /// 抓拍总帧数。
    pub checks: u64,
    /// 最近一次结论（`present` / `absent` / `roi` / `dark`），给设置页显示。
    pub last_guess: Option<&'static str>,
}

impl Track {
    /// 记下一帧的结论，返回"是否已确认无人"。
    ///
    /// [`Guess::Unknown`] 会把连续无人计数清零：宁可慢一点，也不要拿半瞎的摄像头判离座。
    pub fn note(&mut self, g: Guess, now: NaiveDateTime, confirm: u32) -> bool {
        self.checks += 1;
        match g {
            Guess::Present => {
                self.negatives = 0;
                self.absent = false;
                self.since = None;
                self.last_guess = Some("present");
            }
            Guess::Absent => {
                self.negatives += 1;
                self.last_guess = Some("absent");
                if self.negatives >= confirm.max(1) {
                    if !self.absent {
                        self.since = Some(now);
                    }
                    self.absent = true;
                }
            }
            Guess::Unknown(u) => {
                self.negatives = 0;
                self.absent = false;
                self.since = None;
                self.last_guess = Some(match u {
                    Unknown::Roi => "roi",
                    Unknown::Dark => "dark",
                });
            }
        }
        self.absent
    }

    pub fn is_absent(&self) -> bool {
        self.absent
    }

    pub fn since(&self) -> Option<NaiveDateTime> {
        self.since
    }
}

/// 摄像头线程与跟踪线程共享的在座状态。
pub struct Live {
    /// 跟踪线程请求抓一帧（键鼠空闲到设定秒数后置位）。
    want: AtomicBool,
    /// 标定抓拍请求的序号（设置页点「抓拍」）。
    snap_seq: AtomicUsize,
    snap_done: AtomicUsize,
    camera_on: AtomicBool,
    state: Mutex<LiveState>,
}

/// `parking_lot::Mutex`（与 tracker 一致，永不中毒）。
type Mutex<T> = parking_lot::Mutex<T>;

#[derive(Debug, Default)]
struct LiveState {
    track: Track,
    /// 上一帧每格亮度（算动静）。
    cells: Vec<u32>,
    feat: Feat,
    error: Option<String>,
    device: String,
    /// 现在是怎么拿到画面的（`640×480 NV12 → 自己转`），设置页直接显示，出问题一眼能看出用了哪条路。
    mode: String,
    frames: u64,
    updated: Option<Instant>,
    /// 连续没拍成的次数：放弃这一轮空闲检测用（见 [`Live::observe`]）。
    fails: u32,
    /// 最近一次标定抓拍：`(宽, 高, PNG 字节, 第几次抓拍请求)`。只在内存里，拍下一张时覆盖，关掉功能即清空。
    /// 带上序号是为了让 `presence_snapshot` 能认出「这是不是我这一帧」：否则上一张会冒充新的。
    shot: Option<(u32, u32, Vec<u8>, usize)>,
}

/// 设置页 / 诊断看到的在座检测状态。
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snap {
    /// 功能是否开着。
    pub enabled: bool,
    /// 摄像头当前是否打开（指示灯亮着）。
    pub camera_on: bool,
    /// 已确认无人。
    pub absent: bool,
    /// 连续无人帧数。
    pub negatives: u32,
    /// 抓拍总帧数。
    pub frames: u64,
    /// 最近一帧的肤色格占比 / 平均亮度 / 动静。
    pub score: f64,
    pub luma: f64,
    pub motion: f64,
    /// 最近一帧的结论：present / absent / roi / dark / 空 = 还没测过。
    pub guess: String,
    /// 确认无人已经持续多少秒（0 = 未确认）。
    pub absent_secs: i64,
    /// 距今多少秒没有新结果（None = 从未检测）。
    pub age_secs: Option<i64>,
    /// 摄像头不可用的原因（None = 正常）。
    pub error: Option<String>,
    pub device: String,
    /// 取帧路径（见 `Live::set_mode`）；空 = 还没成功打开过。
    pub mode: String,
}

impl Live {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            want: AtomicBool::new(false),
            snap_seq: AtomicUsize::new(0),
            snap_done: AtomicUsize::new(0),
            camera_on: AtomicBool::new(false),
            state: Mutex::new(LiveState::default()),
        })
    }

    /// 跟踪线程每秒调用。返回 `true` = 已确认标定区域无人，可以提前判离座。
    ///
    /// `blocked`：锁屏 / 暂停记录时不需要摄像头；`away`：已按原规则离座，不用再查。
    pub fn observe(&self, cfg: &Presence, idle_ms: u64, blocked: bool, away: bool) -> bool {
        if !cfg.is_enabled {
            self.want.store(false, Ordering::SeqCst);
            let mut st = self.state.lock();
            st.track = Track::default();
            st.fails = 0;
            return false;
        }
        // 空闲超过原版的 5 分钟：原规则自己会判离座，不必再占用摄像头。
        let need = cfg.idle_secs.max(5) as u64 * 1000;
        let want = !blocked && !away && idle_ms >= need && idle_ms < crate::session::AWAY_AFTER_MS;
        let mut st = self.state.lock();
        if want {
            // 按复查间隔节流：摄像头不必每秒都开一次，人不在时 `recheck_secs` 秒看一帧足够。
            let due = st
                .updated
                .map(|at| at.elapsed() >= Duration::from_secs(cfg.recheck_secs.max(5) as u64))
                .unwrap_or(true);
            // 连着 3 次都没拍成（被别的软件占用、驱动不给 RGB32）就放弃这一轮，退回原版规则，别再骚扰摄像头。
            if due && st.fails < 3 {
                self.want.store(true, Ordering::SeqCst);
            }
        } else {
            self.want.store(false, Ordering::SeqCst);
            // 人在用（或已按原规则离座）= 这一轮空闲结束，下次空闲重新计数。
            if !blocked && !away {
                st.fails = 0;
            }
        }
        if !st.track.is_absent() {
            return false;
        }
        // 结果过期（摄像头被打断 / 已关闭）就不再牵制统计。
        st.updated.is_some_and(|at| at.elapsed() < stale_after(cfg))
    }

    /// 摄像头线程：取走一次检测请求。
    pub fn take_want(&self) -> bool {
        self.want.swap(false, Ordering::SeqCst)
    }

    #[cfg(test)]
    pub fn want_pending(&self) -> bool {
        self.want.load(Ordering::SeqCst)
    }

    /// 设置页点「抓拍」：登记一次请求，返回它的序号（完成后 [`Live::snapshot_done_seq`] ≥ 序号）。
    pub fn request_snapshot(&self) -> usize {
        self.snap_seq.fetch_add(1, Ordering::SeqCst) + 1
    }

    pub fn snapshot_pending(&self) -> bool {
        self.snap_seq.load(Ordering::SeqCst) > self.snap_done.load(Ordering::SeqCst)
    }

    pub fn snapshot_finish(&self, seq: usize) {
        self.snap_done.fetch_max(seq, Ordering::SeqCst);
    }

    pub fn snapshot_done_seq(&self) -> usize {
        self.snap_done.load(Ordering::SeqCst)
    }

    pub fn snap_seq_load(&self) -> usize {
        self.snap_seq.load(Ordering::SeqCst)
    }

    pub fn set_camera_on(&self, on: bool) {
        self.camera_on.store(on, Ordering::SeqCst);
    }

    pub fn set_device(&self, name: &str) {
        self.state.lock().device = name.to_string();
    }

    /// 记录当前取帧路径（哪台设备最终以什么格式在跑）。
    pub fn set_mode(&self, mode: &str) {
        self.state.lock().mode = mode.to_string();
    }

    /// 记下这一帧给设置页画标定框用（内存里的缩略 PNG，**不写盘**）。`seq` = 这是第几次抓拍请求拍的。
    pub fn set_shot(&self, frame: &Frame, seq: usize) {
        let (w, h, rgba) = preview_rgba(frame, PREVIEW_W);
        let png = encode_png(w, h, &rgba);
        self.state.lock().shot = if png.is_empty() { None } else { Some((w, h, png, seq)) };
    }

    /// 取内存里的标定底图（下一次抓拍覆盖，功能关掉即清空）。
    pub fn shot(&self) -> Option<(u32, u32, Vec<u8>, usize)> {
        self.state.lock().shot.clone()
    }

    /// 丢掉内存里那张底图（设置页重开时先清一次，免得把旧的当新的）。
    pub fn clear_shot(&self) {
        self.state.lock().shot = None;
    }

    /// 记录一帧的判定（摄像头线程调用），返回是否已确认无人。
    pub fn note_frame(&self, cfg: &Presence, feat: Feat, cells: Vec<u32>, now: NaiveDateTime) -> bool {
        let g = guess(&feat, cfg.reference, cfg.absent_ratio());
        let mut st = self.state.lock();
        st.feat = feat;
        st.cells = cells;
        st.error = None;
        st.updated = Some(Instant::now());
        st.frames += 1;
        st.fails = 0;
        st.track.note(g, now, cfg.confirm)
    }

    /// 标定抓拍的那一帧也量一次占比（只更新显示值，不进入无人判定，也不刷新结论时效）。
    pub fn note_measure(&self, feat: Feat, cells: Vec<u32>) {
        let mut st = self.state.lock();
        st.feat = feat;
        st.cells = cells;
        st.error = None;
    }

    /// 摄像头 / 取帧失败：清空结论，原因写进状态。
    ///
    /// 同时把"最近一次尝试"记为当下，让 [`Live::observe`] 按复查间隔退避，不反复重开摄像头。
    pub fn note_error(&self, err: &str) {
        let mut st = self.state.lock();
        st.error = Some(err.to_string());
        st.fails += 1;
        st.track = Track::default();
        st.cells.clear();
        st.updated = Some(Instant::now());
    }

    /// 功能关掉 / 线程停止后作废结论。
    pub fn reset(&self) {
        let mut st = self.state.lock();
        st.track = Track::default();
        st.fails = 0;
        // 功能关掉 / 重启一轮：内存里的底图也一起丢，不在进程里留着照片。
        st.shot = None;
    }

    /// 供设置页 / 诊断读取的快照。
    pub fn snap(&self, cfg: &Presence) -> Snap {
        let st = self.state.lock();
        let now = Local::now().naive_local();
        Snap {
            enabled: cfg.is_enabled,
            camera_on: self.camera_on.load(Ordering::SeqCst),
            absent: st.track.is_absent(),
            negatives: st.track.negatives,
            frames: st.frames,
            score: round3(st.feat.score),
            luma: round1(st.feat.luma),
            motion: round1(st.feat.motion),
            guess: st.track.last_guess.unwrap_or("").to_string(),
            absent_secs: st.track.since.map(|s| (now - s).num_seconds()).unwrap_or(0),
            age_secs: st.updated.map(|at| at.elapsed().as_secs() as i64),
            error: st.error.clone(),
            device: st.device.clone(),
            mode: st.mode.clone(),
        }
    }

    /// 立刻请摄像头看一帧（设置页的「立即检测」），不等空闲到点。
    pub fn poke(&self) {
        self.want.store(true, Ordering::SeqCst);
    }

    /// 已完成的检测帧数（判断"立即检测"有没有跑完）。
    pub fn frames_load(&self) -> u64 {
        self.state.lock().frames
    }

    /// 上一帧的每格亮度（算动静用）。
    pub fn prev_cells(&self) -> Vec<u32> {
        self.state.lock().cells.clone()
    }
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

/// 摄像头线程：按请求抓帧判定、写标定快照、闲时关闭摄像头。
///
/// 由外壳在 `Presence.IsEnabled` 打开时启动（与网站统计服务同样的启停方式）。线程自己拥有 COM /
/// Media Foundation 对象，不跨线程传递；非 Windows 上线程起来只是空转（结论永远是"判不出来"）。
pub struct Watcher {
    stop: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl Watcher {
    pub fn start(shared: Arc<crate::tracker::Shared>) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let s2 = stop.clone();
        let handle = std::thread::Builder::new()
            .name("tai-presence".into())
            .spawn(move || {
                if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(shared, s2.clone()))).is_err() {
                    log::error!("presence watcher crashed, stopping");
                    s2.store(true, Ordering::SeqCst);
                }
            })
            .expect("spawn presence watcher");
        Self { stop, handle: Some(handle) }
    }

    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.stop();
    }
}

/// 轮询配置与请求的间隔（同时决定停止后最迟多久退出）。
const POLL: Duration = Duration::from_millis(300);

/// 一次拍照为了等自动对焦 / 自动曝光稳定，至少要看过几帧。
#[cfg(windows)]
const WARM_DISCARD: usize = 2;
/// 开着设备至少等这么久才取那一张（相当于手机拍照的对焦时间）。
#[cfg(windows)]
const WARM: Duration = Duration::from_millis(900);
/// 给设置页画标定框用的预览图最大宽度：标定框是按比例画的，图小一点更省内存与 IPC。
const PREVIEW_W: u32 = 640;

/// 摄像头线程：要判断的时候**拍一张就走**，绝不长时间占着设备。
///
/// 像手机拍照：开设备 → 丢掉热身帧（自动对焦、自动曝光需要时间）→ 取一张 → 立刻关掉。
/// 整个会话通常 1~2 秒，成功、失败或超时都在同一处 `Drop` 设备，指示灯随之熄灭，
/// 别的程序（微信、Teams、系统相机）随时能用这台摄像头。
/// 标定图也只在内存里编码，随命令返回给设置页，**磁盘上不留任何照片**。
fn run(shared: Arc<crate::tracker::Shared>, stop: Arc<AtomicBool>) {
    let live = shared.presence.clone();
    log::info!("presence watcher started");
    #[cfg(windows)]
    {
        crate::win::com_init();
        let mut cleaned = false;
        while !stop.load(Ordering::SeqCst) {
            std::thread::sleep(POLL);
            let cfg = shared.config.read().presence.clone();
            // 关掉调试落盘之后清一次遗留的图（`cleaned` 免得每 300ms 就 stat 一遍）。
            if !cfg.debug_frame && !cleaned {
                remove_debug_frame(&shared.data_dir);
                cleaned = true;
            } else if cfg.debug_frame {
                cleaned = false;
            }
            let want = live.take_want();
            // 本轮负责的是「此刻已经登记下的」那些请求；拍摄期间新按下的按钮由下一轮处理，
            // 免得一次抓拍被当成两次请求交差（设置页就会拿到上一张当新的）。
            let snap_seq = live.snap_seq_load();
            let snap = live.snapshot_done_seq() < snap_seq;
            if !cfg.is_enabled {
                live.reset();
                live.set_camera_on(false);
                if !cleaned {
                    remove_debug_frame(&shared.data_dir);
                    cleaned = true;
                }
                continue;
            }
            // 没人要结果就根本不碰设备：这是「不独占摄像头」的关键。
            if !want && !snap {
                continue;
            }
            let frame = capture(&cfg, &live, &stop);
            if let Some(frame) = frame {
                // 标定抓拍与空闲检测共用同一次测量：抓拍时也能看到当前占比，便于设参考值。
                let prev = live.prev_cells();
                let (feat, cells) = measure(&frame, &cfg, if prev.is_empty() { None } else { Some(&prev) });
                if snap {
                    live.note_measure(feat, cells.clone());
                    live.set_shot(&frame, snap_seq);
                    if cfg.debug_frame {
                        write_debug_frame(&shared.data_dir, &frame);
                    }
                }
                if want {
                    let absent = live.note_frame(&cfg, feat, cells, Local::now().naive_local());
                    log::debug!(
                        "presence frame: score {:.3}, luma {:.0}, motion {:.1} -> absent {absent}",
                        feat.score,
                        feat.luma,
                        feat.motion
                    );
                }
            }
            if snap {
                // 只结本轮这一号：新登记的请求继续等下一帧。
                live.snapshot_finish(snap_seq);
            }
        }
        live.set_camera_on(false);
    }
    #[cfg(not(windows))]
    {
        let _ = (live, shared);
        while !stop.load(Ordering::SeqCst) {
            std::thread::sleep(POLL);
        }
    }
    log::info!("presence watcher stopped");
}

/// 调试用（`Presence.DebugFrame` 开着才有）：把最近一次抓到的**完整尺寸**画面留在 `Data\Presence\last-frame.png`。
///
/// 只有这一张、每次覆盖、永远只有最新的一帧 —— 排查「判错了」时它比任何日志都直白。
/// 关掉开关或关掉功能就走 [`remove_debug_frame`] 删掉，不留在磁盘上。
pub fn debug_frame_path(data_dir: &std::path::Path) -> std::path::PathBuf {
    data_dir.join("Presence").join("last-frame.png")
}

/// 原子写：先写 `.tmp` 再改名，免得读的时候拿到半个文件。
fn write_debug_frame(data_dir: &std::path::Path, frame: &Frame) {
    let png = encode_png(frame.width, frame.height, &frame.rgba);
    if png.is_empty() {
        return;
    }
    let to = debug_frame_path(data_dir);
    let _ = std::fs::create_dir_all(to.parent().unwrap_or(data_dir));
    let tmp = to.with_extension("png.tmp");
    if std::fs::write(&tmp, &png).is_ok() && std::fs::rename(&tmp, &to).is_ok() {
        log::debug!("presence: 调试帧已写入 {}（{}×{}）", to.display(), frame.width, frame.height);
    } else {
        let _ = std::fs::remove_file(&tmp);
    }
}

/// 关掉功能 / 关掉开关：把留下的那张删掉。
pub fn remove_debug_frame(data_dir: &std::path::Path) {
    let p = debug_frame_path(data_dir);
    if p.exists() {
        let _ = std::fs::remove_file(&p);
        log::debug!("presence: 调试帧已删除");
    }
    let _ = std::fs::remove_dir(p.parent().unwrap_or(data_dir));
}

/// 拍一张：开设备 → 热身 → 留最后一帧 → 关设备。失败返回 `None`（原因已写进 [`Live`]）。
#[cfg(windows)]
fn capture(cfg: &Presence, live: &Live, stop: &AtomicBool) -> Option<Frame> {
    let t = crate::win::Target { link: cfg.device.clone(), index: cfg.device_index, format: cfg.format.clone(), max_w: cfg.max_w };
    let mut cam = match crate::win::Camera::open(&t) {
        Ok(c) => c,
        Err(e) => {
            log::warn!("presence: camera open failed: {e}");
            live.set_mode("");
            live.note_error(&e);
            return None;
        }
    };
    live.set_device(cam.device());
    live.set_mode(cam.mode());
    live.set_camera_on(true);
    // 硬超时：`KeepSecs` 现在表示「一次拍照最多允许开着设备多少秒」。再往上也不给：拍不成就该立刻松手，
    // 让别的程序能用这台摄像头（旧配置里的 45 秒按这个上限收敛）。
    let deadline = Instant::now() + Duration::from_secs(cfg.keep_secs.clamp(5, 12) as u64);
    let settled = Instant::now() + WARM;
    let mut got: Option<Frame> = None;
    let mut frames = 0usize;
    let mut err: Option<String> = None;
    loop {
        if stop.load(Ordering::SeqCst) {
            break;
        }
        match cam.frame() {
            Ok(Some(f)) => {
                frames += 1;
                got = Some(f);
                if frames > WARM_DISCARD && Instant::now() >= settled {
                    break;
                }
            }
            // 这一次没有画面（源还在缓冲）：稍等一下再试，不要空转。
            Ok(None) => std::thread::sleep(Duration::from_millis(30)),
            Err(e) => {
                log::warn!("presence: {e}");
                err = Some(e);
                break;
            }
        }
        if Instant::now() >= deadline {
            if err.is_none() {
                err = Some("摄像头响应超时（可能被别的程序占着）".into());
            }
            break;
        }
    }
    // 无论成功失败都在这里关掉设备（`Drop` 会 `Shutdown` 源并释放接口）。
    drop(cam);
    live.set_camera_on(false);
    if got.is_none() {
        live.set_mode("");
        live.note_error(&err.unwrap_or_else(|| "摄像头没有返回画面".to_string()));
    }
    got
}

/// 在内存里把 RGBA 编码成 PNG。**不落盘**：设置页的底图由命令直接返回字节。
fn encode_png(w: u32, h: u32, rgba: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(std::io::Cursor::new(&mut out), w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        if let Ok(mut buf) = enc.write_header() {
            let _ = buf.write_image_data(rgba);
        }
    }
    out
}

/// 最近邻缩小。标定框用的是比例坐标，所以预览图小一点不影响画框，但明显省内存。
fn preview_rgba(frame: &Frame, max_w: u32) -> (u32, u32, Vec<u8>) {
    let (w, h) = (frame.width.max(1), frame.height.max(1));
    let nw = (if max_w > 0 && w > max_w { max_w } else { w }).clamp(1, w);
    let nh = (((h as u64 * nw as u64) / w as u64).max(1) as u32).min(h);
    let mut out = vec![0u8; nw as usize * nh as usize * 4];
    for y in 0..nh as usize {
        let sy = (((y as u64 + 1) * h as u64 - 1) / nh as u64).min(h as u64 - 1) as usize;
        for x in 0..nw as usize {
            let sx = (((x as u64 + 1) * w as u64 - 1) / nw as u64).min(w as u64 - 1) as usize;
            let s = (sy * w as usize + sx) * 4;
            let d = (y * nw as usize + x) * 4;
            if s + 4 <= frame.rgba.len() {
                out[d..d + 4].copy_from_slice(&frame.rgba[s..s + 4]);
            }
        }
    }
    (nw, nh, out)
}

/// 一句话状态，写进日志与诊断信息（不含任何画面内容）。
pub fn summary(s: &Snap) -> String {
    if !s.enabled {
        return "presence off".to_string();
    }
    format!(
        "presence on (camera {}, frames {}, last {}, score {:.2}, error {})",
        if s.camera_on { "open" } else { "closed" },
        s.frames,
        if s.guess.is_empty() { "none" } else { &s.guess },
        s.score,
        s.error.as_deref().unwrap_or("none"),
    )
}

#[cfg(test)]
mod tests {

    /// 拍照给设置页的底图：按比例缩小、只在内存里编码成 PNG，宽高写在 IHDR 里能被读回。
    #[test]
    fn preview_is_scaled_and_encoded_in_memory() {
        let f = Frame::new(4, 2, vec![7u8; 4 * 4 * 2]).unwrap();
        let (w, h, px) = preview_rgba(&f, 2);
        assert_eq!((w, h), (2, 1), "按比例缩");
        assert_eq!(px.len(), 2 * 1 * 4);
        assert_eq!(&px[..4], &[7, 7, 7, 7]);
        let png = encode_png(w, h, &px);
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n", "要是 PNG");
        assert_eq!(&png[16..24], &[0, 0, 0, 2, 0, 0, 0, 1], "IHDR 里的宽高");
        let big = Frame::new(1280, 720, vec![3u8; 1280 * 720 * 4]).unwrap();
        let (bw, bh, _) = preview_rgba(&big, PREVIEW_W);
        assert_eq!((bw, bh), (PREVIEW_W, 360), "超过上限要缩，比例不变");
    }

    /// 照片不落地：底图只在 `Live` 里存着，功能关掉（`reset`）就必须没有；序号用来认「是不是我这一帧」。
    #[test]
    fn shot_stays_in_memory_and_dies_on_reset() {
        let live = Live::new();
        let f = Frame::new(2, 2, vec![9u8; 2 * 2 * 4]).unwrap();
        live.set_shot(&f, 7);
        let (w, h, png, seq) = live.shot().expect("抓拍后应有底图");
        assert_eq!((w, h, seq), (2, 2, 7), "底图要记住自己是第几次抓拍拍的");
        assert!(!png.is_empty());
        live.clear_shot();
        assert!(live.shot().is_none(), "clear_shot 之后要没有");
        live.set_shot(&f, 9);
        live.reset();
        assert!(live.shot().is_none(), "关掉功能不该在进程里留着照片");
    }
    use super::*;
    use chrono::NaiveDate;
    use crate::config::Roi;

    fn at(s: &str) -> NaiveDateTime {
        let (h, m, sec) = (s[0..2].parse::<u32>().unwrap(), s[3..5].parse::<u32>().unwrap(), s[6..8].parse::<u32>().unwrap());
        NaiveDate::from_ymd_opt(2026, 1, 5).unwrap().and_hms_opt(h, m, sec).unwrap()
    }

    fn solid(w: u32, h: u32, c: [u8; 3]) -> Frame {
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for _ in 0..(w * h) {
            rgba.extend_from_slice(&[c[0], c[1], c[2], 255]);
        }
        Frame::new(w, h, rgba).unwrap()
    }

    /// 左半边肤色、右半边白墙。
    fn half_skin(w: u32, h: u32) -> Frame {
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                let c = if x < w / 2 { [200u8, 160, 140] } else if y > h / 2 { [180, 180, 190] } else { [240, 240, 240] };
                rgba.extend_from_slice(&[c[0], c[1], c[2], 255]);
            }
        }
        Frame::new(w, h, rgba).unwrap()
    }

    /// 只给区域的配置（参考值 0 = 未标定，用内置默认值）。
    fn cfg(roi: (f64, f64, f64, f64)) -> Presence {
        cfgref(roi, 0.0)
    }

    /// 带标定参考值的配置：判无人的门槛 = 参考值 × 灵敏度。
    fn cfgref(roi: (f64, f64, f64, f64), reference: f64) -> Presence {
        Presence { roi: Roi::of(roi.0, roi.1, roi.2, roi.3), reference, ..Presence::default() }
    }

    #[test]
    fn frame_rejects_size_mismatch() {
        assert!(Frame::new(2, 2, vec![0u8; 16]).is_some());
        assert!(Frame::new(2, 2, vec![0u8; 15]).is_none());
        assert!(Frame::new(0, 2, vec![]).is_none());
    }

    #[test]
    fn skin_threshold_matches_expected_tones() {
        assert!(is_skin(200, 160, 140), "常见肤色");
        assert!(is_skin(150, 110, 95), "偏深肤色");
        assert!(!is_skin(250, 250, 250), "白纸");
        assert!(!is_skin(30, 60, 200), "蓝墙");
        assert!(!is_skin(20, 20, 20), "太暗");
        assert_eq!(luma_of(255, 255, 255), 255);
        assert_eq!(luma_of(0, 0, 0), 0);
    }

    #[test]
    fn too_small_roi_is_unknown() {
        let f = solid(64, 48, [200, 160, 140]);
        let (feat, cells) = measure(&f, &cfg((0.4, 0.4, 0.01, 0.01)), None);
        assert_eq!(feat.cells, 0);
        assert!(cells.is_empty());
        assert_eq!(guess(&feat, 0.0, DEFAULT_RATIO), Guess::Unknown(Unknown::Roi));
    }

    #[test]
    fn dark_frame_is_unknown() {
        let f = solid(320, 240, [4, 4, 4]);
        let (feat, _) = measure(&f, &cfg((0.0, 0.0, 1.0, 1.0)), None);
        assert!(feat.luma < DARK_LUMA, "{feat:?}");
        assert_eq!(guess(&feat, 0.2, DEFAULT_RATIO), Guess::Unknown(Unknown::Dark));
    }

    #[test]
    fn full_skin_roi_is_present() {
        let f = solid(320, 240, [200, 160, 140]);
        let (feat, cells) = measure(&f, &cfg((0.25, 0.1, 0.5, 0.7)), None);
        assert_eq!(feat.cells, GRID_X * GRID_Y);
        assert_eq!(feat.skin_cells, feat.cells, "全是肤色 → 占比 1.0");
        assert_eq!(cells.len(), GRID_X as usize * GRID_Y as usize);
        assert_eq!(guess(&feat, 0.9, DEFAULT_RATIO), Guess::Present);
    }

    #[test]
    fn empty_room_roi_is_absent_and_motion_keeps_present() {
        let room = solid(320, 240, [240, 240, 240]);
        let (feat, cells) = measure(&room, &cfg((0.25, 0.1, 0.5, 0.7)), None);
        assert_eq!(feat.skin_cells, 0, "白墙不算肤色");
        assert_eq!(guess(&feat, 0.3, DEFAULT_RATIO), Guess::Absent, "标定过（参考 0.3）→ 无人");
        assert_eq!(guess(&feat, 0.0, DEFAULT_RATIO), Guess::Absent, "没标定也用默认阈值");
        let brighter = {
            let mut f = room.clone();
            for p in f.rgba.iter_mut() {
                *p = p.saturating_add(40);
            }
            f
        };
        let (moved, _) = measure(&brighter, &cfg((0.25, 0.1, 0.5, 0.7)), Some(&cells));
        assert!(moved.motion > MOTION_PRESENT, "{}", moved.motion);
        assert_eq!(guess(&moved, 0.3, DEFAULT_RATIO), Guess::Present, "有动静一律算有人");
    }

    #[test]
    fn score_is_relative_to_the_calibrated_reference() {
        let f = half_skin(320, 240);
        let (feat, _) = measure(&f, &cfg((0.0, 0.0, 1.0, 1.0)), None);
        assert!(feat.score > 0.4 && feat.score < 0.6, "{feat:?}");
        // 标定值很高（脸占满区域）时，只占一半也算"不是本人坐在老位置"
        assert_eq!(guess(&feat, 0.95, DEFAULT_RATIO), Guess::Absent);
        // 标定值本来就低（人只占区域一小角）时，同样的 0.5 占比当然算有人
        assert_eq!(guess(&feat, 0.2, DEFAULT_RATIO), Guess::Present);
        // 灵敏度 ratio 越大（要求保留的占比越高）越容易判无人
        assert_eq!(guess(&feat, 0.8, 0.6), Guess::Present, "th 0.48");
        assert_eq!(guess(&feat, 0.8, 0.7), Guess::Absent, "th 0.56");
    }

    #[test]
    fn needs_consecutive_absent_frames() {
        let mut t = Track::default();
        assert!(!t.note(Guess::Absent, at("10:00:00"), 2));
        assert!(t.note(Guess::Absent, at("10:00:20"), 2));
        assert_eq!(t.since(), Some(at("10:00:20")));
        assert!(t.is_absent());
        // 有人 → 立刻取消
        assert!(!t.note(Guess::Present, at("10:00:40"), 2));
        assert!(!t.is_absent());
        assert_eq!(t.negatives, 0);
        // 看不清 → 计数清零，需要重新连续两次
        assert!(!t.note(Guess::Absent, at("10:01:00"), 2));
        assert!(!t.note(Guess::Unknown(Unknown::Dark), at("10:01:20"), 2));
        assert_eq!(t.last_guess, Some("dark"));
        assert!(!t.note(Guess::Absent, at("10:01:40"), 2));
        assert!(t.note(Guess::Absent, at("10:02:00"), 2));
        assert_eq!(t.checks, 7, "每一帧都计数");
    }

    #[test]
    fn observe_only_in_the_short_idle_window() {
        let live = Live::new();
        let c = Presence { is_enabled: true, ..cfgref((0.2, 0.1, 0.6, 0.8), 0.3) };
        assert!(!live.observe(&c, 10_000, false, false), "空闲不够：不请求");
        assert!(!live.want_pending());
        assert!(!live.observe(&c, 70_000, false, false));
        assert!(live.want_pending(), "空闲到点：请求一帧");
        // 超过 5 分钟：原规则接管
        live.take_want();
        assert!(!live.observe(&c, crate::session::AWAY_AFTER_MS + 1, false, false));
        assert!(!live.want_pending());
        // 锁屏 / 已离座：不请求
        assert!(!live.observe(&c, 70_000, true, false));
        assert!(!live.want_pending());
        assert!(!live.observe(&c, 70_000, false, true));
        assert!(!live.want_pending());
        // 功能关掉
        let off = Presence { is_enabled: false, ..c.clone() };
        assert!(!live.observe(&off, 70_000, false, false));
        assert!(!live.want_pending());
    }

    #[test]
    fn absent_needs_a_fresh_result() {
        let live = Live::new();
        let c = Presence { is_enabled: true, ..cfgref((0.2, 0.1, 0.6, 0.8), 0.3) };
        let room = solid(320, 240, [240, 240, 240]);
        let (feat, cells) = measure(&room, &c, None);
        live.note_frame(&c, feat, cells.clone(), at("10:00:00"));
        assert!(!live.observe(&c, 70_000, false, false), "一次无人还不够");
        let (feat, cells) = measure(&room, &c, Some(&cells));
        live.note_frame(&c, feat, cells, at("10:00:20"));
        assert!(live.observe(&c, 70_000, false, false), "连续两次 → 立刻算离座");
        let s = live.snap(&c);
        assert!(s.absent && s.negatives == 2 && s.guess == "absent" && s.error.is_none(), "{s:?}");
        assert_eq!(s.frames, 2);
        assert!(s.enabled && !s.camera_on);
        // 出错 → 结论作废
        live.note_error("摄像头被占用");
        assert!(!live.observe(&c, 70_000, false, false));
        assert_eq!(live.snap(&c).error.as_deref(), Some("摄像头被占用"));
    }

    #[test]
    fn snapshot_requests_are_counted() {
        let live = Live::new();
        assert!(!live.snapshot_pending());
        let seq = live.request_snapshot();
        assert_eq!(seq, 1);
        assert!(live.snapshot_pending());
        live.snapshot_finish(seq);
        assert!(!live.snapshot_pending());
        assert_eq!(live.snapshot_done_seq(), 1);
        assert_eq!(live.snap(&cfgref((0.0, 0.0, 1.0, 1.0), 0.0)).frames, 0, "标定抓拍不算检测帧");
    }

    #[test]
    fn summary_is_short_and_privacy_safe() {
        let live = Live::new();
        let c = cfgref((0.2, 0.1, 0.6, 0.8), 0.3);
        assert_eq!(summary(&live.snap(&c)), "presence off", "没开就一行 off");
        live.note_error("摄像头被占用");
        let on = Presence { is_enabled: true, ..c.clone() };
        let s = summary(&live.snap(&on));
        assert!(s.starts_with("presence on (camera closed, frames 0, last none, score 0.00, error 摄像头被占用"), "{s}");
    }
}
