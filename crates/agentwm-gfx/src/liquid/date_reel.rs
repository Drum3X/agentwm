//! `GlassDateReel` drum geometry, calendar math, per-reel physics, and 3D projection, ported 1:1
//! from `src/components/liquid-glass/glass-date-reel.tsx` and `engine.ts` of
//! github.com/bilalgursen/liquid-glass at ce60ac1, MIT.
//!
//! Note: `GlassDateReel` emits ZERO `Lens` objects (the band is a flat fill, not glass).

use std::collections::VecDeque;

pub use super::button::rubber_band;
use super::tokens::{Motion, Spring, cubic_bezier};

/// `DATE_REEL` geometry and motion constants (in logical px / rows / seconds).
pub mod params {
    use super::Motion;

    pub const ROW: f32 = 36.0;
    pub const ANGLE: f32 = 20.0 * std::f32::consts::PI / 180.0;
    pub const RADIUS: f32 = 3.36;
    pub const DEPTH: f32 = 4.0;
    pub const FADE: f32 = 1.5;

    pub const DRAG: f32 = 42.0;
    pub const FRICTION: f32 = 3.0;
    pub const SPRING: Motion = Motion {
        omega: 17.5,
        zeta: 1.04,
    };
    pub const SET: Motion = Motion {
        omega: 12.75,
        zeta: 1.04,
    };
    pub const STRETCH_LIMIT: f32 = 3.0;
    pub const STRETCH_RESISTANCE: f32 = 0.5;

    pub const WHEEL: f32 = 60.0;
    pub const WHEEL_SPRING: Motion = Motion {
        omega: 52.5,
        zeta: 1.18,
    };
    pub const WHEEL_IDLE_SNAP: f32 = 0.15;

    pub const STAGGER: f32 = 0.07;
    pub const INTRO: usize = 6;
    pub const REVEAL_DURATION: f32 = 0.36;
    pub const REVEAL_EASE: [f32; 4] = [0.22, 1.0, 0.36, 1.0];
    pub const REVEAL_TURN: f32 = 0.12;

    pub const SIDE: isize = 5;
    pub const NODES: usize = (SIDE as usize) * 2 + 1;
    pub const TAP_THRESHOLD: f32 = 4.0;
    pub const FLICK_WINDOW: f32 = 0.060;
    pub const FLICK_MIN_SPAN: f32 = 0.004;
    pub const FLICK_MIN_SPEED: f32 = 0.5;
    pub const FLICK_MAX_SAMPLES: usize = 8;
    pub const GLIDE_RATE_MIN: f32 = 1.0;
    pub const GLIDE_RATE_MAX: f32 = 8.0;
    pub const GLIDE_REST_EPS: f32 = 0.002;
    pub const KEY_PACE_WINDOW: f32 = 0.250;

    /// Drum pixel radius (`RADIUS * ROW = 120.96`).
    pub const R: f32 = RADIUS * ROW;
    /// Perspective distance (`DEPTH * R = 483.84`).
    pub const D: f32 = DEPTH * R;
    /// Total picker height (`2 * RADIUS * ROW = 241.92`).
    pub const HEIGHT: f32 = 2.0 * RADIUS * ROW;
    /// Top offset of the central selection band (`(HEIGHT - ROW) / 2 = 102.96`).
    pub const BAND_TOP: f32 = (HEIGHT - ROW) / 2.0;
}

/// Which segments the picker shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DateReelMode {
    #[default]
    DateTime,
    Date,
    Time,
}

/// Language for reel order, month names, day periods, and formatted readout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DateReelLocale {
    #[default]
    EnUs,
    TrTr,
}

/// 12-hour or 24-hour clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HourCycle {
    H12,
    H24,
}

/// Minutes between adjacent entries on the minute reel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MinuteStep {
    #[default]
    One = 1,
    Five = 5,
    Ten = 10,
    Fifteen = 15,
    Thirty = 30,
}

impl MinuteStep {
    pub fn as_i32(self) -> i32 {
        self as i32
    }
}

/// What a single reel column edits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SegmentKind {
    Month,
    Day,
    Year,
    Hour,
    Minute,
    DayPeriod,
}

/// Active motion mode of one reel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReelMotion {
    Rest,
    Drag,
    Glide,
    Spring,
    Wheel,
}

/// Keyboard input delivered to the focused reel column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DateReelKey {
    Left,
    Right,
    Up,
    Down,
    PageUp,
    PageDown,
    Home,
    End,
    Char(char),
}

/// One projected row of a reel drum.
#[derive(Debug, Clone, PartialEq)]
pub struct VisibleRow {
    pub index: i32,
    pub text: String,
    pub dy: f32,
    pub scale_x: f32,
    pub scale_y: f32,
    pub drum_alpha: f32,
    pub lens_alpha: f32,
}

/// Calendar date and time components.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct DateTimeParts {
    pub year: i32,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
}

/// Configuration for [`DateReel`].
#[derive(Debug, Clone, PartialEq)]
pub struct DateReelConfig {
    pub mode: DateReelMode,
    pub default_value: Option<String>,
    pub min: Option<String>,
    pub max: Option<String>,
    pub hour_cycle: Option<HourCycle>,
    pub locale: DateReelLocale,
    pub minute_step: MinuteStep,
    pub unavailable: Vec<String>,
    pub intro: bool,
    pub disabled: bool,
    pub read_only: bool,
}

impl Default for DateReelConfig {
    fn default() -> Self {
        Self {
            mode: DateReelMode::DateTime,
            default_value: None,
            min: None,
            max: None,
            hour_cycle: None,
            locale: DateReelLocale::EnUs,
            minute_step: MinuteStep::One,
            unavailable: Vec::new(),
            intro: true,
            disabled: false,
            read_only: false,
        }
    }
}

pub const fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

pub const fn days_in(year: i32, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

/// Sunday = 0 .. Saturday = 6 (Sakamoto's algorithm).
pub fn weekday_sun0(year: i32, month: u8, day: u8) -> u8 {
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let m = month.clamp(1, 12);
    let y = if m < 3 { year - 1 } else { year };
    (y + y / 4 - y / 100 + y / 400 + T[(m - 1) as usize] + day as i32).rem_euclid(7) as u8
}

/// Howard Hinnant's civil-from-days / days-from-civil for exact Gregorian day arithmetic.
fn days_from_civil(year: i32, month: u8, day: u8) -> i64 {
    let y = year as i64 - i64::from(month <= 2);
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let m = month as i64;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + day as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(z: i64) -> (i32, u8, u8) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let year = (y + i64::from(m <= 2)) as i32;
    (year, m as u8, d as u8)
}

pub fn add_days(year: i32, month: u8, day: u8, delta: i32) -> (i32, u8, u8) {
    civil_from_days(days_from_civil(year, month, day) + delta as i64)
}

pub fn to_12h(hour24: u8) -> (u8, u8) {
    let h = hour24 % 24;
    let h12 = if h % 12 == 0 { 12 } else { h % 12 };
    let period = u8::from(h >= 12);
    (h12, period)
}

pub fn to_24h(hour12: u8, day_period: u8) -> u8 {
    (hour12 % 12) + if day_period == 1 { 12 } else { 0 }
}

fn parse_date_part(s: &str) -> Option<(i32, u8, u8)> {
    let mut parts = s.split('-');
    let y: i32 = parts.next()?.parse().ok()?;
    let m: u8 = parts.next()?.parse().ok()?;
    let d: u8 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&m) {
        return None;
    }
    if d < 1 || d > days_in(y, m) {
        return None;
    }
    Some((y, m, d))
}

fn parse_time_part(s: &str) -> Option<(u8, u8)> {
    let mut parts = s.split(':');
    let h: u8 = parts.next()?.parse().ok()?;
    let min: u8 = parts.next()?.parse().ok()?;
    if let Some(sec) = parts.next() {
        let sec: u8 = sec.parse().ok()?;
        if sec > 59 || parts.next().is_some() {
            return None;
        }
    }
    if h > 23 || min > 59 {
        return None;
    }
    Some((h, min))
}

pub fn parse_iso(s: &str, mode: DateReelMode) -> Option<DateTimeParts> {
    let s = s.trim();
    match mode {
        DateReelMode::DateTime => {
            if let Some((date_s, time_s)) = s.split_once('T') {
                let (year, month, day) = parse_date_part(date_s)?;
                let (hour, minute) = parse_time_part(time_s)?;
                Some(DateTimeParts {
                    year,
                    month,
                    day,
                    hour,
                    minute,
                })
            } else {
                let (year, month, day) = parse_date_part(s)?;
                Some(DateTimeParts {
                    year,
                    month,
                    day,
                    hour: 0,
                    minute: 0,
                })
            }
        }
        DateReelMode::Date => {
            let date_s = s.split_once('T').map_or(s, |(d, _)| d);
            let (year, month, day) = parse_date_part(date_s)?;
            Some(DateTimeParts {
                year,
                month,
                day,
                hour: 0,
                minute: 0,
            })
        }
        DateReelMode::Time => {
            let time_s = s.split_once('T').map_or(s, |(_, t)| t);
            let (hour, minute) = parse_time_part(time_s)?;
            Some(DateTimeParts {
                year: 2000,
                month: 1,
                day: 1,
                hour,
                minute,
            })
        }
    }
}

fn parse_bound_iso(s: &str, mode: DateReelMode, is_max: bool) -> Option<DateTimeParts> {
    let s = s.trim();
    if mode == DateReelMode::DateTime
        && !s.contains('T')
        && let Some((year, month, day)) = parse_date_part(s)
    {
        return Some(DateTimeParts {
            year,
            month,
            day,
            hour: if is_max { 23 } else { 0 },
            minute: if is_max { 59 } else { 0 },
        });
    }
    parse_iso(s, mode)
}

pub fn format_iso(parts: DateTimeParts, mode: DateReelMode) -> String {
    match mode {
        DateReelMode::Date => format!("{:04}-{:02}-{:02}", parts.year, parts.month, parts.day),
        DateReelMode::Time => format!("{:02}:{:02}", parts.hour, parts.minute),
        DateReelMode::DateTime => format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}",
            parts.year, parts.month, parts.day, parts.hour, parts.minute
        ),
    }
}

fn now_utc_rounded(step: MinuteStep) -> DateTimeParts {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let step_i = step.as_i32() as i64;
    let total_mins = secs / 60;
    let min_in_hour = total_mins.rem_euclid(60);
    let rounded_min = ((min_in_hour as f32 / step_i as f32).round() as i64) * step_i;
    let carried_mins = (total_mins - min_in_hour) + rounded_min;
    let days = carried_mins.div_euclid(1440);
    let min_of_day = carried_mins.rem_euclid(1440);
    let (year, month, day) = civil_from_days(days);
    DateTimeParts {
        year,
        month,
        day,
        hour: (min_of_day / 60) as u8,
        minute: (min_of_day % 60) as u8,
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Spec {
    kind: SegmentKind,
    min: i32,
    count: usize,
    step: i32,
    cyclic: bool,
    two_digits: bool,
    locale: DateReelLocale,
}

impl Spec {
    fn index(&self, value: i32) -> i32 {
        ((value - self.min) as f32 / self.step as f32).round() as i32
    }

    fn clamp_index(&self, i: i32) -> i32 {
        let count = self.count as i32;
        if self.cyclic {
            i.rem_euclid(count)
        } else {
            i.clamp(0, count - 1)
        }
    }

    fn value_at(&self, i: i32) -> i32 {
        self.min + self.clamp_index(i) * self.step
    }

    fn label_value(&self, v: i32) -> String {
        match self.kind {
            SegmentKind::Month => {
                const EN: [&str; 12] = [
                    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov",
                    "Dec",
                ];
                const TR: [&str; 12] = [
                    "Oca", "Şub", "Mar", "Nis", "May", "Haz", "Tem", "Ağu", "Eyl", "Eki", "Kas",
                    "Ara",
                ];
                let idx = (v - 1).clamp(0, 11) as usize;
                match self.locale {
                    DateReelLocale::EnUs => EN[idx].into(),
                    DateReelLocale::TrTr => TR[idx].into(),
                }
            }
            SegmentKind::Year => v.to_string(),
            SegmentKind::DayPeriod => match self.locale {
                DateReelLocale::EnUs => if v == 0 { "AM" } else { "PM" }.into(),
                DateReelLocale::TrTr => if v == 0 { "ÖÖ" } else { "ÖS" }.into(),
            },
            SegmentKind::Day | SegmentKind::Hour | SegmentKind::Minute => {
                if self.two_digits {
                    format!("{v:02}")
                } else {
                    v.to_string()
                }
            }
        }
    }

    fn label_at(&self, i: i32) -> String {
        self.label_value(self.value_at(i))
    }
}

fn spec_for(
    kind: SegmentKind,
    locale: DateReelLocale,
    hour_cycle: HourCycle,
    step: MinuteStep,
    years: (i32, i32),
    parts: DateTimeParts,
) -> Spec {
    match kind {
        SegmentKind::Month => Spec {
            kind,
            min: 1,
            count: 12,
            step: 1,
            cyclic: true,
            two_digits: false,
            locale,
        },
        SegmentKind::Day => Spec {
            kind,
            min: 1,
            count: days_in(parts.year, parts.month) as usize,
            step: 1,
            cyclic: true,
            two_digits: false,
            locale,
        },
        SegmentKind::Year => Spec {
            kind,
            min: years.0,
            count: (years.1 - years.0 + 1).max(1) as usize,
            step: 1,
            cyclic: false,
            two_digits: false,
            locale,
        },
        SegmentKind::Hour => match hour_cycle {
            HourCycle::H12 => Spec {
                kind,
                min: 1,
                count: 12,
                step: 1,
                cyclic: true,
                two_digits: false,
                locale,
            },
            HourCycle::H24 => Spec {
                kind,
                min: 0,
                count: 24,
                step: 1,
                cyclic: true,
                two_digits: true,
                locale,
            },
        },
        SegmentKind::Minute => {
            let s = step.as_i32();
            Spec {
                kind,
                min: 0,
                count: (59 / s) as usize + 1,
                step: s,
                cyclic: true,
                two_digits: true,
                locale,
            }
        }
        SegmentKind::DayPeriod => Spec {
            kind,
            min: 0,
            count: 2,
            step: 1,
            cyclic: false,
            two_digits: false,
            locale,
        },
    }
}

#[derive(Debug, Clone)]
struct DragState {
    y0: f32,
    pos0: f32,
    samples: VecDeque<(f32, f32)>,
    moved: f32,
}

#[derive(Debug, Clone)]
struct Reel {
    spec: Spec,
    pos: f32,
    target: i32,
    value: i32,
    motion: ReelMotion,
    spring: Spring,
    pace: Motion,
    rate: f32,
    wait: f32,
    commit: bool,
    wheel_target: f32,
    wheel_idle: f32,
    drag: Option<DragState>,
}

/// Pure Rust state and physics engine for `GlassDateReel`.
#[derive(Debug, Clone)]
pub struct DateReel {
    config: DateReelConfig,
    hour_cycle: HourCycle,
    years: (i32, i32),
    parts: DateTimeParts,
    value: String,
    committed_value: Option<String>,
    reels: Vec<Reel>,
    clock: f32,
    key_at: f32,
    intro_elapsed: f32,
    intro_playing: bool,
    digit_buf: String,
    digit_col: Option<usize>,
    digit_at: f32,
    pub reduced_motion: bool,
}

impl DateReel {
    pub fn new(config: DateReelConfig) -> Self {
        let now = now_utc_rounded(config.minute_step);
        Self::with_now(config, now)
    }

    pub fn with_now(config: DateReelConfig, now: DateTimeParts) -> Self {
        let hour_cycle = config.hour_cycle.unwrap_or(match config.locale {
            DateReelLocale::EnUs => HourCycle::H12,
            DateReelLocale::TrTr => HourCycle::H24,
        });
        let min_year = config
            .min
            .as_deref()
            .and_then(|s| s.get(..4)?.parse::<i32>().ok())
            .unwrap_or(now.year - 100);
        let max_year = config
            .max
            .as_deref()
            .and_then(|s| s.get(..4)?.parse::<i32>().ok())
            .unwrap_or(now.year + 20)
            .max(min_year);
        let years = (min_year, max_year);

        let parts = config
            .default_value
            .as_deref()
            .and_then(|s| parse_iso(s, config.mode))
            .unwrap_or(now);
        let value = format_iso(parts, config.mode);

        let mut kinds = Vec::with_capacity(6);
        match config.mode {
            DateReelMode::DateTime | DateReelMode::Date => match config.locale {
                DateReelLocale::EnUs => {
                    kinds.push(SegmentKind::Month);
                    kinds.push(SegmentKind::Day);
                    kinds.push(SegmentKind::Year);
                }
                DateReelLocale::TrTr => {
                    kinds.push(SegmentKind::Day);
                    kinds.push(SegmentKind::Month);
                    kinds.push(SegmentKind::Year);
                }
            },
            DateReelMode::Time => {}
        }
        if matches!(config.mode, DateReelMode::DateTime | DateReelMode::Time) {
            kinds.push(SegmentKind::Hour);
            kinds.push(SegmentKind::Minute);
            if hour_cycle == HourCycle::H12 {
                kinds.push(SegmentKind::DayPeriod);
            }
        }

        let mut reels = Vec::with_capacity(kinds.len());
        for (order, &kind) in kinds.iter().enumerate() {
            let spec = spec_for(
                kind,
                config.locale,
                hour_cycle,
                config.minute_step,
                years,
                parts,
            );
            let seg_val = Self::part_value(kind, parts, hour_cycle);
            let raw = spec.index(seg_val);
            let at = if spec.cyclic {
                raw
            } else {
                raw.clamp(0, spec.count as i32 - 1)
            };
            let mut reel = Reel {
                spec,
                pos: at as f32,
                target: at,
                value: seg_val,
                motion: ReelMotion::Rest,
                spring: Spring::at(at as f32),
                pace: params::SPRING,
                rate: params::FRICTION,
                wait: 0.0,
                commit: false,
                wheel_target: at as f32,
                wheel_idle: 0.0,
                drag: None,
            };
            if config.intro {
                let mut from = at - params::INTRO as i32 - order as i32;
                if !reel.spec.cyclic && from < 0 {
                    let count = reel.spec.count as i32;
                    let fwd = at + params::INTRO as i32 + order as i32;
                    from = if fwd < count {
                        fwd
                    } else if at == 0 {
                        (count - 1).min(1)
                    } else {
                        0
                    };
                }
                reel.pos = from as f32;
                reel.motion = ReelMotion::Glide;
                reel.rate = params::FRICTION;
                reel.wait = order as f32 * params::STAGGER + params::REVEAL_TURN;
                reel.commit = false;
            }
            reels.push(reel);
        }

        let intro_playing = config.intro;
        Self {
            config,
            hour_cycle,
            years,
            parts,
            value,
            committed_value: None,
            reels,
            clock: 0.0,
            key_at: f32::NEG_INFINITY,
            intro_elapsed: 0.0,
            intro_playing,
            digit_buf: String::new(),
            digit_col: None,
            digit_at: f32::NEG_INFINITY,
            reduced_motion: false,
        }
    }

    fn part_value(kind: SegmentKind, parts: DateTimeParts, hour_cycle: HourCycle) -> i32 {
        match kind {
            SegmentKind::Month => parts.month as i32,
            SegmentKind::Day => parts.day as i32,
            SegmentKind::Year => parts.year,
            SegmentKind::Hour => match hour_cycle {
                HourCycle::H12 => to_12h(parts.hour).0 as i32,
                HourCycle::H24 => parts.hour as i32,
            },
            SegmentKind::Minute => parts.minute as i32,
            SegmentKind::DayPeriod => to_12h(parts.hour).1 as i32,
        }
    }

    pub fn config(&self) -> &DateReelConfig {
        &self.config
    }

    pub fn column_count(&self) -> usize {
        self.reels.len()
    }

    pub fn segment_kind(&self, col: usize) -> Option<SegmentKind> {
        self.reels.get(col).map(|r| r.spec.kind)
    }

    pub fn column_index(&self, kind: SegmentKind) -> Option<usize> {
        self.reels.iter().position(|r| r.spec.kind == kind)
    }

    /// Up to 400 labels for `col`, used to measure the widest entry at 18px weight 500 `tnum`.
    pub fn measure_labels(&self, col: usize) -> Vec<String> {
        let Some(reel) = self.reels.get(col) else {
            return Vec::new();
        };
        let n = reel.spec.count.min(400);
        (0..n).map(|i| reel.spec.label_at(i as i32)).collect()
    }

    pub fn value(&self) -> &str {
        &self.value
    }

    pub fn committed_value(&self) -> Option<&str> {
        self.committed_value.as_deref()
    }

    pub fn parts(&self) -> DateTimeParts {
        self.parts
    }

    pub fn reel_pos(&self, col: usize) -> Option<f32> {
        self.reels.get(col).map(|r| r.pos)
    }

    pub fn reel_target(&self, col: usize) -> Option<i32> {
        self.reels.get(col).map(|r| r.target)
    }

    pub fn reel_motion(&self, col: usize) -> Option<ReelMotion> {
        self.reels.get(col).map(|r| r.motion)
    }

    pub fn is_moving(&self) -> bool {
        self.intro_playing
            || self
                .reels
                .iter()
                .any(|r| !matches!(r.motion, ReelMotion::Rest | ReelMotion::Drag))
    }

    pub fn intro_alpha(&self, col: usize) -> f32 {
        if !self.intro_playing {
            return 1.0;
        }
        let delay = col as f32 * params::STAGGER;
        let t = ((self.intro_elapsed - delay) / params::REVEAL_DURATION).clamp(0.0, 1.0);
        let [x1, y1, x2, y2] = params::REVEAL_EASE;
        cubic_bezier(x1, y1, x2, y2, t)
    }

    pub fn is_invalid(&self) -> bool {
        if let Some(min_s) = self.config.min.as_deref()
            && let Some(min_p) = parse_bound_iso(min_s, self.config.mode, false)
            && self.parts < min_p
        {
            return true;
        }
        if let Some(max_s) = self.config.max.as_deref()
            && let Some(max_p) = parse_bound_iso(max_s, self.config.mode, true)
            && self.parts > max_p
        {
            return true;
        }
        if self.config.mode != DateReelMode::Time && !self.config.unavailable.is_empty() {
            let d = format!(
                "{:04}-{:02}-{:02}",
                self.parts.year, self.parts.month, self.parts.day
            );
            if self.config.unavailable.iter().any(|u| u == &d) {
                return true;
            }
        }
        false
    }

    /// Formats the settled (or current) value in the picker's locale, returning `None` until the
    /// user or controller commits a value.
    pub fn formatted_readout(&self) -> Option<String> {
        let committed = self.committed_value.as_deref()?;
        let p = parse_iso(committed, self.config.mode).unwrap_or(self.parts);
        Some(Self::format_parts(
            p,
            self.config.mode,
            self.config.locale,
            self.hour_cycle,
        ))
    }

    pub fn format_parts(
        p: DateTimeParts,
        mode: DateReelMode,
        locale: DateReelLocale,
        hour_cycle: HourCycle,
    ) -> String {
        const EN_MONTHS: [&str; 12] = [
            "January",
            "February",
            "March",
            "April",
            "May",
            "June",
            "July",
            "August",
            "September",
            "October",
            "November",
            "December",
        ];
        const TR_MONTHS: [&str; 12] = [
            "Ocak", "Şubat", "Mart", "Nisan", "Mayıs", "Haziran", "Temmuz", "Ağustos", "Eylül",
            "Ekim", "Kasım", "Aralık",
        ];
        const EN_DAYS: [&str; 7] = [
            "Sunday",
            "Monday",
            "Tuesday",
            "Wednesday",
            "Thursday",
            "Friday",
            "Saturday",
        ];
        const TR_DAYS: [&str; 7] = [
            "Pazar",
            "Pazartesi",
            "Salı",
            "Çarşamba",
            "Perşembe",
            "Cuma",
            "Cumartesi",
        ];
        let wday = weekday_sun0(p.year, p.month, p.day) as usize;
        let m_idx = (p.month.clamp(1, 12) - 1) as usize;
        match locale {
            DateReelLocale::EnUs => {
                let time = match hour_cycle {
                    HourCycle::H12 => {
                        let (h12, period) = to_12h(p.hour);
                        let ap = if period == 0 { "AM" } else { "PM" };
                        format!("{h12}:{:02} {ap}", p.minute)
                    }
                    HourCycle::H24 => format!("{:02}:{:02}", p.hour, p.minute),
                };
                match mode {
                    DateReelMode::DateTime => {
                        format!(
                            "{}, {} {} at {time}",
                            EN_DAYS[wday], EN_MONTHS[m_idx], p.day
                        )
                    }
                    DateReelMode::Date => {
                        format!(
                            "{}, {} {}, {}",
                            EN_DAYS[wday], EN_MONTHS[m_idx], p.day, p.year
                        )
                    }
                    DateReelMode::Time => time,
                }
            }
            DateReelLocale::TrTr => {
                let time = match hour_cycle {
                    HourCycle::H24 => format!("{:02}:{:02}", p.hour, p.minute),
                    HourCycle::H12 => {
                        let (h12, period) = to_12h(p.hour);
                        let ap = if period == 0 { "ÖÖ" } else { "ÖS" };
                        format!("{h12:02}:{:02} {ap}", p.minute)
                    }
                };
                match mode {
                    DateReelMode::DateTime => {
                        format!("{} {} {} {time}", p.day, TR_MONTHS[m_idx], TR_DAYS[wday])
                    }
                    DateReelMode::Date => {
                        format!(
                            "{} {} {} {}",
                            p.day, TR_MONTHS[m_idx], p.year, TR_DAYS[wday]
                        )
                    }
                    DateReelMode::Time => time,
                }
            }
        }
    }

    fn land(spec: &Spec, at: f32) -> i32 {
        let i = at.round() as i32;
        if spec.cyclic {
            i
        } else {
            i.clamp(0, spec.count as i32 - 1)
        }
    }

    fn settle_reel(
        reel: &mut Reel,
        target: i32,
        commit: bool,
        wait: f32,
        pace: Motion,
        reduced_motion: bool,
    ) {
        reel.target = target;
        reel.pace = pace;
        reel.commit = commit;
        reel.wait = if reduced_motion { 0.0 } else { wait };
        reel.motion = ReelMotion::Spring;
        reel.spring.x = reel.pos;
    }

    /// Sets the value externally (controller / preset button). Returns `true` if valid ISO.
    pub fn set_value(&mut self, iso: &str) -> bool {
        let Some(next) = parse_iso(iso, self.config.mode) else {
            return false;
        };
        let pace = if self.clock - self.key_at < params::KEY_PACE_WINDOW {
            params::SPRING
        } else {
            params::SET
        };
        self.apply_parts(next, pace, true);
        true
    }

    fn apply_parts(&mut self, mut next: DateTimeParts, pace: Motion, mark_committed: bool) {
        next.day = next.day.min(days_in(next.year, next.month));
        self.parts = next;
        self.value = format_iso(next, self.config.mode);
        if mark_committed {
            self.committed_value = Some(self.value.clone());
        }
        let mut order = 0usize;
        for reel in &mut self.reels {
            let new_spec = spec_for(
                reel.spec.kind,
                self.config.locale,
                self.hour_cycle,
                self.config.minute_step,
                self.years,
                next,
            );
            let s_val = Self::part_value(reel.spec.kind, next, self.hour_cycle);
            if reel.spec != new_spec {
                let resting = reel.motion == ReelMotion::Rest;
                reel.spec = new_spec;
                if resting {
                    let at = reel.spec.index(s_val);
                    let at = if reel.spec.cyclic {
                        at
                    } else {
                        at.clamp(0, reel.spec.count as i32 - 1)
                    };
                    reel.pos = at as f32;
                    reel.target = at;
                    reel.spring.x = at as f32;
                    reel.value = s_val;
                    continue;
                }
            }
            let want = if reel.spec.cyclic {
                reel.spec.index(s_val)
            } else {
                reel.spec.index(s_val).clamp(0, reel.spec.count as i32 - 1)
            };
            let current = if reel.spec.cyclic {
                reel.target.rem_euclid(reel.spec.count as i32)
            } else {
                reel.target
            };
            reel.value = s_val;
            if want == current || reel.motion == ReelMotion::Drag {
                continue;
            }
            let to = if reel.spec.cyclic {
                let n = reel.spec.count as i32;
                let mut d = (want - current).rem_euclid(n);
                if d > n / 2 {
                    d -= n;
                }
                reel.target + d
            } else {
                want
            };
            Self::settle_reel(
                reel,
                to,
                false,
                order as f32 * params::STAGGER,
                pace,
                self.reduced_motion,
            );
            order += 1;
        }
    }

    fn commit_segment(&mut self, kind: SegmentKind, new_val: i32, pace: Motion) {
        let mut next = self.parts;
        match kind {
            SegmentKind::Month => {
                next.month = new_val.clamp(1, 12) as u8;
                next.day = next.day.min(days_in(next.year, next.month));
            }
            SegmentKind::Day => {
                next.day = new_val.clamp(1, days_in(next.year, next.month) as i32) as u8;
            }
            SegmentKind::Year => {
                next.year = new_val;
                next.day = next.day.min(days_in(next.year, next.month));
            }
            SegmentKind::Hour => match self.hour_cycle {
                HourCycle::H12 => {
                    let (_, period) = to_12h(next.hour);
                    next.hour = to_24h(new_val.clamp(1, 12) as u8, period);
                }
                HourCycle::H24 => {
                    next.hour = new_val.clamp(0, 23) as u8;
                }
            },
            SegmentKind::Minute => {
                next.minute = new_val.clamp(0, 59) as u8;
            }
            SegmentKind::DayPeriod => {
                let (h12, _) = to_12h(next.hour);
                next.hour = to_24h(h12, new_val.clamp(0, 1) as u8);
            }
        }
        self.apply_parts(next, pace, true);
    }

    fn rest_reel(&mut self, idx: usize) -> bool {
        let commit_info = {
            let reel = &mut self.reels[idx];
            reel.motion = ReelMotion::Rest;
            reel.spring.v = 0.0;
            if reel.spec.cyclic {
                let wrapped = reel.target.rem_euclid(reel.spec.count as i32);
                reel.pos += (wrapped - reel.target) as f32;
                reel.target = wrapped;
            }
            reel.spring.x = reel.pos;
            if reel.commit {
                reel.commit = false;
                let v = reel.spec.value_at(reel.target);
                if v != reel.value {
                    reel.value = v;
                    Some((reel.spec.kind, v))
                } else {
                    None
                }
            } else {
                None
            }
        };
        if let Some((kind, v)) = commit_info {
            self.commit_segment(kind, v, params::SET);
        }
        false
    }

    /// Advances physics and intro fade by `dt` seconds. Returns `true` while any reel is active.
    pub fn step(&mut self, dt: f32) -> bool {
        let dt = dt.clamp(0.0, 0.05);
        self.clock += dt;
        let mut moving = false;

        if self.intro_playing {
            self.intro_elapsed += dt;
            let reveal_end = self.reels.len().saturating_sub(1) as f32 * params::STAGGER
                + params::REVEAL_DURATION;
            if self.intro_elapsed < reveal_end && !self.reduced_motion {
                moving = true;
            }
        }

        for idx in 0..self.reels.len() {
            let reel = &mut self.reels[idx];
            if matches!(reel.motion, ReelMotion::Rest | ReelMotion::Drag) {
                continue;
            }
            if reel.wait > 0.0 {
                reel.wait -= dt;
                moving = true;
                continue;
            }
            if self.reduced_motion {
                reel.pos = reel.target as f32;
                self.rest_reel(idx);
                moving = true;
                continue;
            }
            match reel.motion {
                ReelMotion::Glide => {
                    let target = reel.target as f32;
                    let left = (target - reel.pos) * (-reel.rate * dt).exp();
                    reel.pos = target - left;
                    reel.spring.v = reel.rate * left;
                    if left.abs() < params::GLIDE_REST_EPS {
                        reel.pos = target;
                        self.rest_reel(idx);
                    }
                    moving = true;
                }
                ReelMotion::Wheel => {
                    reel.wheel_idle += dt;
                    if reel.wheel_idle > params::WHEEL_IDLE_SNAP {
                        reel.wheel_target = Self::land(&reel.spec, reel.wheel_target) as f32;
                    }
                    let m = reel
                        .spring
                        .step(reel.wheel_target, params::WHEEL_SPRING, dt);
                    reel.pos = reel.spring.x;
                    if !m && reel.wheel_idle > params::WHEEL_IDLE_SNAP {
                        reel.target = reel.wheel_target.round() as i32;
                        self.rest_reel(idx);
                    }
                    moving = true;
                }
                ReelMotion::Spring => {
                    let m = reel.spring.step(reel.target as f32, reel.pace, dt);
                    reel.pos = reel.spring.x;
                    if !m {
                        self.rest_reel(idx);
                    }
                    // Matches `moving || !this.rest(reel)` so the landing commit renders immediately.
                    moving = true;
                }
                ReelMotion::Rest | ReelMotion::Drag => {}
            }
        }

        if self.intro_playing && !moving {
            self.intro_playing = false;
        }
        moving
    }

    pub fn pointer_down(&mut self, col: usize, y: f32) -> bool {
        if self.config.disabled || self.config.read_only {
            return false;
        }
        let Some(reel) = self.reels.get_mut(col) else {
            return false;
        };
        self.intro_playing = false;
        reel.motion = ReelMotion::Drag;
        reel.wait = 0.0;
        let mut samples = VecDeque::with_capacity(params::FLICK_MAX_SAMPLES);
        samples.push_back((self.clock, y));
        reel.drag = Some(DragState {
            y0: y,
            pos0: reel.pos,
            samples,
            moved: 0.0,
        });
        true
    }

    pub fn pointer_move(&mut self, col: usize, y: f32) -> bool {
        let Some(reel) = self.reels.get_mut(col) else {
            return false;
        };
        let Some(drag) = reel.drag.as_mut() else {
            return false;
        };
        drag.moved = drag.moved.max((y - drag.y0).abs());
        drag.samples.push_back((self.clock, y));
        while drag.samples.len() > params::FLICK_MAX_SAMPLES {
            drag.samples.pop_front();
        }
        let raw = drag.pos0 - (y - drag.y0) / params::DRAG;
        let last = (reel.spec.count - 1) as f32;
        reel.pos = if reel.spec.cyclic {
            raw
        } else if raw < 0.0 {
            -rubber_band(-raw, params::STRETCH_LIMIT, params::STRETCH_RESISTANCE)
        } else if raw > last {
            last + rubber_band(
                raw - last,
                params::STRETCH_LIMIT,
                params::STRETCH_RESISTANCE,
            )
        } else {
            raw
        };
        true
    }

    pub fn pointer_up(
        &mut self,
        col: usize,
        y: f32,
        col_top: f32,
        col_height: f32,
        is_cancel: bool,
    ) -> bool {
        let Some(reel) = self.reels.get_mut(col) else {
            return false;
        };
        let Some(drag) = reel.drag.take() else {
            return false;
        };

        if !is_cancel && drag.moved < params::TAP_THRESHOLD {
            let y_norm = ((y - (col_top + col_height / 2.0)) / params::R).clamp(-1.0, 1.0);
            let rows = y_norm.asin() / params::ANGLE;
            let target = Self::land(&reel.spec, reel.pos + rows);
            Self::settle_reel(reel, target, true, 0.0, params::SPRING, self.reduced_motion);
            return true;
        }

        let recent: Vec<(f32, f32)> = drag
            .samples
            .iter()
            .copied()
            .filter(|&(t, _)| self.clock - t < params::FLICK_WINDOW)
            .collect();
        let v = if let (Some(&(t0, y0)), Some(&(t1, y1))) = (recent.first(), recent.last()) {
            let span = t1 - t0;
            if span > params::FLICK_MIN_SPAN {
                -((y1 - y0) / params::DRAG) / span
            } else {
                0.0
            }
        } else {
            0.0
        };
        reel.spring.v = v;
        let past = !reel.spec.cyclic && (reel.pos < 0.0 || reel.pos > (reel.spec.count - 1) as f32);
        if !past && v.abs() > params::FLICK_MIN_SPEED {
            let target = Self::land(&reel.spec, reel.pos + v / params::FRICTION);
            let denom = target as f32 - reel.pos;
            let rate = if denom.abs() > 1e-6 { v / denom } else { 0.0 };
            if rate > params::GLIDE_RATE_MIN && rate < params::GLIDE_RATE_MAX {
                reel.target = target;
                reel.rate = rate;
                reel.motion = ReelMotion::Glide;
                reel.commit = true;
                reel.wait = 0.0;
                return true;
            }
            Self::settle_reel(reel, target, true, 0.0, params::SPRING, self.reduced_motion);
            reel.spring.v = v;
            return true;
        }

        let target = Self::land(&reel.spec, reel.pos);
        Self::settle_reel(reel, target, true, 0.0, params::SPRING, self.reduced_motion);
        true
    }

    /// Turns column `col` by a vertical wheel delta `dy` (60 px = 1 row).
    ///
    /// Discrete mouse-wheel notches (`discrete == true`) advance immediately by integer rows on
    /// [`params::SPRING`] so each notch moves cleanly by 1 entry without a delayed snap hop;
    /// continuous touchpad scroll (`discrete == false`) glides smoothly on [`params::WHEEL_SPRING`]
    /// and snaps after [`params::WHEEL_IDLE_SNAP`].
    pub fn wheel(&mut self, col: usize, dy: f32, discrete: bool) -> bool {
        if self.config.disabled || self.config.read_only || dy == 0.0 {
            return false;
        }
        let Some(reel) = self.reels.get_mut(col) else {
            return false;
        };
        self.intro_playing = false;
        if discrete {
            let raw = dy / params::WHEEL;
            let mut step = raw.round() as i32;
            if step == 0 {
                step = dy.signum() as i32;
            }
            let base = match reel.motion {
                ReelMotion::Rest | ReelMotion::Spring => reel.target,
                _ => Self::land(&reel.spec, reel.pos),
            };
            let to = Self::land(&reel.spec, (base + step) as f32);
            Self::settle_reel(reel, to, true, 0.0, params::SPRING, self.reduced_motion);
            return true;
        }
        if reel.motion != ReelMotion::Wheel {
            reel.wheel_target = if reel.motion == ReelMotion::Rest {
                reel.target as f32
            } else {
                reel.pos
            };
            reel.spring.x = reel.pos;
        }
        reel.motion = ReelMotion::Wheel;
        reel.commit = true;
        reel.wait = 0.0;
        reel.wheel_idle = 0.0;
        reel.wheel_target += dy / params::WHEEL;
        if !reel.spec.cyclic {
            reel.wheel_target = reel.wheel_target.clamp(0.0, (reel.spec.count - 1) as f32);
        }
        true
    }

    /// Snaps any pending typed minute to the nearest `minute_step` when leaving a column or blurring.
    pub fn snap_minute_on_blur(&mut self) -> bool {
        self.digit_buf.clear();
        self.digit_col = None;
        let step = self.config.minute_step.as_i32();
        if step <= 1 || self.parts.minute as i32 % step == 0 {
            return false;
        }
        let Some(idx) = self.column_index(SegmentKind::Minute) else {
            return false;
        };
        let snapped = {
            let reel = &self.reels[idx];
            reel.spec
                .value_at(reel.spec.index(self.parts.minute as i32))
        };
        self.commit_segment(SegmentKind::Minute, snapped, params::SPRING);
        true
    }

    /// Handles a keyboard event on `focused_col`. Returns `(handled, next_col)`.
    pub fn key(&mut self, focused_col: usize, key: DateReelKey) -> (bool, usize) {
        self.key_at = self.clock;
        match key {
            DateReelKey::Left => {
                if focused_col > 0 {
                    self.snap_minute_on_blur();
                    return (true, focused_col - 1);
                }
                return (false, focused_col);
            }
            DateReelKey::Right => {
                if focused_col + 1 < self.reels.len() {
                    self.snap_minute_on_blur();
                    return (true, focused_col + 1);
                }
                return (false, focused_col);
            }
            _ => {}
        }
        if self.config.disabled || self.config.read_only {
            return (false, focused_col);
        }
        let Some(reel) = self.reels.get(focused_col) else {
            return (false, focused_col);
        };
        let spec = reel.spec.clone();
        let cur_val = Self::part_value(spec.kind, self.parts, self.hour_cycle);
        let at = spec.index(cur_val);

        let next_idx: Option<i32> = match key {
            DateReelKey::Up => match spec.kind {
                SegmentKind::Year | SegmentKind::DayPeriod => {
                    Some((at - 1).clamp(0, spec.count as i32 - 1))
                }
                _ => Some(at - 1),
            },
            DateReelKey::Down => match spec.kind {
                SegmentKind::Year | SegmentKind::DayPeriod => {
                    Some((at + 1).clamp(0, spec.count as i32 - 1))
                }
                _ => Some(at + 1),
            },
            DateReelKey::PageUp => match spec.kind {
                SegmentKind::Year => Some((at - 5).clamp(0, spec.count as i32 - 1)),
                SegmentKind::DayPeriod => Some(0),
                _ => Some(at - 3),
            },
            DateReelKey::PageDown => match spec.kind {
                SegmentKind::Year => Some((at + 5).clamp(0, spec.count as i32 - 1)),
                SegmentKind::DayPeriod => Some(1),
                _ => Some(at + 3),
            },
            DateReelKey::Home => Some(0),
            DateReelKey::End => Some(spec.count as i32 - 1),
            DateReelKey::Char(c) if spec.kind == SegmentKind::DayPeriod => match c {
                'a' | 'A' => Some(0),
                'p' | 'P' => Some(1),
                _ => None,
            },
            DateReelKey::Char(c) if c.is_ascii_digit() => {
                return (self.handle_digit(focused_col, &spec, c), focused_col);
            }
            _ => None,
        };

        if let Some(to) = next_idx {
            self.digit_buf.clear();
            self.digit_col = None;
            let val = spec.value_at(to);
            self.intro_playing = false;
            self.commit_segment(spec.kind, val, params::SPRING);
            return (true, focused_col);
        }
        (false, focused_col)
    }

    fn handle_digit(&mut self, col: usize, spec: &Spec, c: char) -> bool {
        if self.digit_col != Some(col) || self.clock - self.digit_at > 1.0 {
            self.digit_buf.clear();
        }
        self.digit_col = Some(col);
        self.digit_at = self.clock;
        self.digit_buf.push(c);

        if spec.kind == SegmentKind::Year {
            if self.digit_buf.len() > 4 {
                self.digit_buf = c.to_string();
            }
            if self.digit_buf.len() == 4
                && let Ok(y) = self.digit_buf.parse::<i32>()
            {
                let clamped = y.clamp(self.years.0, self.years.1);
                self.digit_buf.clear();
                self.intro_playing = false;
                self.commit_segment(SegmentKind::Year, clamped, params::SPRING);
                return true;
            }
            return true;
        }

        let (min_v, max_v) = match spec.kind {
            SegmentKind::Month => (1, 12),
            SegmentKind::Day => (1, days_in(self.parts.year, self.parts.month) as i32),
            SegmentKind::Hour => match self.hour_cycle {
                HourCycle::H12 => (1, 12),
                HourCycle::H24 => (0, 23),
            },
            SegmentKind::Minute => (0, 59),
            _ => return false,
        };

        let mut parsed = self.digit_buf.parse::<i32>().unwrap_or(0);
        if self.digit_buf.len() > 2 || parsed > max_v {
            self.digit_buf = c.to_string();
            parsed = self.digit_buf.parse::<i32>().unwrap_or(0);
        }
        if parsed >= min_v && parsed <= max_v {
            self.intro_playing = false;
            self.commit_segment(spec.kind, parsed, params::SPRING);
            if parsed * 10 > max_v || self.digit_buf.len() >= 2 {
                self.digit_buf.clear();
            }
            return true;
        }
        true
    }

    /// 3D drum projection for all currently visible rows of column `col`.
    pub fn visible_rows(&self, col: usize) -> Vec<VisibleRow> {
        let Some(reel) = self.reels.get(col) else {
            return Vec::new();
        };
        let mut out = Vec::with_capacity(params::NODES);
        let base = reel.pos.round() as i32;
        for k in -params::SIDE..=params::SIDE {
            let i = base + k as i32;
            let inside = reel.spec.cyclic || (i >= 0 && (i as usize) < reel.spec.count);
            if !inside {
                continue;
            }
            let off = i as f32 - reel.pos;
            let theta = off * params::ANGLE;
            if theta.abs() >= std::f32::consts::FRAC_PI_2 - 1e-3 {
                continue;
            }
            let cos_t = theta.cos();
            let sin_t = theta.sin();
            let p = params::D / (params::D + params::R * (1.0 - cos_t));
            out.push(VisibleRow {
                index: i,
                text: reel.spec.label_at(i),
                dy: params::R * sin_t,
                scale_x: p,
                scale_y: p * cos_t,
                drum_alpha: cos_t.powf(params::FADE),
                lens_alpha: 1.0,
            });
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixed_now() -> DateTimeParts {
        DateTimeParts {
            year: 2026,
            month: 12,
            day: 17,
            hour: 9,
            minute: 0,
        }
    }

    #[test]
    fn constants_match_kit() {
        assert_eq!(params::ROW, 36.0);
        assert!((params::R - 120.96).abs() < 1e-4);
        assert!((params::D - 483.84).abs() < 1e-4);
        assert!((params::HEIGHT - 241.92).abs() < 1e-4);
        assert!((params::BAND_TOP - 102.96).abs() < 1e-4);
        assert_eq!(params::FADE, 1.5);
        assert_eq!(params::DRAG, 42.0);
        assert_eq!(params::FRICTION, 3.0);
        assert_eq!(params::NODES, 11);
    }

    #[test]
    fn calendar_math_and_iso_roundtrip() {
        assert!(is_leap_year(2024));
        assert!(!is_leap_year(1900));
        assert!(is_leap_year(2000));
        assert_eq!(days_in(2024, 2), 29);
        assert_eq!(days_in(2026, 2), 28);
        assert_eq!(days_in(2026, 12), 31);
        assert_eq!(weekday_sun0(2026, 12, 18), 5); // Friday
        assert_eq!(weekday_sun0(2026, 12, 21), 1); // Monday
        assert_eq!(add_days(2026, 12, 31, 1), (2027, 1, 1));
        assert_eq!(add_days(2024, 2, 28, 2), (2024, 3, 1));

        let iso = "2026-12-18T09:05";
        let p = parse_iso(iso, DateReelMode::DateTime).unwrap();
        assert_eq!(format_iso(p, DateReelMode::DateTime), iso);
        assert_eq!(format_iso(p, DateReelMode::Date), "2026-12-18");
        assert_eq!(format_iso(p, DateReelMode::Time), "09:05");

        assert_eq!(to_12h(0), (12, 0));
        assert_eq!(to_12h(12), (12, 1));
        assert_eq!(to_12h(15), (3, 1));
        assert_eq!(to_24h(12, 0), 0);
        assert_eq!(to_24h(12, 1), 12);
        assert_eq!(to_24h(3, 1), 15);
    }

    #[test]
    fn columns_and_formatted_readouts_match_locales() {
        let en = DateReel::with_now(
            DateReelConfig {
                default_value: Some("2026-12-18T09:00".into()),
                intro: false,
                ..Default::default()
            },
            fixed_now(),
        );
        assert_eq!(en.column_count(), 6);
        assert_eq!(en.segment_kind(0), Some(SegmentKind::Month));
        assert_eq!(en.segment_kind(5), Some(SegmentKind::DayPeriod));
        assert_eq!(en.formatted_readout(), None);

        let mut en_set = en.clone();
        assert!(en_set.set_value("2026-12-18T09:00"));
        assert_eq!(
            en_set.formatted_readout().as_deref(),
            Some("Friday, December 18 at 9:00 AM")
        );

        let mut tr = DateReel::with_now(
            DateReelConfig {
                locale: DateReelLocale::TrTr,
                default_value: Some("2026-12-18T09:00".into()),
                intro: false,
                ..Default::default()
            },
            fixed_now(),
        );
        assert_eq!(tr.column_count(), 5);
        assert_eq!(tr.segment_kind(0), Some(SegmentKind::Day));
        assert_eq!(tr.segment_kind(1), Some(SegmentKind::Month));
        assert!(tr.set_value("2026-12-18T09:00"));
        assert_eq!(
            tr.formatted_readout().as_deref(),
            Some("18 Aralık Cuma 09:00")
        );
    }

    #[test]
    fn intro_starts_offset_and_settles_without_committing() {
        let mut r = DateReel::with_now(
            DateReelConfig {
                default_value: Some("2026-12-18T09:00".into()),
                intro: true,
                ..Default::default()
            },
            fixed_now(),
        );
        assert!(r.is_moving());
        assert!(r.intro_alpha(0) < 0.01);
        for _ in 0..300 {
            if !r.step(1.0 / 60.0) {
                break;
            }
        }
        assert!(!r.is_moving());
        assert!((r.intro_alpha(5) - 1.0).abs() < 1e-4);
        assert_eq!(r.committed_value(), None);
        assert_eq!(r.value(), "2026-12-18T09:00");
    }

    #[test]
    fn drag_flick_tap_wheel_and_rubber_band() {
        let mut r = DateReel::with_now(
            DateReelConfig {
                default_value: Some("2026-12-18T09:00".into()),
                minute_step: MinuteStep::Five,
                intro: false,
                ..Default::default()
            },
            fixed_now(),
        );

        // Tap 1 row below center on Month (col 0) -> Jan (next month).
        let tap_y = params::HEIGHT / 2.0 + params::R * params::ANGLE.sin();
        assert!(r.pointer_down(0, tap_y));
        assert!(r.pointer_up(0, tap_y, 0.0, params::HEIGHT, false));
        for _ in 0..180 {
            if !r.step(1.0 / 60.0) {
                break;
            }
        }
        assert_eq!(r.parts().month, 1);
        assert_eq!(r.committed_value(), Some("2026-01-18T09:00"));

        // Drag non-cyclic Year (col 2) past its upper bound -> rubberBand resists past max.
        let max_idx = (r.years.1 - r.years.0) as f32;
        assert!(r.set_value("2046-01-18T09:00"));
        for _ in 0..180 {
            if !r.step(1.0 / 60.0) {
                break;
            }
        }
        assert!(r.pointer_down(2, 120.0));
        assert!(r.pointer_move(2, 120.0 - 420.0)); // +10 rows past max
        let pos = r.reel_pos(2).unwrap();
        assert!(pos > max_idx && pos < max_idx + params::STRETCH_LIMIT);
        assert!(r.pointer_up(2, 120.0 - 420.0, 0.0, params::HEIGHT, false));
        for _ in 0..240 {
            if !r.step(1.0 / 60.0) {
                break;
            }
        }
        assert_eq!(r.parts().year, 2046);

        // Discrete wheel notch on Minute (col 4): +60px = exactly +1 row (+5 minutes) via Spring.
        assert!(r.wheel(4, 60.0, true));
        assert_eq!(r.reel_motion(4), Some(ReelMotion::Spring));
        for _ in 0..180 {
            if !r.step(1.0 / 60.0) {
                break;
            }
        }
        assert_eq!(r.parts().minute, 5);

        // Continuous wheel scroll on Minute (col 4): +60px glides on Wheel and snaps after idle.
        assert!(r.wheel(4, 60.0, false));
        assert_eq!(r.reel_motion(4), Some(ReelMotion::Wheel));
        for _ in 0..180 {
            if !r.step(1.0 / 60.0) {
                break;
            }
        }
        assert_eq!(r.parts().minute, 10);
    }

    #[test]
    fn flick_enters_glide_and_month_change_clamps_day() {
        let mut r = DateReel::with_now(
            DateReelConfig {
                default_value: Some("2026-01-31T09:00".into()),
                intro: false,
                ..Default::default()
            },
            fixed_now(),
        );
        // Upward flick on Month (col 0) -> enters Glide and lands on Feb (clamping Jan 31 -> Feb 28).
        assert!(r.pointer_down(0, 150.0));
        r.step(0.020);
        assert!(r.pointer_move(0, 147.5));
        r.step(0.020);
        assert!(r.pointer_move(0, 145.0));
        assert!(r.pointer_up(0, 145.0, 0.0, params::HEIGHT, false));
        assert_eq!(r.reel_motion(0), Some(ReelMotion::Glide));
        for _ in 0..240 {
            if !r.step(1.0 / 60.0) {
                break;
            }
        }
        assert_eq!(r.parts().month, 2);
        assert_eq!(r.parts().day, 28);
    }

    #[test]
    fn validation_and_keyboard_navigation() {
        let mut r = DateReel::with_now(
            DateReelConfig {
                default_value: Some("2026-12-18T09:00".into()),
                min: Some("2026-12-10T00:00".into()),
                max: Some("2026-12-20T23:59".into()),
                unavailable: vec!["2026-12-19".into()],
                minute_step: MinuteStep::Five,
                intro: false,
                ..Default::default()
            },
            fixed_now(),
        );
        assert!(!r.is_invalid());
        // Down moves to the visually lower row (18 -> 19, unavailable -> invalid); Up returns to 18.
        assert_eq!(r.key(1, DateReelKey::Down), (true, 1));
        assert_eq!(r.parts().day, 19);
        assert!(r.is_invalid());
        assert_eq!(r.key(1, DateReelKey::Up), (true, 1));
        assert_eq!(r.parts().day, 18);
        assert!(!r.is_invalid());
        assert_eq!(r.key(5, DateReelKey::Char('p')), (true, 5));
        assert_eq!(r.parts().hour, 21);

        // Digit typing on minute (col 4): typing "07" snaps to nearest step (5) on blur.
        assert_eq!(r.key(4, DateReelKey::Char('0')), (true, 4));
        assert_eq!(r.key(4, DateReelKey::Char('7')), (true, 4));
        assert_eq!(r.parts().minute, 7);
        assert!(r.snap_minute_on_blur());
        assert_eq!(r.parts().minute, 5);
    }

    #[test]
    fn drum_projection_center_row_has_unit_scale_and_opacity() {
        let r = DateReel::with_now(
            DateReelConfig {
                default_value: Some("2026-12-18T09:00".into()),
                intro: false,
                ..Default::default()
            },
            fixed_now(),
        );
        let rows = r.visible_rows(0);
        let center = rows.iter().find(|row| row.text == "Dec").unwrap();
        assert!(center.dy.abs() < 1e-4);
        assert!((center.scale_x - 1.0).abs() < 1e-4);
        assert!((center.scale_y - 1.0).abs() < 1e-4);
        assert!((center.drum_alpha - 1.0).abs() < 1e-4);
        assert_eq!(center.lens_alpha, 1.0);
        // Outer rows foreshorten and fade.
        let outer = rows
            .iter()
            .max_by(|a, b| a.dy.abs().total_cmp(&b.dy.abs()))
            .unwrap();
        assert!(outer.scale_y < outer.scale_x);
        assert!(outer.drum_alpha < 0.5);
    }
}
