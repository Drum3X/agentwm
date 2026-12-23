//! The agent-screen preview. The previewed agent's screen is drawn small in the lower right
//! corner of the user's focused screen. When the user takes it over it is drawn large in the
//! middle with the rest dimmed, and the user's keyboard and mouse go to the agent's seat (the
//! agent's programs see no other seat) while the agent's own input waits.

use agentwm_ipc::SeatEvent;
use smithay::{
    output::Output,
    utils::{Logical, Point},
};

use crate::{notice::NoticeKind, state::State};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Preview {
    pub agent: usize,
    pub taken_over: bool,
}

/// The preview as drawn on one of the user's screens.
#[derive(Debug, Clone)]
pub struct PreviewView {
    pub agent_output: Output,
    /// The agent screen's top-left corner in the compositor's space.
    pub agent_loc: Point<i32, Logical>,
    /// Where it is drawn, in logical pixels relative to the user's screen.
    pub rect: [f64; 4],
    /// The user screen's logical pixels per logical pixel of the agent's.
    pub scale: f64,
    /// The user's screen in logical pixels.
    pub screen: [f64; 2],
    pub taken_over: bool,
}

const MARGIN: f64 = 16.0;

/// Where the preview of an `agent`-sized screen goes on a `screen`-sized one, and its scale.
/// Small, it takes at most 30% of the width and 40% of the height; taken over, as much as fits
/// but never larger than the agent's screen, so text stays sharp.
pub fn place(screen: (f64, f64), agent: (f64, f64), taken_over: bool) -> ([f64; 4], f64) {
    let (sw, sh) = screen;
    let (aw, ah) = (agent.0.max(1.0), agent.1.max(1.0));
    let fit = if taken_over {
        ((sw - 2.0 * MARGIN) / aw).min((sh - 2.0 * MARGIN) / ah)
    } else {
        (sw * 0.3 / aw).min(sh * 0.4 / ah)
    };
    let scale = fit.clamp(0.05, 1.0);
    let (w, h) = ((aw * scale).round(), (ah * scale).round());
    let (x, y) = if taken_over {
        (((sw - w) / 2.0).round(), ((sh - h) / 2.0).round())
    } else {
        (sw - w - MARGIN, sh - h - MARGIN)
    };
    ([x, y, w, h], scale)
}

/// The agent-screen point drawn at `p` (relative to the user's screen), if it is inside.
pub fn to_agent(rect: [f64; 4], scale: f64, p: (f64, f64)) -> Option<(f64, f64)> {
    let [x, y, w, h] = rect;
    (p.0 >= x && p.1 >= y && p.0 < x + w && p.1 < y + h)
        .then(|| ((p.0 - x) / scale, (p.1 - y) / scale))
}

impl State {
    /// The user's screen the preview is on: the focused one.
    fn preview_screen(&self) -> Option<Output> {
        let outputs = self.user_outputs();
        let focused = self.workspaces.focused_screen();
        outputs
            .iter()
            .find(|o| o.name() == focused)
            .or(outputs.first())
            .cloned()
    }

    pub fn preview_view(&self, output: &Output) -> Option<PreviewView> {
        let preview = self.preview?;
        if self.preview_screen().as_ref() != Some(output) {
            return None;
        }
        let agent = self.agents.get(preview.agent)?;
        let agent_geo = self.space.output_geometry(&agent.output)?;
        let screen = self.space.output_geometry(output)?;
        let (rect, scale) = place(
            (screen.size.w as f64, screen.size.h as f64),
            (agent_geo.size.w as f64, agent_geo.size.h as f64),
            preview.taken_over,
        );
        Some(PreviewView {
            agent_output: agent.output.clone(),
            agent_loc: agent_geo.loc,
            rect,
            scale,
            taken_over: preview.taken_over,
            screen: [screen.size.w as f64, screen.size.h as f64],
        })
    }

    /// Shows the next agent's screen, or hides the preview after the last one.
    pub fn cycle_preview(&mut self) {
        let next = self.preview.map_or(0, |p| p.agent + 1);
        if self.taken_over().is_some() {
            self.end_takeover();
        }
        self.preview = (next < self.agents.len()).then_some(Preview {
            agent: next,
            taken_over: false,
        });
    }

    /// Takes over the previewed agent's screen (the first agent's when none is shown), or, when
    /// `may_give_back`, gives a taken-over screen back.
    pub fn toggle_takeover(&mut self, may_give_back: bool) {
        match self.preview {
            Some(p) if p.taken_over => {
                if may_give_back {
                    self.end_takeover();
                }
            }
            _ if self.agents.is_empty() => {}
            p => {
                let agent = p.map_or(0, |p| p.agent);
                self.preview = Some(Preview {
                    agent,
                    taken_over: true,
                });
                self.island_let_go();
                self.release_agent_seat(agent);
                let name = self.agents[agent].name.clone();
                self.show_notice(
                    NoticeKind::Info,
                    format!(
                        "{name} ajanının ekranını kullanıyorsun, o bekliyor. Geri vermek için devralma \
                         tuşuna yeniden bas."
                    ),
                );
            }
        }
    }

    fn end_takeover(&mut self) {
        let Some(p) = self.preview.as_mut().filter(|p| p.taken_over) else {
            return;
        };
        p.taken_over = false;
        let agent = p.agent;
        self.release_agent_seat(agent);
        let name = self.agents[agent].name.clone();
        self.show_notice(NoticeKind::Info, format!("{name} ekranını geri aldı."));
    }

    /// The agent whose screen the user has taken over.
    pub fn taken_over(&self) -> Option<usize> {
        self.preview.filter(|p| p.taken_over).map(|p| p.agent)
    }

    /// Where the user's pointer at `pos` is on the taken-over agent's screen.
    fn takeover_point(&self, pos: Point<f64, Logical>) -> Option<(f64, f64)> {
        let output = self.preview_screen()?;
        let screen = self.space.output_geometry(&output)?;
        let view = self.preview_view(&output)?;
        let local = pos - screen.loc.to_f64();
        to_agent(view.rect, view.scale, (local.x, local.y))
    }

    /// Sends the user's input to the taken-over agent's seat. Returns false when nothing is
    /// taken over, so the input is the user's as usual.
    pub fn takeover_input(&mut self, event: SeatEvent, at: Point<f64, Logical>) -> bool {
        let Some(i) = self.taken_over() else {
            return false;
        };
        let name = self.agents[i].name.to_string();
        let event = match event {
            SeatEvent::Motion { .. } => match self.takeover_point(at) {
                Some((x, y)) => SeatEvent::Motion { x, y },
                None => return true,
            },
            SeatEvent::Button { button, pressed } => {
                let held = self.agents[i].held_buttons.contains(&button);
                if pressed && self.takeover_point(at).is_none() || !pressed && !held {
                    return true;
                }
                SeatEvent::Button { button, pressed }
            }
            event => event,
        };
        if let Err(e) = self.seat_input(&name, event) {
            tracing::debug!("takeover input: {e}");
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_small_preview_sits_in_the_lower_right_corner() {
        let (rect, scale) = place((1920.0, 1080.0), (1280.0, 800.0), false);
        assert_eq!(scale, 0.45);
        assert_eq!(
            rect,
            [1920.0 - 576.0 - 16.0, 1080.0 - 360.0 - 16.0, 576.0, 360.0]
        );
        let (rect, scale) = place((800.0, 300.0), (1280.0, 800.0), false);
        assert_eq!(scale, 0.15);
        assert_eq!(rect[3], 120.0);
    }

    #[test]
    fn a_taken_over_screen_fills_the_middle_but_never_grows() {
        let (rect, scale) = place((2560.0, 1440.0), (1280.0, 800.0), true);
        assert_eq!(scale, 1.0);
        assert_eq!(rect, [640.0, 320.0, 1280.0, 800.0]);
        let (rect, scale) = place((1280.0, 720.0), (1280.0, 800.0), true);
        assert_eq!(scale, (720.0 - 32.0) / 800.0);
        assert_eq!(rect, [90.0, 16.0, 1101.0, 688.0]);
    }

    #[test]
    fn points_map_back_to_the_agent_screen() {
        let rect = [100.0, 50.0, 640.0, 400.0];
        assert_eq!(to_agent(rect, 0.5, (100.0, 50.0)), Some((0.0, 0.0)));
        assert_eq!(to_agent(rect, 0.5, (420.0, 250.0)), Some((640.0, 400.0)));
        assert_eq!(to_agent(rect, 0.5, (99.0, 60.0)), None);
        assert_eq!(to_agent(rect, 0.5, (740.0, 60.0)), None);
        assert_eq!(to_agent(rect, 0.5, (739.0, 449.0)), Some((1278.0, 798.0)));
    }
}
