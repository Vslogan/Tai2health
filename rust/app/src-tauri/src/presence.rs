//! 摄像头在座检测的外壳部分：启停摄像头线程、给设置页提供状态 / 设备列表 / 标定抓拍与立即检测。
//!
//! 抓拍把一帧写进 `Data/Presence/calibrate.png`（由 `taiicon://` 协议读回，设置页据此画标定框）；
//! 除此之外任何画面都不落盘。功能关掉时摄像头线程根本不启动。

use std::path::PathBuf;
use std::sync::Arc;

use serde::Serialize;
use tai_core::presence::Snap;
use tai_core::tracker::Shared;
use tauri::{AppHandle, Manager, State};

use crate::AppState;

/// 等待摄像头线程干完活的时限（打开摄像头 + 两帧 + 写 PNG）。
const WAIT_TICKS: u32 = 90;

fn wait_done(live: &Arc<tai_core::presence::Live>, seq: usize, ticks: u32) -> bool {
    for _ in 0..ticks {
        if live.snapshot_done_seq() >= seq {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    false
}

/// 标定抓拍的返回：图片相对路径（给 `taiicon://` 用）+ 当时的状态。
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    /// `Presence\\calibrate.png`；前端用 `iconUrl` 之外的固定前缀拼 URL。
    pub file: String,
    /// 抓拍到的像素尺寸（0 = 还没成功过）。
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

fn snapshot_path(shared: &Shared) -> PathBuf {
    shared.data_dir.join("Presence").join("calibrate.png")
}

/// `presence_snapshot()`：抓一帧存成标定底图（阻塞到拍完，最多 9 秒）。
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
        let live = st.shared.presence.clone();
        let seq = live.request_snapshot();
        let ok = wait_done(&live, seq, WAIT_TICKS);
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
        let path = snapshot_path(&st.shared);
        let (w, h) = png_size(&path);
        if w == 0 || h == 0 {
            return Err("标定图没能写入，请检查数据目录是否可写".to_string());
        }
        Ok(Snapshot { file: "Presence/calibrate.png".into(), width: w, height: h, score: state.score, state })
    })
    .await
    .map_err(|_| "抓拍失败".to_string())?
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

/// PNG 的宽高（IHDR），读不到返回 (0,0)：设置页要据此换算标定框的像素比例。
fn png_size(path: &std::path::Path) -> (u32, u32) {
    let b = match std::fs::read(path) {
        Ok(b) if b.len() >= 24 => b,
        _ => return (0, 0),
    };
    if &b[..8] != b"\x89PNG\r\n\x1a\n" {
        return (0, 0);
    }
    let r = |o: usize| u32::from_be_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
    (r(16), r(20))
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
