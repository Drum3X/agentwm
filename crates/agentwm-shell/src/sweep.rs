//! `--gallery sweep`: the kit's Sweep demo. Play turns the page behind a wave of colour that
//! agentwm draws over the whole screen.
//!
//! For frame-by-frame comparisons, `AGENTWM_SWEEP_PLAY=FROM,SET` plays it at once (FROM and SET
//! index the demo's tabs and colour sets) and `AGENTWM_SWEEP_CLOCK=PATH` reads the turn's clock
//! (seconds) from PATH on each frame instead of running it, and writes the pressed button's place
//! to PATH.under.

use agentwm_gfx::liquid::sweep::SweepFrame;
use agentwm_ui::{
    Item, Node, PageTurn, SWEEP_FROM, SWEEP_PLAY, SWEEP_SET, SWEEP_SETS, SWEEP_TABS, SWEEP_WORK,
    Ui, sweep_demo,
};

pub struct SweepDemo {
    /// The surface's corner on the screen, logical px.
    corner: [f32; 2],
    set: usize,
    turned: bool,
    turn: Option<PageTurn>,
    /// The page has changed for the turn on screen.
    changed: bool,
    play: Option<(usize, usize)>,
    clock: Option<String>,
}

impl SweepDemo {
    pub fn new(corner: [f32; 2]) -> SweepDemo {
        let play = std::env::var("AGENTWM_SWEEP_PLAY").ok().and_then(|v| {
            let (a, b) = v.split_once(',')?;
            Some((a.parse().ok()?, b.parse().ok()?))
        });
        SweepDemo {
            corner,
            set: play.map_or(2, |p| p.1),
            turned: false,
            turn: None,
            changed: false,
            play,
            clock: std::env::var("AGENTWM_SWEEP_CLOCK").ok(),
        }
    }

    pub fn node(&self, ui: &Ui, dark: bool) -> Node {
        let from = ui
            .tabs_selected(SWEEP_TABS)
            .or(self.play.map(|p| p.0))
            .unwrap_or(0);
        sweep_demo(from, self.set, self.turned, dark)
    }

    /// A press on one of the demo's controls, laid out as `items`.
    pub fn clicked(&mut self, id: u32, items: &[Item], ui: &Ui, screen: [f32; 2], light: bool) {
        if (SWEEP_SET..SWEEP_SET + SWEEP_SETS.len() as u32).contains(&id) {
            self.set = (id - SWEEP_SET) as usize;
        }
        if id != SWEEP_PLAY || self.turn.is_some() {
            return;
        }
        let Some(body) = items.iter().find_map(|i| match i {
            Item::Glass { id, body, .. } if *id == SWEEP_PLAY => Some(*body),
            _ => None,
        }) else {
            return;
        };
        let control = [
            self.corner[0] + body[0],
            self.corner[1] + body[1],
            body[2],
            body[3],
        ];
        if let Some(clock) = &self.clock {
            let [x, y, w, h] = control;
            let _ = std::fs::write(format!("{clock}.under"), format!("{x},{y},{w},{h}"));
        }
        let from = ui
            .tabs_selected(SWEEP_TABS)
            .or(self.play.map(|p| p.0))
            .unwrap_or(0);
        let colors = SWEEP_SETS[self.set].1;
        self.turn = Some(PageTurn::new(
            SWEEP_FROM[from].0,
            colors.as_ref().map(|c| &c[..]),
            control,
            screen,
            light,
            SWEEP_WORK,
        ));
        self.changed = false;
    }

    /// Plays it now if asked to from outside, once the outside clock has started.
    pub fn autoplay(&mut self, items: &[Item], ui: &Ui, screen: [f32; 2], light: bool) {
        if self.read_clock().is_some_and(|t| t <= 0.0) {
            return;
        }
        if self.play.is_some() && self.turn.is_none() && !self.changed && !self.turned {
            self.clicked(SWEEP_PLAY, items, ui, screen, light);
        }
    }

    /// Moves the turn on by `dt`; the page changes on the frame its new picture is taken.
    /// Whether it still plays.
    pub fn step(&mut self, dt: f32) -> bool {
        let clock = self.read_clock();
        let Some(turn) = &mut self.turn else {
            // (Waiting to be played from outside: frames keep coming to read its clock.)
            return self.play.is_some() && !self.changed;
        };
        let playing = match clock {
            Some(t) => {
                turn.at(t);
                true
            }
            None => turn.step(dt as f64),
        };
        if turn.turned() && !self.changed {
            self.changed = true;
            self.turned = !self.turned;
        }
        if !playing {
            self.turn = None;
        }
        playing
    }

    /// A turn is on.
    pub fn playing(&self) -> bool {
        self.turn.is_some()
    }

    /// Which page shows.
    pub fn turned(&self) -> bool {
        self.turned
    }

    fn read_clock(&self) -> Option<f64> {
        let text = std::fs::read_to_string(self.clock.as_deref()?).ok()?;
        text.trim().parse().ok()
    }

    pub fn frame(&self) -> Option<SweepFrame> {
        self.turn.as_ref()?.frame()
    }
}
