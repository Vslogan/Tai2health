//! 摄像头在座检测的外壳部分：启停摄像头线程、给设置页提供状态 / 设备列表 / 标定抓拍与立即检测。
//!
//! 抓拍出来的那一帧**只走内存**：PNG 字节随命令直接返回给设置页画标定框，磁盘上不留任何照片。
//! 摄像头本身也是「拍一张就松手」的用法（见 `tai_core::presence`），所以不会独占设备。
//! 2.0.1–2.0.4 曾把标定图写进 `Data/Presence/calibrate.png`，这里顺手清掉遗留文件。

use std::path::PathBuf;
use std::sync::Arc;

use serde::Serialize;
use tai_core::presence::Snap;
use tai_core::tracker::Shared;
use tauri::{AppHandle, Manager, State};

use crate::AppState;

/// 等待摄像头线程干完活的时限。一次「拍照」= 开设备 + 对焦热身 + 取一张 + 关设备，
/// 正常 2~3 秒；给到 16 秒是为了覆盖设备慢的情况（线程侧的硬超时是 12 秒，见 `Presence.KeepSecs`）。
const WAIT_TICKS: u32 = 160;

fn wait_done(live: &Arc<tai_core::presence::Live>, seq: usize, ticks: u32) -> bool {
    for _ in 0..ticks {
        if live.snapshot_done_seq() >= seq {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    false
}

/// 标定抓拍的返回：底图字节（只在内存与 IPC 里，不落盘）+ 尺寸 + 当时的状态。
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    /// PNG 原始字节（serde 编成数字数组，前端 `Uint8Array.from()` 后转成 `data:` URL 画；
    /// 外壳的 CSP `img-src` 不含 `blob:`，用 object URL 会被挡掉）。
    pub png: Vec<u8>,
    /// 底图像素尺寸（已按比例缩到 640 宽以内，标定框用比例坐标所以不影响画框）。
    pub width: u32,
    pub height: u32,
    /// 这一帧标定区域的肤色格占比：坐在镜头前点一次「抓拍」即可当作参考值存下。
    pub score: f64,
    pub state: Snap,
}

/// `presence_state()`：设置页轮询的在座检测状态。
#[tauri::command]
pub fn presence_state(st: State<AppState>) -> Snap {
    let cfg = st.shared.config.read();
    st.shared.presence.snap(&cfg.presence)
}

/// 一种像素格式（设置页据此给出「强制格式」的可选项）。
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CamFormat {
    pub width: u32,
    pub height: u32,
    pub fourcc: String,
}

/// 一台摄像头：名字 + 稳定标识 + 支持的格式。
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CamDevice {
    pub index: usize,
    pub name: String,
    /// Media Foundation 的 symbolic link；存进配置的 `Presence.Device`。
    pub link: String,
    pub formats: Vec<CamFormat>,
}

/// `presence_devices()`：系统里的摄像头列表。
///
/// `formats = true`（默认）时会临时打开每台设备读它支持的格式，所以指示灯可能闪一下；
/// 只要名字的调用（旧前端）传 `false` 就是纯枚举。
#[tauri::command]
pub fn presence_devices(formats: Option<bool>) -> Vec<CamDevice> {
    let mut out = Vec::new();
    #[cfg(windows)]
    {
        for d in tai_core::win::camera_devices(formats.unwrap_or(true)) {
            out.push(CamDevice {
                index: d.index,
                name: d.name,
                link: d.link,
                formats: d.formats.into_iter().map(|f| CamFormat { width: f.width, height: f.height, fourcc: f.fourcc }).collect(),
            });
        }
    }
    #[cfg(not(windows))]
    {
        let _ = formats;
    }
    out
}

/// 老版本标定图的路径（2.0.5 起不再写盘，只用来清理遗留文件）。
fn snapshot_path(shared: &Shared) -> PathBuf {
    shared.data_dir.join("Presence").join("calibrate.png")
}

/// `presence_snapshot()`：现拍一张当标定底图（开设备 → 对焦 → 一张 → 关设备，最多等 16 秒）。
///
/// 先 `clear_shot()` 再登记请求，并且只认序号属于本次请求的那一帧：
/// 摄像头线程这一轮没拍成（被占用、驱动不给格式）就是错误，不会把上一次那张当新图交给界面。
#[tauri::command]
pub async fn presence_snapshot(app: AppHandle) -> Result<Snapshot, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let st = app.state::<AppState>();
        let cfg = st.shared.config.read();
        if !cfg.presence.is_enabled {
            return Err("请先打开「摄像头在座检测」再抓拍".to_string());
        }
        drop(cfg);
        ensure_running(&app);
        cleanup_legacy_shot(&st.shared);
        let live = st.shared.presence.clone();
        // 先把上一张丢掉，再登记请求：这样「拿到图」就等于「拿到了这一次新拍的图」，
        // 不会把上一次那张当新的显示出来（用户看到的就是画面不动的假象）。
        live.clear_shot();
        let seq = live.request_snapshot();
        let ok = wait_done(&live, seq, WAIT_TICKS);
        let shot = live.shot();
        let cfg = st.shared.config.read();
        let state = live.snap(&cfg.presence);
        drop(cfg);
        // 摄像头线程处理完会把这一轮的失败原因留在状态里（成功时 note_measure 会清掉）。
        if let Some(e) = state.error.clone() {
            return Err(e);
        }
        if !ok {
            return Err("摄像头没有响应：可能被其他软件占用，或这台机器没有可用摄像头".to_string());
        }
        // 底图从摄像头线程的内存里取，磁盘上从来没有这张图（`DebugFrame` 开着才另存一张完整的）。
        // 序号不够 = 这一帧不是为这次请求拍的（多半是设备打不开，摄像头线程直接收尾了）。
        let (w, h, png, shot_seq) = shot.unwrap_or((0, 0, Vec::new(), 0));
        if png.is_empty() || shot_seq < seq {
            return Err(match state.error {
                Some(_) => "这一帧没能生成底图，请再点一次「抓拍一帧」".to_string(),
                None if !ok => "摄像头没有响应：可能被其他软件占用，或这台机器没有可用摄像头".to_string(),
                None => "摄像头开起来了但没有回画面：换一台设备或点名一种像素格式再试".to_string(),
            });
        }
        Ok(Snapshot { png, width: w, height: h, score: state.score, state })
    })
    .await
    .map_err(|_| "抓拍失败".to_string())?
}

/// `presence_shot()`：内存里那张标定底图（可能为空）。设置页重新打开时先看有没有现成的，
/// 有就直接画出来 —— 不用再为「显示上次那张」开一次摄像头。
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Shot {
    pub png: Vec<u8>,
    pub width: u32,
    pub height: u32,
    /// 这张图之后摄像头线程有没有又量过新的帧（false = 数字是新的、画面是旧的）。
    pub stale: bool,
}

#[tauri::command]
pub fn presence_shot(st: tauri::State<AppState>) -> Shot {
    match st.shared.presence.shot() {
        Some((width, height, png, _)) => Shot { png, width, height, stale: false },
        None => Shot { png: Vec::new(), width: 0, height: 0, stale: true },
    }
}

/// `presence_check()`：立刻按当前标定区域测一帧（设置页的「立即检测」），返回新状态。
#[tauri::command]
pub async fn presence_check(app: AppHandle) -> Result<Snap, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let st = app.state::<AppState>();
        let cfg = st.shared.config.read();
        if !cfg.presence.is_enabled {
            return Err("请先打开「摄像头在座检测」".to_string());
        }
        drop(cfg);
        ensure_running(&app);
        let live = st.shared.presence.clone();
        let before = live.frames_load();
        live.poke();
        let mut done = false;
        for _ in 0..WAIT_TICKS {
            if live.frames_load() > before {
                done = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        let cfg = st.shared.config.read();
        let state = live.snap(&cfg.presence);
        drop(cfg);
        if !done {
            return Err(state.error.clone().unwrap_or_else(|| "摄像头没有响应，可能被其他软件占用".to_string()));
        }
        Ok(state)
    })
    .await
    .map_err(|_| "检测失败".to_string())?
}

/// 删掉历史版本写下的标定图：现在照片一律不落盘，已经存在的就属于「识别完成后没删掉的照片」，
/// 进设置页抓拍时顺手清掉（连目录都空了就一起删）。
fn cleanup_legacy_shot(shared: &Shared) {
    let path = snapshot_path(shared);
    if !path.exists() {
        return;
    }
    match std::fs::remove_file(&path) {
        Ok(()) => {
            log::info!("presence: removed legacy snapshot {}", path.display());
            // 目录空了就一起删，数据目录里不留下一个曾经放过照片的空壳。
            if let Some(dir) = path.parent() {
                if dir.read_dir().map_or(false, |mut it| it.next().is_none()) {
                    let _ = std::fs::remove_dir(dir);
                }
            }
        }
        Err(e) => log::warn!("presence: legacy snapshot {} not removed: {e}", path.display()),
    }
}

/// 抓拍 / 检测前确保摄像头线程在跑（开关刚打开、配置还没落盘的兜底）。
fn ensure_running(app: &AppHandle) {
    let st = app.state::<AppState>();
    let on = st.shared.config.read().presence.is_enabled;
    drop(st);
    apply(app, on);
}

/// 按开关启停摄像头线程（与 [`crate::apply_web_server`] 同样的做法）。返回是否处于运行状态。
///
/// 先把 `Option<Watcher>` 取出来再 join：`Watcher::stop` 要等线程收尾（最长一个轮询周期 + 关摄像头），
/// 期间不能一直握着 `AppState.presence` 的锁。
pub fn apply(app: &AppHandle, on: bool) -> bool {
    let st = app.state::<AppState>();
    let mut guard = st.presence.lock();
    if on {
        if guard.is_none() {
            *guard = Some(tai_core::presence::Watcher::start(st.shared.clone()));
            log::info!("presence watcher started");
        }
        return true;
    }
    let old = guard.take();
    drop(guard);
    if let Some(mut w) = old {
        w.stop();
        // 关掉功能就作废结论，避免下次打开时沿用旧的"无人"。
        st.shared.presence.reset();
        log::info!("presence watcher stopped");
    }
    false
}

/// 停止摄像头线程（退出时）。
pub fn shutdown(app: &AppHandle) {
    let st = app.state::<AppState>();
    let old = st.presence.lock().take();
    if let Some(mut w) = old {
        w.stop();
    }
}
