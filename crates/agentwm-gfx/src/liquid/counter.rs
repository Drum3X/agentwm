//! `GlassCounter`: a number whose digits roll to their new value, each on a drum of 0-9, ported
//! 1:1 from `src/components/liquid-glass/glass-counter.tsx` of github.com/bilalgursen/liquid-glass
//! at ce60ac1, MIT (itself the "Spinning counter" of Jakub Antalik's Transitions.dev). Times are
//! in milliseconds on a clock the caller passes in, as the kit's `performance.now()`.

use std::f64::consts::PI;

/// The kit's `REEL`.
pub mod reel {
    pub const STEP_DUR: f64 = 130.0;
    pub const STAGGER: f64 = 90.0;
    pub const EASE: [f64; 4] = [0.35, -0.02, 0.43, 1.0];
    pub const SIDE_SCALE: f64 = 0.7;
    pub const SIDE_OFFSET: f64 = 0.52;
    pub const SIDE_OPACITY: f64 = 0.17;
    pub const CENTER_SCALE: f64 = 0.9;
    pub const CENTER_BLUR: f64 = 0.042;
    pub const ANTIC_DUR: f64 = 100.0;
    pub const ANTIC_SCALE: f64 = 0.94;
    pub const ANTIC_LIFT: f64 = 0.125;
    pub const LAND_DUR: f64 = 740.0;
    pub const LAND_PEAK: f64 = 1.03;
    /// `.t-reel{--reel-cell:1.2em}`: a column's height in em.
    pub const CELL: f64 = 1.2;
}

const STEP: f64 = (50.0 * PI) / 180.0;
const ENTER_MS: f64 = 120.0;
const FADE_END: f64 = 1.8;
const LAND_AT: f64 = 0.6;
const ARRIVE_AT: f64 = 0.29;
const CLEAR_MS: f64 = 200.0;

/// The neighbours' blur in px at a font size: max(0.067em, 0.171em - 2.1px).
pub fn side_blur(em: f64) -> f64 {
    (0.067 * em).max(0.171 * em - 2.1)
}

/// The lengths of `REEL` that are in em, at the number's font size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tokens {
    pub offset: f64,
    pub side_blur: f64,
    pub center_blur: f64,
    pub antic_lift: f64,
}

impl Tokens {
    pub fn at(em: f64) -> Tokens {
        Tokens {
            offset: reel::SIDE_OFFSET * em,
            side_blur: side_blur(em),
            center_blur: reel::CENTER_BLUR * em,
            antic_lift: reel::ANTIC_LIFT * em,
        }
    }
}

/// How one digit of a drum is drawn: CSS `translateY(y) scale(scale)` about the cell's centre,
/// `blur(blur)` and `opacity`, stacked by `z` (higher on top, then digit order).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cell {
    pub y: f64,
    pub scale: f64,
    pub blur: f64,
    pub opacity: f64,
    pub z: i32,
}

const REST: Cell = Cell {
    y: 0.0,
    scale: 1.0,
    blur: 0.0,
    opacity: 0.0,
    z: 0,
};

#[derive(Debug, Clone, Copy)]
struct Look {
    angle: f64,
    scale: f64,
    back: f64,
}

#[derive(Debug, Clone, Copy)]
struct Land {
    scale: f64,
    lift: f64,
    opacity: f64,
    arrive: f64,
}

#[derive(Debug, Clone)]
struct Column {
    cells: [Cell; 10],
    digit: u8,
    pos: f64,
    from: f64,
    total: f64,
    dir: f64,
    start: f64,
    carried: bool,
    land_at: Option<f64>,
    land_from: Option<Look>,
    done: bool,
}

/// One character of the number: a digit's drum (its column) or a separator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Glyph {
    Digit(usize),
    Sep(char),
}

/// The kit's bisecting cubic Bézier, as it is (20 halvings).
fn bezier(b: [f64; 4], x: f64) -> f64 {
    let at = |a: f64, b: f64, t: f64| {
        3.0 * a * t * (1.0 - t) * (1.0 - t) + 3.0 * b * t * t * (1.0 - t) + t * t * t
    };
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let (mut lo, mut hi, mut t) = (0.0, 1.0, x);
    for _ in 0..20 {
        if at(b[0], b[2], t) < x {
            lo = t;
        } else {
            hi = t;
        }
        t = (lo + hi) / 2.0;
    }
    at(b[1], b[3], t)
}

fn ease(x: f64) -> f64 {
    bezier(reel::EASE, x)
}

fn smooth(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// Damped wave: starts at 1, crosses 0, swings negative (the bounce), ends at 0.
fn wave(s: f64) -> f64 {
    if s >= 1.0 {
        0.0
    } else {
        (-3.0 * s).exp() * (3.0 * PI * s).cos() * (1.0 - s)
    }
}

fn wave_trough() -> f64 {
    let mut low: f64 = 0.0;
    for i in 1..400 {
        low = low.min(wave(i as f64 / 400.0));
    }
    -low
}

/// JS's `%` then `+10 %10`: a remainder in [0, 10).
fn wrap10(v: f64) -> f64 {
    ((v % 10.0) + 10.0) % 10.0
}

fn look(dist: f64, middle: f64) -> Look {
    let angle = (dist * STEP).min(PI / 2.0);
    let face = (angle.cos() - STEP.cos()) / (1.0 - STEP.cos());
    Look {
        angle,
        scale: reel::SIDE_SCALE + (middle - reel::SIDE_SCALE) * face,
        back: if dist <= 1.0 {
            1.0 + (reel::SIDE_OPACITY - 1.0) * dist
        } else {
            reel::SIDE_OPACITY * (1.0 - (dist - 1.0) / (FADE_END - 1.0))
        },
    }
}

/// CSS keeps a cell's styles as strings: what is drawn is the rounded value.
fn css(v: f64, places: i32) -> f64 {
    let m = 10f64.powi(places);
    (v * m).round() / m
}

impl Column {
    fn new(digit: u8) -> Column {
        let mut c = Column {
            cells: [REST; 10],
            digit,
            pos: digit as f64,
            from: digit as f64,
            total: 0.0,
            dir: 1.0,
            start: 0.0,
            carried: false,
            land_at: None,
            land_from: None,
            done: true,
        };
        c.rest(digit);
        c
    }

    fn rest(&mut self, digit: u8) {
        self.pos = digit as f64;
        for (d, cell) in self.cells.iter_mut().enumerate() {
            *cell = Cell {
                opacity: if d == digit as usize { 1.0 } else { 0.0 },
                ..REST
            };
        }
    }

    fn place(&mut self, pos: f64, spread: f64, middle: f64, o: &Tokens, land: Option<Land>) {
        let radius = o.offset / STEP.sin();
        let digit = self.digit as usize;
        for (d, cell) in self.cells.iter_mut().enumerate() {
            let mut p = wrap10(d as f64 - pos);
            if p > 5.0 {
                p -= 10.0;
            }
            let dist = p.abs();
            if dist >= FADE_END {
                cell.opacity = 0.0;
                continue;
            }
            let l = look(dist, middle);
            let mut y = if p < 0.0 { 1.0 } else { -1.0 } * radius * l.angle.sin();
            let blur = (o.center_blur + (o.side_blur - o.center_blur) * dist.min(1.0)) * spread;
            let away = ((dist - 0.3) / 0.5).clamp(0.0, 1.0);
            let mut opacity = l.back * (1.0 - (1.0 - spread) * away);
            let mut scale = l.scale;
            let mut z = 100 - (dist * 10.0).round() as i32;
            if let Some(land) = land
                && d == digit
            {
                y = y * land.arrive + land.lift;
                scale = land.scale;
                opacity = land.opacity;
                z = 200;
            }
            *cell = Cell {
                y: css(y, 2),
                scale: css(scale, 4),
                blur: if blur > 0.01 { css(blur, 2) } else { 0.0 },
                opacity: css(opacity, 3),
                z,
            };
        }
    }

    /// One frame of this column at `t`; whether it is still going.
    fn step(&mut self, t: f64, o: &Tokens, trough: f64) -> bool {
        if self.done {
            return false;
        }
        let local = t - self.start;
        if local <= 0.0 {
            return true;
        }
        let share = if self.total > 0.0 {
            local / (self.total * reel::STEP_DUR)
        } else {
            1.0
        };
        let left = self.total
            * (1.0
                - if self.carried {
                    share.min(1.0)
                } else {
                    ease(share)
                });
        let pos = self.from + self.dir * (self.total - left);
        self.pos = pos;
        let enter = if self.carried {
            1.0
        } else {
            (local / ENTER_MS).min(1.0)
        };
        if self.land_at.is_none() && left < LAND_AT {
            self.land_at = Some(t);
        }
        let since = self.land_at.map_or(-1.0, |at| t - at);
        if since >= reel::ANTIC_DUR + reel::LAND_DUR {
            self.rest(self.digit);
            self.done = true;
            return false;
        }
        let middle = 1.0 + (reel::CENTER_SCALE - 1.0) * enter;
        let mut spread = enter;
        let mut land = None;
        if since >= 0.0 {
            let from = *self.land_from.get_or_insert_with(|| look(left, middle));
            let arrive = 1.0 - smooth(since / (reel::ANTIC_DUR + reel::LAND_DUR * ARRIVE_AT));
            if since < reel::ANTIC_DUR {
                let a = smooth(since / reel::ANTIC_DUR);
                land = Some(Land {
                    scale: from.scale + (reel::ANTIC_SCALE - from.scale) * a,
                    lift: -o.antic_lift * a,
                    opacity: from.back + (1.0 - from.back) * a,
                    arrive,
                });
            } else {
                let sp = since - reel::ANTIC_DUR;
                let sn = sp / reel::LAND_DUR;
                let w = wave(sn);
                land = Some(Land {
                    scale: if sn < 1.0 / 6.0 {
                        1.0 + (reel::ANTIC_SCALE - 1.0) * w
                    } else {
                        1.0 - ((reel::LAND_PEAK - 1.0) * w) / trough
                    },
                    lift: -o.antic_lift * w,
                    opacity: 1.0,
                    arrive,
                });
                spread = 1.0 - (sp / CLEAR_MS).min(1.0);
            }
        }
        self.place(pos, spread, middle, o, land);
        true
    }
}

/// `value` as the kit formats it with `Intl.NumberFormat('en-US')`: grouped thousands, at most
/// three decimals, rounded half away from zero.
pub fn format_en_us(value: f64) -> String {
    let neg = value < 0.0;
    let fixed = format!("{:.3}", (value.abs() * 1000.0).round() / 1000.0);
    let (int, frac) = fixed.split_once('.').unwrap_or((&fixed, ""));
    let frac = frac.trim_end_matches('0');
    let mut grouped = String::new();
    for (i, ch) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    let mut out = String::new();
    if neg && (int != "0" || !frac.is_empty()) {
        out.push('-');
    }
    out.push_str(&grouped);
    if !frac.is_empty() {
        out.push('.');
        out.push_str(frac);
    }
    out
}

/// A `GlassCounter`: its drums and what they are doing.
#[derive(Debug, Clone)]
pub struct Counter {
    text: String,
    value: f64,
    glyphs: Vec<Glyph>,
    cols: Vec<Column>,
    tokens: Tokens,
    trough: f64,
    reduced: bool,
}

impl Counter {
    /// The number as it is first shown, at font size `em`: no motion.
    pub fn new(text: &str, value: f64, em: f64) -> Counter {
        let mut c = Counter {
            text: String::new(),
            value,
            glyphs: Vec::new(),
            cols: Vec::new(),
            tokens: Tokens::at(em),
            trough: wave_trough(),
            reduced: false,
        };
        c.build(text);
        c
    }

    /// Under reduced motion a new number is simply there.
    pub fn set_reduced_motion(&mut self, reduced: bool) {
        self.reduced = reduced;
    }

    fn build(&mut self, text: &str) {
        self.glyphs.clear();
        self.cols.clear();
        for ch in text.chars() {
            if let Some(d) = ch.to_digit(10) {
                self.glyphs.push(Glyph::Digit(self.cols.len()));
                self.cols.push(Column::new(d as u8));
            } else {
                self.glyphs.push(Glyph::Sep(ch));
            }
        }
        self.text = text.to_string();
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn glyphs(&self) -> &[Glyph] {
        &self.glyphs
    }

    /// The ten digits of drum `col`, 0 to 9.
    pub fn cells(&self, col: usize) -> &[Cell; 10] {
        &self.cols[col].cells
    }

    /// Whether any drum still turns.
    pub fn running(&self) -> bool {
        self.cols.iter().any(|c| !c.done)
    }

    /// The effect of the kit's component when `text` (from `value`) is rendered at `now`; with
    /// `follow` the drums turn the way the value went. True if anything is to move.
    pub fn set(&mut self, text: &str, value: f64, follow: bool, now: f64) -> bool {
        if text == self.text {
            self.value = value;
            return false;
        }
        let before = std::mem::take(&mut self.cols);
        let old_digits: Vec<u8> = self
            .text
            .chars()
            .filter_map(|c| c.to_digit(10).map(|d| d as u8))
            .collect();
        self.build(text);
        let dir = if follow && value < self.value {
            -1.0
        } else {
            1.0
        };
        self.value = value;
        if self.reduced {
            return false;
        }
        let o = self.tokens;
        let trough = self.trough;
        let n = self.cols.len();
        for (i, c) in self.cols.iter_mut().enumerate() {
            let from_end = n - 1 - i;
            let was = before
                .len()
                .checked_sub(1 + from_end)
                .map(|k| before[k].clone());
            c.carried = was.as_ref().is_some_and(|w| !w.done);
            if let Some(w) = &was
                && c.carried
                && w.digit == c.digit
                && w.start <= now
            {
                c.from = w.from;
                c.total = w.total;
                c.dir = w.dir;
                c.start = w.start;
                c.carried = w.carried;
                c.land_at = w.land_at;
                c.land_from = w.land_from;
                c.done = false;
                c.step(now, &o, trough);
                continue;
            }
            c.from = match &was {
                Some(w) if c.carried => wrap10(w.pos),
                _ => old_digits
                    .len()
                    .checked_sub(1 + from_end)
                    .map_or(0.0, |k| old_digits[k] as f64),
            };
            c.dir = dir;
            c.total = wrap10((c.digit as f64 - c.from) * dir);
            if c.carried && c.total > 9.5 {
                c.dir = -dir;
                c.total = 10.0 - c.total;
            }
            c.start = if c.carried {
                now
            } else {
                now + i as f64 * reel::STAGGER
            };
            c.done = !c.carried && c.from == c.digit as f64;
            if c.done {
                c.rest(c.digit);
            } else if c.carried {
                c.step(now + 0.01, &o, trough);
            } else {
                let from = c.from as u8;
                c.rest(from);
            }
        }
        self.step(now)
    }

    /// One frame at `now` (the kit's `tick`); true while any drum still turns.
    pub fn step(&mut self, now: f64) -> bool {
        let o = self.tokens;
        let trough = self.trough;
        let mut running = false;
        for c in &mut self.cols {
            running |= c.step(now, &o, trough);
        }
        running
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn visible(c: &Counter, col: usize) -> Vec<(usize, Cell)> {
        c.cells(col)
            .iter()
            .copied()
            .enumerate()
            .filter(|(_, cell)| cell.opacity > 0.0)
            .collect()
    }

    /// Cells the kit's own functions (run under node with fake elements) gave for 8.4 -> 52.1 at
    /// 0 ms, then -> 214 at the first 144 Hz frame past 300 ms; (frame, column, digit, cell).
    #[test]
    fn frames_match_the_kit_at_144hz() {
        let golden = [
            (66, 0, 4, 4.03, 0.8973, 3.16, 0.906, 99),
            (79, 1, 1, -2.50, 0.98, 1.50, 1.0, 200),
            (132, 0, 9, -37.78, 0.5494, 8.16, 0.093, 86),
            (172, 0, 0, -7.92, 0.8893, 3.78, 0.814, 98),
        ];
        let mut c = Counter::new("8.4", 8.4, 60.0);
        c.set("52.1", 52.1, false, 0.0);
        let mut frames = Vec::new();
        let mut t = 0.0f64;
        while t <= 1400.0 {
            c.step(t);
            if t > 300.0 && t < 310.0 {
                c.set("214", 214.0, false, t);
            }
            frames.push(c.cols.iter().map(|col| col.cells).collect::<Vec<_>>());
            t += 1000.0 / 144.0;
        }
        for (frame, col, d, y, scale, blur, opacity, z) in golden {
            let cell = frames[frame][col][d];
            assert_eq!(
                cell,
                Cell {
                    y,
                    scale,
                    blur,
                    opacity,
                    z
                },
                "frame {frame}"
            );
        }
    }

    #[test]
    fn formats_as_intl_en_us() {
        assert_eq!(format_en_us(8.4), "8.4");
        assert_eq!(format_en_us(52.1), "52.1");
        assert_eq!(format_en_us(214.0), "214");
        assert_eq!(format_en_us(2480.0), "2,480");
        assert_eq!(format_en_us(1234567.8915), "1,234,567.892");
        assert_eq!(format_en_us(-0.0001), "0");
        assert_eq!(format_en_us(-12.5), "-12.5");
    }

    #[test]
    fn constants_are_the_kits() {
        assert_eq!(reel::STEP_DUR, 130.0);
        assert_eq!(reel::STAGGER, 90.0);
        assert_eq!(reel::LAND_DUR, 740.0);
        assert!((side_blur(60.0) - 8.16).abs() < 1e-9);
        assert!((side_blur(16.0) - 1.072).abs() < 1e-9);
        let t = wave_trough();
        assert!((t - 0.273_124_211_7).abs() < 1e-9, "{t}");
        assert!((ease(0.5) - 0.638_071_449).abs() < 1e-6);
        assert_eq!(ease(0.0), 0.0);
        assert_eq!(ease(1.0), 1.0);
    }

    #[test]
    fn first_number_rests_and_a_digit_that_stays_does_not_move() {
        let mut c = Counter::new("52.1", 52.1, 60.0);
        assert!(!c.running());
        assert_eq!(c.glyphs()[2], Glyph::Sep('.'));
        assert!(c.set("52.4", 52.4, false, 0.0));
        assert_eq!(
            visible(&c, 0),
            vec![(
                5,
                Cell {
                    opacity: 1.0,
                    ..REST
                }
            )]
        );
        assert_eq!(
            visible(&c, 1),
            vec![(
                2,
                Cell {
                    opacity: 1.0,
                    ..REST
                }
            )]
        );
    }

    #[test]
    fn columns_stagger_and_take_130ms_a_number() {
        let mut c = Counter::new("11", 11.0, 60.0);
        c.set("33", 33.0, false, 1000.0);
        // The second column waits 90 ms on its old digit.
        c.step(1050.0);
        assert_eq!(
            visible(&c, 1),
            vec![(
                1,
                Cell {
                    opacity: 1.0,
                    ..REST
                }
            )]
        );
        assert!(visible(&c, 0).len() > 1);
        // Two numbers: 260 ms of roll, then landing 840 ms after it gets within 0.6.
        let mut t = 1000.0;
        while c.step(t) {
            t += 1.0;
        }
        let end = t - 1000.0;
        assert!(end > 90.0 + 840.0 && end < 90.0 + 260.0 + 840.0, "{end}");
        assert_eq!(
            visible(&c, 0),
            vec![(
                3,
                Cell {
                    opacity: 1.0,
                    ..REST
                }
            )]
        );
    }

    #[test]
    fn follow_turns_down_for_a_smaller_number() {
        let mut up = Counter::new("5", 5.0, 60.0);
        up.set("4", 4.0, false, 0.0);
        let mut down = Counter::new("5", 5.0, 60.0);
        down.set("4", 4.0, true, 0.0);
        up.step(200.0);
        down.step(200.0);
        // Onward: nine numbers round, still far; following: one number back, landing.
        assert!(up.cols[0].total == 9.0 && up.cols[0].dir == 1.0);
        assert!(down.cols[0].total == 1.0 && down.cols[0].dir == -1.0);
        assert!(down.cols[0].land_at.is_some());
    }

    #[test]
    fn landing_dips_springs_past_and_settles() {
        let mut c = Counter::new("0", 0.0, 60.0);
        c.set("1", 1.0, false, 0.0);
        let mut scales = Vec::new();
        let mut low = 0.0;
        let mut t = 0.0;
        while c.step(t) {
            if let Some(at) = c.cols[0].land_at {
                scales.push(c.cells(0)[1].scale);
                if t - at == reel::ANTIC_DUR {
                    low = c.cells(0)[1].scale;
                }
            }
            t += 1.0;
        }
        let high = scales.iter().copied().fold(f64::MIN, f64::max);
        assert!((low - reel::ANTIC_SCALE).abs() < 0.002, "{low}");
        assert!((high - reel::LAND_PEAK).abs() < 0.002, "{high}");
        assert_eq!(
            c.cells(0)[1],
            Cell {
                opacity: 1.0,
                ..REST
            }
        );
    }

    #[test]
    fn a_change_mid_turn_carries_on_from_where_the_drum_is() {
        let mut c = Counter::new("0", 0.0, 60.0);
        c.set("5", 5.0, false, 0.0);
        c.step(300.0);
        let pos = c.cols[0].pos;
        c.set("7", 7.0, false, 300.0);
        let col = &c.cols[0];
        assert!(col.carried && col.start == 300.0);
        assert!((col.from - pos).abs() < 1e-9);
        assert!((col.total - (7.0 - pos)).abs() < 1e-9);
    }

    #[test]
    fn digits_that_keep_their_target_go_on_unchanged() {
        let mut c = Counter::new("10", 10.0, 60.0);
        c.set("25", 25.0, false, 0.0);
        c.step(100.0);
        let before = c.cols[1].clone();
        c.set("2,125", 2125.0, false, 100.0);
        let after = &c.cols[3];
        assert_eq!(after.start, before.start);
        assert_eq!(after.total, before.total);
    }

    /// The landing lands the same whatever the frame rate: 60 Hz, 144 Hz, uneven 6-7 ms.
    #[test]
    fn timing_holds_at_144hz_and_uneven_steps() {
        let run = |steps: &mut dyn FnMut(usize) -> f64| {
            let mut c = Counter::new("8.4", 8.4, 60.0);
            c.set("52.1", 52.1, false, 0.0);
            let mut t = 0.0;
            let mut i = 0;
            let mut frames = Vec::new();
            while c.step(t) {
                frames.push((t, c.cells(0).to_vec()));
                t += steps(i);
                i += 1;
            }
            (t, frames)
        };
        let (end60, _) = run(&mut |_| 1000.0 / 60.0);
        let (end144, f144) = run(&mut |_| 1000.0 / 144.0);
        let (end_uneven, f_uneven) = run(&mut |i| if i % 3 == 0 { 7.0 } else { 6.5 });
        // Same total, within one frame of each rate.
        let mut ideal = Counter::new("8.4", 8.4, 60.0);
        ideal.set("52.1", 52.1, false, 0.0);
        let mut t = 0.0;
        while ideal.step(t) {
            t += 0.25;
        }
        assert!((end60 - t).abs() <= 2.0 * 1000.0 / 60.0 + 0.25);
        assert!((end144 - t).abs() <= 2.0 * 1000.0 / 144.0 + 0.25);
        assert!((end_uneven - t).abs() <= 14.25);
        // Frames are a function of time alone: the same instant looks the same at any rate,
        // as long as both runs have reached the landing in that frame or not.
        let mut fresh = Counter::new("8.4", 8.4, 60.0);
        fresh.set("52.1", 52.1, false, 0.0);
        for (t, cells) in f144.iter().take(20) {
            fresh.step(*t);
            assert_eq!(&fresh.cells(0).to_vec(), cells);
        }
        // No jump between consecutive uneven frames: each digit moves less than a cell.
        for pair in f_uneven.windows(2) {
            for d in 0..10 {
                let (a, b) = (pair[0].1[d], pair[1].1[d]);
                if a.opacity > 0.0 && b.opacity > 0.0 {
                    assert!((a.y - b.y).abs() < 0.52 * 60.0, "{a:?} {b:?}");
                }
            }
        }
    }
}
