//! Pure session state machine: turns a stream of observations (polled once a second)
//! into usage segments. No OS calls here, so every rule is unit-tested.
//!
//! Rules (fixing the C# version's known problems):
//! - A time gap between ticks (sleep/hibernate) ends the session at the last tick.
//! - Lock screen ends the session immediately (C# kept counting, issue #412).
//! - "Away" (no input for 5 min and no audio, or audio with no input for 2 h) ends the
//!   session at the moment of last input, so idle minutes are not counted.
//! - Long sessions are flushed every minute, so a crash loses at most a minute and the
//!   UI shows live numbers.
//! - Paused by the user: the session ends at the pause moment, nothing is recorded while
//!   paused, and resuming starts a fresh session.

use chrono::{Duration, NaiveDateTime};

pub const AWAY_AFTER_MS: u64 = 5 * 60 * 1000;
pub const AUDIO_AWAY_AFTER: i64 = 2 * 60 * 60;
pub const FLUSH_EVERY_SECS: i64 = 60;
/// A gap between ticks longer than this means the machine was suspended.
pub const SUSPEND_GAP_SECS: i64 = 15;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Observed {
    pub process: String,
    pub exe_path: String,
    /// Already decided by the filter + system-component check.
    pub trackable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Observation {
    pub now: NaiveDateTime,
    pub foreground: Option<Observed>,
    pub idle_ms: u64,
    pub locked: bool,
    /// Only meaningful when idle; the tracker may skip measuring otherwise.
    pub audio_playing: bool,
    /// Sleep watch enabled in settings.
    pub sleep_watch: bool,
    /// Recording paused by the user (runtime toggle).
    pub paused: bool,
    /// 摄像头在座检测已确认标定区域无人（见 [`crate::presence`]）：键鼠只空闲了一会儿也可以提前判离座。
    /// 关掉该功能或判不出来时永远是 false，统计规则与 2.0.0 完全一致。
    pub presence_absent: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Segment {
    pub process: String,
    pub exe_path: String,
    pub start: NaiveDateTime,
    pub seconds: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum State {
    Idle,
    Tracking,
    Away,
    Locked,
    /// Recording paused by the user.
    Paused,
    /// Ticks keep failing (set by the tracker, never by the engine); recording may be off until it recovers.
    Error,
}

#[derive(Debug, Clone)]
struct Current {
    process: String,
    exe_path: String,
    start: NaiveDateTime,
}

#[derive(Debug, Default)]
pub struct Engine {
    current: Option<Current>,
    last_tick: Option<NaiveDateTime>,
    away: bool,
    locked: bool,
    paused: bool,
    audio_since: Option<NaiveDateTime>,
    /// Start of the current Away / Locked / Paused stretch (the moment nothing is counted from), None while counting.
    asleep_since: Option<NaiveDateTime>,
    /// Suspend gap `(last tick, this tick)` detected by the latest [`Engine::tick`].
    gap: Option<(NaiveDateTime, NaiveDateTime)>,
}

impl Engine {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn state(&self) -> State {
        if self.paused {
            State::Paused
        } else if self.locked {
            State::Locked
        } else if self.away {
            State::Away
        } else if self.current.is_some() {
            State::Tracking
        } else {
            State::Idle
        }
    }

    pub fn current_process(&self) -> Option<&str> {
        self.current.as_ref().map(|c| c.process.as_str())
    }

    /// While Away / Locked / Paused: the moment counting stopped (away: the last input, so idle minutes before the
    /// away threshold are included). None while tracking or idle-active. Browser time inside it is not counted
    /// either (issue #326).
    pub fn asleep_since(&self) -> Option<NaiveDateTime> {
        self.asleep_since
    }

    /// Suspend gap `(last tick before, first tick after)` seen by the latest tick, if any.
    pub fn last_gap(&self) -> Option<(NaiveDateTime, NaiveDateTime)> {
        self.gap
    }

    /// Feed one observation; returns finished segments to record.
    pub fn tick(&mut self, o: &Observation) -> Vec<Segment> {
        let mut out = Vec::new();

        // 1. Suspend/resume: the clock jumped, close at the last tick we saw.
        self.gap = None;
        if let Some(last) = self.last_tick {
            if (o.now - last).num_seconds() > SUSPEND_GAP_SECS || o.now < last {
                self.close(last.min(o.now), &mut out);
                if o.now > last {
                    self.gap = Some((last, o.now));
                }
            }
        }
        self.last_tick = Some(o.now);

        // 2. Paused by the user: close at the pause moment, then record nothing. Away/lock
        //    state is reset so resuming starts a fresh session from the resume tick.
        if o.paused {
            self.close(o.now, &mut out);
            self.asleep_since.get_or_insert(o.now);
            self.paused = true;
            self.away = false;
            self.locked = false;
            self.audio_since = None;
            return out;
        }
        self.paused = false;

        // 3. Lock screen.
        if o.locked {
            self.close(o.now, &mut out);
            self.asleep_since.get_or_insert(o.now);
            self.locked = true;
            self.audio_since = None;
            return out;
        }
        self.locked = false;

        // 4. Away detection. The camera shortcut (presence_absent) lets the same rules run after a much shorter
        //    idle than AWAY_AFTER_MS; a confirmed absent person also wins over the "audio still playing" excuse.
        if o.sleep_watch && (o.idle_ms >= AWAY_AFTER_MS || o.presence_absent) {
            let audio_keeps = o.audio_playing && !o.presence_absent;
            let away_now = if audio_keeps {
                let since = *self.audio_since.get_or_insert(o.now);
                (o.now - since).num_seconds() >= AUDIO_AWAY_AFTER
            } else {
                self.audio_since = None;
                true
            };
            if away_now {
                if !self.away {
                    // Silent idle: drop the idle minutes. Audio for 2 h (C# rule): count up to now.
                    // `audio_keeps` (not raw `audio_playing`) so a camera-confirmed empty chair also cuts at the last input.
                    let end = if audio_keeps { o.now } else { o.now - Duration::milliseconds(o.idle_ms as i64) };
                    self.close(end, &mut out);
                    self.asleep_since.get_or_insert(end);
                    self.away = true;
                }
                return out;
            }
        } else {
            self.audio_since = None;
            if self.away {
                // Back from away: start fresh from now.
                self.away = false;
            }
        }
        if self.away {
            return out;
        }
        self.asleep_since = None;

        // 5. Foreground app changes.
        let fg = o.foreground.as_ref().filter(|f| f.trackable);
        match (&self.current, fg) {
            (Some(c), Some(f)) if c.process == f.process => {}
            (_, f) => {
                self.close(o.now, &mut out);
                if let Some(f) = f {
                    self.current = Some(Current { process: f.process.clone(), exe_path: f.exe_path.clone(), start: o.now });
                }
            }
        }

        // 6. Periodic flush of long sessions. While the user is silently idle (or the camera says the chair is
        //    empty), flush only up to the last input: if they turn out to be away, those minutes must not count.
        if let Some(c) = &mut self.current {
            let end = if o.sleep_watch && o.idle_ms >= FLUSH_EVERY_SECS as u64 * 1000 && (!o.audio_playing || o.presence_absent) {
                o.now - Duration::milliseconds(o.idle_ms as i64)
            } else {
                o.now
            };
            let secs = (end - c.start).num_seconds();
            if secs >= FLUSH_EVERY_SECS {
                out.push(Segment { process: c.process.clone(), exe_path: c.exe_path.clone(), start: c.start, seconds: secs });
                c.start = end;
            }
        }
        out
    }

    /// End everything now (app exit / tracking stopped).
    pub fn finish(&mut self, now: NaiveDateTime) -> Vec<Segment> {
        let mut out = Vec::new();
        self.close(now, &mut out);
        out
    }

    fn close(&mut self, end: NaiveDateTime, out: &mut Vec<Segment>) {
        if let Some(c) = self.current.take() {
            let secs = (end - c.start).num_seconds();
            if secs > 0 {
                out.push(Segment { process: c.process, exe_path: c.exe_path, start: c.start, seconds: secs });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(&format!("2026-01-05 {s}"), "%Y-%m-%d %H:%M:%S").unwrap()
    }

    fn obs(now: &str, app: Option<&str>) -> Observation {
        Observation {
            now: t(now),
            foreground: app.map(|a| Observed { process: a.into(), exe_path: format!(r"C:\{a}.exe"), trackable: true }),
            idle_ms: 0,
            locked: false,
            audio_playing: false,
            sleep_watch: true,
            paused: false,
            presence_absent: false,
        }
    }

    fn total(segs: &[Segment], app: &str) -> i64 {
        segs.iter().filter(|s| s.process == app).map(|s| s.seconds).sum()
    }

    /// Run a sequence of observations one second apart, collecting all segments.
    fn run(e: &mut Engine, from: &str, secs: i64, f: impl Fn(&mut Observation, i64)) -> Vec<Segment> {
        let mut out = Vec::new();
        for i in 0..secs {
            let mut o = obs(from, None);
            o.now += Duration::seconds(i);
            f(&mut o, i);
            out.extend(e.tick(&o));
        }
        out
    }

    #[test]
    fn switching_apps_closes_segments() {
        let mut e = Engine::new();
        assert!(e.tick(&obs("10:00:00", Some("a"))).is_empty());
        let s = e.tick(&obs("10:00:10", Some("b")));
        assert_eq!(s, vec![Segment { process: "a".into(), exe_path: r"C:\a.exe".into(), start: t("10:00:00"), seconds: 10 }]);
        assert_eq!(e.current_process(), Some("b"));
    }

    #[test]
    fn long_session_flushes_every_minute_without_losing_time() {
        let mut e = Engine::new();
        let mut segs = run(&mut e, "10:00:00", 150, |o, _| {
            o.foreground = Some(Observed { process: "a".into(), exe_path: "x".into(), trackable: true })
        });
        segs.extend(e.finish(t("10:02:30")));
        assert_eq!(total(&segs, "a"), 150);
        assert!(segs.len() >= 3);
    }

    #[test]
    fn untrackable_foreground_stops_counting() {
        let mut e = Engine::new();
        e.tick(&obs("10:00:00", Some("a")));
        let mut o = obs("10:00:05", Some("desktop"));
        o.foreground.as_mut().unwrap().trackable = false;
        let s = e.tick(&o);
        assert_eq!(total(&s, "a"), 5);
        assert_eq!(e.state(), State::Idle);
    }

    #[test]
    fn lock_screen_stops_and_unlock_resumes() {
        let mut e = Engine::new();
        let mut s = run(&mut e, "10:00:00", 20, |o, _| {
            o.foreground = Some(Observed { process: "a".into(), exe_path: "x".into(), trackable: true })
        });
        let mut o = obs("10:00:20", Some("a"));
        o.locked = true;
        s.extend(e.tick(&o));
        assert_eq!(total(&s, "a"), 20);
        assert_eq!(e.state(), State::Locked);
        // ticks while locked add nothing
        let mut o2 = obs("10:00:21", Some("a"));
        o2.locked = true;
        assert!(e.tick(&o2).is_empty());
        // unlock: new session starts at unlock time
        assert!(e.tick(&obs("10:00:22", Some("a"))).is_empty());
        let s = e.finish(t("10:00:32"));
        assert_eq!(total(&s, "a"), 10);
    }

    #[test]
    fn away_excludes_idle_minutes() {
        let mut e = Engine::new();
        e.tick(&obs("10:00:00", Some("a")));
        // At 10:10:00 the user has been idle since 10:04:00 (6 min).
        let mut o = obs("10:10:00", Some("a"));
        o.idle_ms = 6 * 60 * 1000;
        // feed intermediate ticks so it isn't treated as a suspend gap
        let mut segs = run(&mut e, "10:00:01", 599, |ob, i| {
            ob.foreground = Some(Observed { process: "a".into(), exe_path: "x".into(), trackable: true });
            // idle grows from 10:04:00 onwards
            let elapsed_since_4 = (i + 1) - 240;
            ob.idle_ms = if elapsed_since_4 > 0 { elapsed_since_4 as u64 * 1000 } else { 0 };
        });
        segs.extend(e.tick(&o));
        assert_eq!(e.state(), State::Away);
        // counted only 10:00:00 -> 10:04:00
        assert_eq!(total(&segs, "a"), 240);
        // input again: resumes from now
        e.tick(&obs("10:10:01", Some("a")));
        let s = e.finish(t("10:10:11"));
        assert_eq!(total(&s, "a"), 10);
    }

    /// Short idle (reading, under 5 min) counts in full, even across flush points.
    #[test]
    fn short_idle_still_counts() {
        let mut e = Engine::new();
        // active 0..60s, idle 60..240s (3 min), active again 240..300s
        let mut segs = run(&mut e, "10:00:00", 300, |o, i| {
            o.foreground = Some(Observed { process: "a".into(), exe_path: "x".into(), trackable: true });
            o.idle_ms = if (60..240).contains(&i) { ((i - 60) * 1000) as u64 } else { 0 };
        });
        segs.extend(e.finish(t("10:05:00")));
        assert_eq!(total(&segs, "a"), 300);
    }

    #[test]
    fn audio_keeps_session_alive_until_two_hours() {
        let mut e = Engine::new();
        e.tick(&obs("10:00:00", Some("video")));
        let mut o = obs("10:06:00", Some("video"));
        o.idle_ms = 6 * 60 * 1000;
        o.audio_playing = true;
        // avoid suspend detection by ticking each second
        let segs = run(&mut e, "10:00:01", 359, |ob, _| {
            ob.foreground = Some(Observed { process: "video".into(), exe_path: "x".into(), trackable: true })
        });
        assert!(segs.iter().all(|s| s.process == "video"));
        e.tick(&o);
        assert_eq!(e.state(), State::Tracking);
    }

    /// 摄像头确认无人 → 不必等满 5 分钟就离座，时间仍截到最后一次键鼠输入（2.0.1）。
    #[test]
    fn presence_absent_ends_the_session_early() {
        let mut e = Engine::new();
        let o = obs("10:00:00", Some("a"));
        e.tick(&o);
        // 2 分钟没碰键鼠，第 120 秒摄像头确认无人
        let mut segs = run(&mut e, "10:00:01", 119, |ob, i| {
            ob.foreground = Some(Observed { process: "a".into(), exe_path: "x".into(), trackable: true });
            ob.idle_ms = i as u64 * 1000;
        });
        assert_eq!(e.state(), State::Tracking, "没到 5 分钟也没标定结论时照常计时");
        let mut p = obs("10:02:00", Some("a"));
        p.idle_ms = 120_000;
        p.presence_absent = true;
        segs.extend(e.tick(&p));
        assert_eq!(e.state(), State::Away);
        // 和原版一样：空闲满一分钟之前那次 flush 已经落库，确认无人之后一分钟都不再增加。
        assert_eq!(total(&segs, "a"), 60, "只算到第一次 flush，剩下的空闲不算使用中");
        assert_eq!(e.asleep_since(), Some(t("10:00:00")), "离座从最后一次键鼠输入算起");
        // 回来了：从此刻重新开始
        e.tick(&obs("10:10:00", Some("a")));
        assert_eq!(e.state(), State::Tracking);
        let s = e.finish(t("10:10:30"));
        assert_eq!(total(&s, "a"), 30);
    }

    /// 摄像头判离座时，即使还有声音在放（音乐没关）也照样离座，且不会把空闲时间刷进数据库。
    #[test]
    fn presence_absent_beats_the_audio_excuse() {
        let mut e = Engine::new();
        e.tick(&obs("10:00:00", Some("music")));
        let mut segs = Vec::new();
        for i in 1..240 {
            let mut o = obs("10:00:00", Some("music"));
            o.now = t("10:00:00") + Duration::seconds(i);
            o.idle_ms = (i - 60).max(0) as u64 * 1000;
            o.audio_playing = true;
            o.presence_absent = i >= 180;
            segs.extend(e.tick(&o));
        }
        assert_eq!(e.state(), State::Away);
        // 有声规则每分钟刷一段到当前时刻，确认无人时已经写进去的最多多出一分钟（与原版同样的上限）
        assert_eq!(total(&segs, "music"), 120);
        assert_eq!(e.asleep_since(), Some(t("10:01:00")), "离座时刻仍是最后一次键鼠输入");
    }

    /// 功能关掉（presence_absent 永远 false）时，规则与 2.0.0 完全一致。
    #[test]
    fn without_presence_short_idle_keeps_counting() {
        let mut e = Engine::new();
        e.tick(&obs("10:00:00", Some("a")));
        let mut segs = run(&mut e, "10:00:01", 300, |o, i| {
            o.foreground = Some(Observed { process: "a".into(), exe_path: "x".into(), trackable: true });
            o.idle_ms = i as u64 * 1000;
            o.audio_playing = true;
        });
        assert_eq!(e.state(), State::Tracking, "没开功能时，5 分钟以内的空闲不改动任何判定");
        segs.extend(e.finish(t("10:05:00")));
        assert_eq!(total(&segs, "a"), 300);
    }

    #[test]
    fn sleep_watch_off_ignores_idle() {
        let mut e = Engine::new();
        e.tick(&obs("10:00:00", Some("a")));
        let mut o = obs("10:00:01", Some("a"));
        o.idle_ms = 60 * 60 * 1000;
        o.sleep_watch = false;
        e.tick(&o);
        assert_eq!(e.state(), State::Tracking);
    }

    #[test]
    fn suspend_gap_closes_at_last_tick() {
        let mut e = Engine::new();
        let mut s = run(&mut e, "10:00:00", 31, |o, _| {
            o.foreground = Some(Observed { process: "a".into(), exe_path: "x".into(), trackable: true })
        });
        // machine slept from 10:00:30 to 11:00:00
        s.extend(e.tick(&obs("11:00:00", Some("a"))));
        assert_eq!(total(&s, "a"), 30);
        let s = e.finish(t("11:00:05"));
        assert_eq!(total(&s, "a"), 5);
    }

    fn app_a(o: &mut Observation) {
        o.foreground = Some(Observed { process: "a".into(), exe_path: "x".into(), trackable: true });
    }

    #[test]
    fn pause_closes_at_pause_moment_and_records_nothing() {
        let mut e = Engine::new();
        // 10:00:00..10:01:29 tracked (one periodic flush at 10:01:00)
        let mut segs = run(&mut e, "10:00:00", 90, |o, _| app_a(o));
        // paused at 10:01:30: the open session closes exactly there
        let mut p = obs("10:01:30", Some("a"));
        p.paused = true;
        segs.extend(e.tick(&p));
        assert_eq!(total(&segs, "a"), 90);
        assert_eq!(e.state(), State::Paused);
        assert_eq!(e.current_process(), None);
        // 10 minutes paused, app in foreground, user active: nothing recorded
        let paused = run(&mut e, "10:01:31", 600, |o, _| {
            app_a(o);
            o.paused = true;
        });
        assert!(paused.is_empty());
        assert_eq!(e.state(), State::Paused);
        // finishing while paused writes nothing either (no double count)
        assert!(e.finish(t("10:11:31")).is_empty());
    }

    #[test]
    fn resume_starts_fresh_session() {
        let mut e = Engine::new();
        let mut segs = run(&mut e, "10:00:00", 30, |o, _| app_a(o));
        segs.extend(run(&mut e, "10:00:30", 120, |o, _| {
            app_a(o);
            o.paused = true;
        }));
        assert_eq!(total(&segs, "a"), 30);
        // resumed at 10:02:30, same app still in front: counts from the resume tick only
        let mut s = run(&mut e, "10:02:30", 20, |o, _| app_a(o));
        assert_eq!(e.state(), State::Tracking);
        assert_eq!(e.current_process(), Some("a"));
        s.extend(e.finish(t("10:02:50")));
        assert_eq!(total(&s, "a"), 20);
        assert_eq!(s[0].start, t("10:02:30"));
    }

    #[test]
    fn pause_wins_over_lock_and_away_and_resume_clears_them() {
        let mut e = Engine::new();
        e.tick(&obs("10:00:00", Some("a")));
        let mut o = obs("10:00:01", Some("a"));
        o.locked = true;
        o.paused = true;
        assert_eq!(total(&e.tick(&o), "a"), 1);
        assert_eq!(e.state(), State::Paused);
        // resume while the user has been idle for a while but under the away threshold
        let mut r = obs("10:00:02", Some("a"));
        r.idle_ms = 60_000;
        assert!(e.tick(&r).is_empty());
        assert_eq!(e.state(), State::Tracking);
        assert_eq!(total(&e.finish(t("10:00:12")), "a"), 10);
    }

    /// #326: the web side needs the moment counting stopped (away: the last input) and when it resumed.
    #[test]
    fn asleep_since_marks_away_lock_and_pause() {
        let mut e = Engine::new();
        e.tick(&obs("10:00:00", Some("a")));
        assert_eq!(e.asleep_since(), None);
        // away detected at 10:06:00 after 6 min without input -> stopped at 10:00:00
        let mut away = run(&mut e, "10:00:01", 359, |o, _| app_a(o));
        let mut o = obs("10:06:00", Some("a"));
        o.idle_ms = 6 * 60 * 1000;
        away.extend(e.tick(&o));
        assert_eq!(e.state(), State::Away);
        assert_eq!(e.asleep_since(), Some(t("10:00:00")));
        // still away: unchanged
        let mut o = obs("10:06:01", Some("a"));
        o.idle_ms = 6 * 60 * 1000 + 1000;
        e.tick(&o);
        assert_eq!(e.asleep_since(), Some(t("10:00:00")));
        // input again: counting resumes, no stretch
        e.tick(&obs("10:06:02", Some("a")));
        assert_eq!(e.state(), State::Tracking);
        assert_eq!(e.asleep_since(), None);
        // lock then pause keeps the earliest moment
        let mut l = obs("10:06:03", Some("a"));
        l.locked = true;
        e.tick(&l);
        assert_eq!(e.asleep_since(), Some(t("10:06:03")));
        let mut p = obs("10:06:04", Some("a"));
        p.paused = true;
        e.tick(&p);
        assert_eq!(e.state(), State::Paused);
        assert_eq!(e.asleep_since(), Some(t("10:06:03")));
        e.tick(&obs("10:06:05", Some("a")));
        assert_eq!(e.asleep_since(), None);
    }

    #[test]
    fn suspend_gap_is_reported_for_one_tick() {
        let mut e = Engine::new();
        run(&mut e, "10:00:00", 5, |o, _| app_a(o));
        assert_eq!(e.last_gap(), None);
        e.tick(&obs("11:00:00", Some("a")));
        assert_eq!(e.last_gap(), Some((t("10:00:04"), t("11:00:00"))));
        e.tick(&obs("11:00:01", Some("a")));
        assert_eq!(e.last_gap(), None);
    }

    #[test]
    fn pause_after_suspend_closes_at_last_tick() {
        let mut e = Engine::new();
        let mut s = run(&mut e, "10:00:00", 11, |o, _| app_a(o));
        // machine slept 10:00:10 -> 11:00:00, pause noticed on the first tick after waking
        let mut p = obs("11:00:00", Some("a"));
        p.paused = true;
        s.extend(e.tick(&p));
        assert_eq!(total(&s, "a"), 10);
        assert_eq!(e.state(), State::Paused);
    }
}
