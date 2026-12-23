//! Agents asking the user for access to their desktop: the question on screen, the user's
//! answer from their own keyboard, and `permissions.toml`.
//!
//! While a question is shown the user's keyboard goes to it alone, and agents' input waits.
//! Agent input never takes this path: it goes through the agents' own seats.

use std::{
    path::PathBuf,
    time::{Duration, Instant, SystemTime},
};

use agentwm_agent::permissions::{
    Access, Answer, Lasts, Permissions, Question, Questions, Rule, Status, Target,
};
use agentwm_gfx::design::Highlight;
use agentwm_ipc::{GrantInfo, Reply};
use smithay::reexports::calloop::{
    RegistrationToken,
    timer::{TimeoutAction, Timer},
};

use crate::{island::Content, state::State};

/// An answer counts only this long after the question appeared, and after the last key that
/// answered nothing: the user was typing.
const SETTLE: Duration = Duration::from_millis(600);

/// A question that comes up this soon after the user typed is typed over from the start.
const TYPED_BEFORE: Duration = Duration::from_secs(1);

// evdev codes.
const KEY_ESC: u32 = 1;
const KEY_1: u32 = 2;
const KEY_2: u32 = 3;
const KEY_3: u32 = 4;
const KEY_4: u32 = 5;

const ANSWERING: &str = "the user is answering a question on screen; try again in a moment";

/// How long the "for a while" answer lasts.
pub const TIMED: Duration = Duration::from_secs(10 * 60);

/// A handed-over step leaves once its agent has not asked for its answer for this long.
const HAND_OVER_UNASKED: Duration = Duration::from_secs(30);

#[derive(Default)]
pub struct Asking {
    pub permissions: Permissions,
    pub questions: Questions,
    /// Wakes the loop when the question on screen ends, and that moment.
    end_timer: Option<(Instant, RegistrationToken)>,
    file: Option<PathBuf>,
    /// The file's modification time when last read, to take in the user's edits.
    stamp: Option<SystemTime>,
    /// The question on screen, when it appeared, and its banner.
    shown: Option<(u64, Instant, Content)>,
    /// The user typed while the question on screen was up or just before: until an arrow or
    /// their pointer picks a row, Enter and the digits may be more of that and answer nothing.
    typed_over: bool,
    /// When the user last typed.
    typed: Option<Instant>,
    /// The screens come back (from being off, or from another VT): the first frame on one
    /// starts the settle time anew once more, since lighting them can take longer than it.
    settle_on_frame: bool,
    /// The screen the question came up on: it stays there, wherever the focus goes, until it
    /// goes or the screen does. None while the user has no screen.
    screen: Option<String>,
    /// A step an agent handed to the user, shown while no question is.
    hand_over: Option<HandOver>,
    next_hand_over: u64,
    /// Whether the timer that ends an unasked-for step runs.
    hand_over_timer: bool,
    /// Shortens `HAND_OVER_UNASKED` for tests.
    hand_over_wait: Option<Duration>,
}

struct HandOver {
    ticket: u64,
    agent: String,
    content: Content,
    /// Whether the user did it, once they said.
    done: Option<bool>,
    /// When its agent last asked about it.
    asked: Instant,
    /// When it came up, or last came back into sight.
    since: Instant,
    /// The screen it is on, as for the question.
    screen: Option<String>,
}

impl Asking {
    pub fn new(file: Option<PathBuf>, backend: crate::BackendKind) -> Asking {
        let mut questions = wait_for_tests(backend, "AGENTWM_HEADLESS_ASK_WAIT_MS")
            .map_or_else(Questions::default, Questions::with_wait);
        if let Some(refusal) = wait_for_tests(backend, "AGENTWM_HEADLESS_REFUSAL_MS") {
            questions = questions.with_refusal(refusal);
        }
        let mut asking = Asking {
            file,
            hand_over_wait: wait_for_tests(backend, "AGENTWM_HEADLESS_HAND_OVER_WAIT_MS"),
            questions,
            ..Default::default()
        };
        asking.reread();
        asking
    }

    fn reread(&mut self) {
        let Some(file) = &self.file else { return };
        let stamp = std::fs::metadata(file).and_then(|m| m.modified()).ok();
        if stamp == self.stamp {
            return;
        }
        self.stamp = stamp;
        let text = std::fs::read_to_string(file).unwrap_or_default();
        match Permissions::parse(&text) {
            Ok(p) => self.permissions.reload(p),
            Err(e) => {
                tracing::warn!("{}: {e}; no \"always\" answers in use", file.display());
                self.permissions.reload(Permissions::default());
            }
        }
    }

    /// The banner of the question on screen.
    pub fn content(&self) -> Option<&Content> {
        match &self.shown {
            Some((_, _, c)) => Some(c),
            None => self
                .hand_over
                .as_ref()
                .filter(|h| h.done.is_none())
                .map(|h| &h.content),
        }
    }

    /// When what is up came up (or was typed over), and the screen it is on.
    fn up(&self) -> Option<(Instant, Option<&str>)> {
        match (&self.shown, &self.hand_over) {
            (Some((_, since, _)), _) => Some((*since, self.screen.as_deref())),
            (None, Some(h)) if h.done.is_none() => Some((h.since, h.screen.as_deref())),
            _ => None,
        }
    }

    /// The banner, for the screen it is on.
    pub fn content_on(&self, output: &str) -> Option<&Content> {
        self.content()
            .filter(|_| self.up().is_some_and(|(_, on)| on == Some(output)))
    }

    /// Whether what is up takes an answer: the user has it on a screen, and for a moment now.
    fn settled(&self) -> bool {
        self.up()
            .is_some_and(|(since, on)| on.is_some() && since.elapsed() >= SETTLE)
    }

    fn write(&mut self) {
        let Some(file) = &self.file else { return };
        let written = file
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(file, self.permissions.to_file()));
        match written {
            Ok(()) => self.stamp = std::fs::metadata(file).and_then(|m| m.modified()).ok(),
            Err(e) => tracing::warn!("cannot write {}: {e}", file.display()),
        }
    }
}

/// `AGENTWM_HEADLESS_ASK_WAIT_MS` shortens how long a question waits in the headless backend,
/// `AGENTWM_HEADLESS_HAND_OVER_WAIT_MS` how long a handed-over step stays unasked for, and
/// `AGENTWM_HEADLESS_REFUSAL_MS` how long a no holds, for tests of their end.
fn wait_for_tests(backend: crate::BackendKind, name: &str) -> Option<Duration> {
    if backend != crate::BackendKind::Headless {
        return None;
    }
    let ms = std::env::var(name).ok()?;
    ms.parse().ok().map(Duration::from_millis)
}

/// `permissions.toml` next to the config file.
pub fn permissions_file(config: Option<&std::path::Path>) -> Option<PathBuf> {
    Some(config?.parent()?.join("permissions.toml"))
}

fn describe(rule: &Rule) -> String {
    match (&rule.access, &rule.target) {
        (Access::See, Target::Desktop) => {
            "masaüstünü görmek: pencerelerin, çalışma alanların ve ekranların".into()
        }
        (Access::Touch, Target::Desktop) => {
            "masaüstünü düzenlemek: çalışma alanları, düzenler; pencereleri taşımak, odaklamak, \
             kapatmak ve başlatmak"
                .into()
        }
        (Access::See, Target::App(id)) => format!("{id} pencerelerini görmek"),
        (Access::Touch, Target::App(id)) => format!("{id} pencerelerinde tıklamak ve yazmak"),
        (_, Target::Notifications) => "programların sana gönderdiği bildirimleri okumak".into(),
        (Access::See, Target::Clipboard) => "panonu okumak".into(),
        (Access::Touch, Target::Clipboard) => "panonu okumak ve panona yazmak".into(),
    }
}

/// Why something the user allowed was not done.
pub enum NotDone {
    /// What the user holds down is in the way: it passes by itself.
    ForNow(String),
    Refused(String),
    /// Refused only once the window was brought up for it. That uses a "once" up: given back,
    /// the same request could take the user's focus again and again.
    Moved(String),
}

/// What a "once" for `op` is good for: the same operation on the same thing. For input that is
/// the window, not the single keys; where a picture is saved and how many notifications are read
/// make no difference.
fn act(op: &agentwm_ipc::UserOp) -> String {
    use agentwm_ipc::UserOp;
    let op = match op.clone() {
        UserOp::Input { window, .. } => UserOp::Input {
            window,
            events: Vec::new(),
        },
        UserOp::Screenshot { output, window, .. } => UserOp::Screenshot {
            path: PathBuf::new(),
            output,
            window,
        },
        UserOp::Notifications { .. } => UserOp::Notifications { limit: 0 },
        op => op,
    };
    format!("{op:?}")
}

impl From<String> for NotDone {
    fn from(message: String) -> Self {
        NotDone::Refused(message)
    }
}

impl State {
    /// Whether an agent may do `act` now, which needs `rule`. Otherwise the reply to send: the ticket of
    /// the question put to the user (pass it back to learn the answer), or a refusal. The "once"
    /// it used up comes along, to be given back when the request is not done.
    fn may(
        &mut self,
        rule: Rule,
        act: &str,
        reason: &str,
        ticket: Option<u64>,
    ) -> Result<Option<Question>, Reply> {
        let now = Instant::now();
        self.asking.reread();
        // Also when a grant covers the request, so that a "once" is not kept for later.
        let collected = ticket.map(|t| (t, self.asking.questions.take_for(&rule, act, t, now)));
        if collected.is_some() {
            // Collecting drops questions that waited too long; the banner follows.
            self.show_question();
        }
        if self.asking.permissions.allows(&rule, now) {
            return Ok(None);
        }
        if let Some((ticket, collected)) = collected {
            match collected {
                (Status::Granted, Some(once)) => return Ok(Some(once)),
                // A lasting grant that has run out or was taken back since.
                (Status::Granted, None) => {}
                (Status::Waiting, _) => return Err(Reply::Asked { ticket }),
                (Status::Denied, _) => {
                    return Err(Reply::Error {
                        message: "the user said no".into(),
                    });
                }
                (Status::Expired, _) => {}
            }
        }
        if let Some(left) = self.asking.questions.refused(&rule, now) {
            let minutes = left.as_secs().div_ceil(60).max(1);
            return Err(Reply::Error {
                message: format!(
                    "the user already said no to this; do not ask for it again in the next \
                     {minutes} min: until then it is refused without being shown to them"
                ),
            });
        }
        let ticket = self.asking.questions.ask_for(rule, act, reason, now);
        self.show_question();
        Err(Reply::Asked { ticket })
    }

    pub fn question_shown(&self) -> bool {
        self.asking.shown.is_some()
    }

    /// Whether a question or a handed-over step is on screen.
    pub fn banner_shown(&self) -> bool {
        self.question_shown() || self.hand_over_shown()
    }

    pub fn hand_over_shown(&self) -> bool {
        self.asking
            .hand_over
            .as_ref()
            .is_some_and(|h| h.done.is_none())
    }

    /// Shows `text` as a step `agent` asks the user to do; with `ticket`, how it went.
    pub fn hand_over(&mut self, agent: &str, text: &str, ticket: Option<u64>) -> Reply {
        let a = &mut self.asking;
        if let Some(h) = &mut a.hand_over
            && h.agent == agent
            && Some(h.ticket) == ticket
        {
            h.asked = Instant::now();
            return match h.done {
                None => Reply::Asked { ticket: h.ticket },
                Some(done) => {
                    a.hand_over = None;
                    if done {
                        Reply::Ok
                    } else {
                        Reply::Error {
                            message: "the user will not do it".into(),
                        }
                    }
                }
            };
        }
        if ticket.is_some() {
            return Reply::Error {
                message:
                    "you have no step with this ticket any more: a step is withdrawn, neither \
                          done nor refused, when nobody asks for its answer for a while; hand it \
                          over again if it is still needed"
                        .into(),
            };
        }
        // Another agent's answer waits for it until it is collected or forgotten.
        let taken = |h: &HandOver| h.done.is_none() || h.agent != agent;
        if a.hand_over.as_ref().is_some_and(taken) {
            return Reply::Error {
                message: "the user is busy with another step an agent asked for".into(),
            };
        }
        a.next_hand_over += 1;
        self.redraw_requested = true;
        if a.shown.is_none() {
            self.island.highlight = Highlight::on(Some(0));
            self.island.pointer = None;
        }
        let a = &mut self.asking;
        let text: String = text.chars().take(300).collect();
        a.hand_over = Some(HandOver {
            ticket: a.next_hand_over,
            agent: agent.to_string(),
            content: Content::HandOver {
                agent: agent.to_string(),
                text: text.trim().to_string(),
            },
            done: None,
            asked: Instant::now(),
            since: Instant::now(),
            screen: None,
        });
        let ticket = a.next_hand_over;
        self.settle_if_moved();
        self.schedule_hand_over_end();
        Reply::Asked { ticket }
    }

    /// Withdraws the handed-over step, answered or not, once its agent has not asked about it
    /// for a while. One timer: when it fires it waits on for what the last asking left. One
    /// still running from an earlier step fires before the new step's time and does the same.
    fn schedule_hand_over_end(&mut self) {
        if self.asking.hand_over_timer {
            return;
        }
        let wait = self
            .asking
            .hand_over_wait
            .map_or(HAND_OVER_UNASKED, |w| w.min(HAND_OVER_UNASKED));
        let timer = Timer::from_duration(wait);
        let added = self.loop_handle.insert_source(timer, move |_, _, state| {
            if let Some(h) = &state.asking.hand_over {
                let end = h.asked + wait;
                if end > Instant::now() {
                    return TimeoutAction::ToInstant(end);
                }
                state.redraw_requested |= state.hand_over_shown();
                state.asking.hand_over = None;
            }
            state.asking.hand_over_timer = false;
            TimeoutAction::Drop
        });
        match added {
            Ok(_) => self.asking.hand_over_timer = true,
            Err(e) => tracing::warn!("no timer for the handed-over step's end: {e}"),
        }
    }

    /// A key press with Super held: Enter or Backspace answer a handed-over step while no
    /// question is up. Other keys go on to the window, since the step may be typing there. One
    /// that just came up, or back into sight, takes no answer yet, and chords pressed until
    /// then (not a bare `modifier`) make it wait anew.
    pub fn hand_over_key(&mut self, code: u32, modifier: bool) -> bool {
        const KEY_BACKSPACE: u32 = 14;
        const KEY_ENTER: u32 = 28;
        if self.question_shown() || !self.hand_over_shown() {
            return false;
        }
        self.settle_if_moved();
        let settled = self.asking.settled();
        if !settled && !modifier {
            self.settle_again();
        }
        let done = match code {
            KEY_ENTER => true,
            KEY_BACKSPACE => false,
            _ => return false,
        };
        if settled && let Some(h) = &mut self.asking.hand_over {
            h.done = Some(done);
        }
        true
    }

    /// Puts the oldest waiting question on screen, or takes the answered one away. A new
    /// question's highlight starts on "Bir kez", a handed-over step's on its first row, as a
    /// keyboard selection.
    pub fn show_question(&mut self) {
        self.schedule_question_end();
        let next = self.asking.questions.shown().cloned();
        let same =
            matches!((&next, &self.asking.shown), (Some(q), Some((t, _, _))) if q.ticket == *t);
        if same || (next.is_none() && self.asking.shown.is_none()) {
            return;
        }
        self.redraw_requested = true;
        self.island.pointer = None;
        self.island.highlight = Highlight::on(Some(if next.is_some() {
            crate::island::QUESTION_START
        } else {
            0
        }));
        if next.is_none()
            && let Some(h) = &mut self.asking.hand_over
        {
            h.since = Instant::now();
        }
        self.asking.shown = next.map(|q| {
            let content = Content::Question {
                agent: q.rule.agent.clone(),
                what: describe(&q.rule),
                reason: q.reason.trim().to_string(),
            };
            (q.ticket, Instant::now(), content)
        });
        self.asking.typed_over = false;
        let typed = self
            .asking
            .typed
            .is_some_and(|t| t.elapsed() < TYPED_BEFORE);
        if typed && self.question_shown() {
            self.type_over();
        }
        self.asking.screen = None;
        self.settle_if_moved();
    }

    /// Takes the question on screen away when its time is over, also when no agent asks any
    /// more and nothing is drawn. One timer, set anew only when that moment changes.
    fn schedule_question_end(&mut self) {
        let end = self.asking.questions.shown_ends();
        if self.asking.end_timer.as_ref().map(|(at, _)| *at) == end {
            return;
        }
        if let Some((_, timer)) = self.asking.end_timer.take() {
            self.loop_handle.remove(timer);
        }
        let Some(end) = end else { return };
        let timer = Timer::from_deadline(end);
        let added = self.loop_handle.insert_source(timer, |_, _, state| {
            state.asking.end_timer = None;
            state.asking.questions.expire(Instant::now());
            state.show_question();
            TimeoutAction::Drop
        });
        match added {
            Ok(token) => self.asking.end_timer = Some((end, token)),
            Err(e) => tracing::warn!("no timer for the question's end: {e}"),
        }
    }

    /// What is up was out of sight until now, or the user is typing: its settle time starts
    /// anew.
    fn settle_again(&mut self) {
        if let Some((_, since, _)) = &mut self.asking.shown {
            *since = Instant::now();
        }
        if let Some(h) = &mut self.asking.hand_over {
            h.since = Instant::now();
        }
    }

    /// The user pressed a key that is typing, not an answer.
    pub fn note_typing(&mut self) {
        self.asking.typed = Some(Instant::now());
    }

    /// The question on screen is typed over: no row is highlighted, as once the pointer has left
    /// the list, until an arrow or the pointer brings the highlight back.
    fn type_over(&mut self) {
        self.asking.typed_over = true;
        let highlight = &mut self.island.highlight;
        highlight.pointer(highlight.row.or(Some(crate::island::QUESTION_START)));
        highlight.pointer(None);
        highlight.step(f32::INFINITY);
        self.redraw_requested = true;
    }

    /// The user's own pointer moved: on a row of the list, it picks that one.
    pub fn question_pointer(&mut self) {
        if self.island.highlight.hovering() {
            self.asking.typed_over = false;
        }
    }

    /// The screens come back: what is up settles from now, and once more from the first frame
    /// a real screen shows.
    pub fn settle_when_lit(&mut self) {
        self.asking.settle_on_frame = true;
        self.settle_again();
    }

    /// Gives what is up its screen: the focused one as it comes up, another once that one has
    /// gone. It settles there from now; with no screen at all, from when one is back and lit.
    pub fn settle_if_moved(&mut self) {
        let Some((_, on)) = self.asking.up() else {
            return;
        };
        let outputs = self.user_outputs();
        if outputs.iter().any(|o| Some(&*o.name()) == on) {
            return;
        }
        // With one screen it is there, also while an agent's has the focus.
        let focused = self.workspaces.focused_screen();
        let output = outputs.iter().find(|o| o.name() == focused);
        let screen = output.or(outputs.first()).map(|o| o.name());
        let a = &mut self.asking;
        a.settle_on_frame |= screen.is_none();
        self.redraw_requested |= screen.is_some();
        if a.shown.is_some() {
            a.screen = screen;
        } else if let Some(h) = &mut a.hand_over {
            h.screen = screen;
        }
        self.settle_again();
    }

    /// A frame is on a real screen.
    pub fn settle_on_frame(&mut self) {
        if std::mem::take(&mut self.asking.settle_on_frame) {
            self.settle_again();
        }
    }

    /// A key press of the user's own keyboard: while a question is shown every key goes here.
    /// One with a modifier held (not `plain`) answers nothing. Keys that answer nothing, and any
    /// before it has settled, are typing: the wait starts anew (a bare `modifier` is neither), and
    /// Enter and the digits answer nothing until an arrow or the pointer picks a row.
    /// Once it has been up a moment 1–4 or Esc answer, Up and Down move the highlight over
    /// the island's list and Enter picks the highlighted row; once the pointer has left the
    /// list the first of these only shows the highlight. True when it was taken.
    pub fn question_key(&mut self, code: u32, plain: bool, modifier: bool) -> bool {
        const KEY_ENTER: u32 = 28;
        const KEY_KP_ENTER: u32 = 96;
        const KEY_UP: u32 = 103;
        const KEY_DOWN: u32 = 108;
        self.settle_if_moved();
        if !self.question_shown() {
            return false;
        }
        if modifier {
            return true;
        }
        let arrow = matches!(code, KEY_UP | KEY_DOWN);
        let over = self.asking.typed_over && !arrow && code != KEY_ESC;
        if !plain || !self.asking.settled() || over {
            self.note_typing();
            self.type_over();
            self.settle_again();
            return true;
        }
        if arrow {
            self.asking.typed_over = false;
        }
        // Enter must never grant a row the user cannot see.
        if matches!(code, KEY_ENTER | KEY_KP_ENTER | KEY_UP | KEY_DOWN)
            && self.island.highlight.wake()
        {
            self.redraw_requested = true;
            return true;
        }
        let at = self.island.highlight.row.unwrap_or(0);
        let row = match code {
            KEY_ESC => 0,
            KEY_1 => 1,
            KEY_2 => 2,
            KEY_3 => 3,
            KEY_4 => 4,
            KEY_ENTER | KEY_KP_ENTER => at,
            KEY_UP | KEY_DOWN => {
                let last = crate::island::QUESTION_ROWS.len() - 1;
                self.island.pointer = None;
                self.island.highlight.key(Some(if code == KEY_UP {
                    at.saturating_sub(1)
                } else {
                    (at + 1).min(last)
                }));
                self.redraw_requested = true;
                return true;
            }
            _ => {
                self.note_typing();
                self.type_over();
                self.settle_again();
                return true;
            }
        };
        self.answer_question(row);
        true
    }

    /// Answers the question on screen with row `row` of its list (Hayır, Bir kez, 10 dakika,
    /// Bu oturumda, Her zaman).
    fn answer_question(&mut self, row: usize) {
        let answer = match row {
            1 => Answer::Once,
            2 => Answer::For(TIMED),
            3 => Answer::Session,
            4 => Answer::Always,
            _ => Answer::Deny,
        };
        let now = Instant::now();
        if let Some((rule, answer)) = self.asking.questions.answer_shown(answer, now)
            && self.asking.permissions.answer(rule, answer, now)
        {
            self.asking.write();
        }
        self.show_question();
    }

    /// The user's own click on row `row` of the island's list: it answers the question, or
    /// the handed-over step (done, or will not do it), as the row's key would.
    pub fn answer_row(&mut self, row: usize) {
        self.settle_if_moved();
        if !self.asking.settled() {
            return;
        }
        if self.question_shown() {
            self.answer_question(row);
        } else if let Some(h) = &mut self.asking.hand_over {
            h.done = Some(row == 0);
        }
    }

    /// What agents may do on the user's desktop now; with `agent`, only its own.
    pub fn grant_info(&mut self, agent: Option<&str>) -> Vec<GrantInfo> {
        self.asking.reread();
        self.asking
            .permissions
            .grants(Instant::now())
            .filter(|(r, _)| agent.is_none_or(|a| r.agent == a))
            .map(|(r, lasts)| GrantInfo {
                agent: r.agent.clone(),
                access: match r.access {
                    Access::See => "see",
                    Access::Touch => "touch",
                }
                .into(),
                target: r.target.name(),
                lasts: match lasts {
                    Lasts::Always => "always",
                    Lasts::Session => "session",
                    Lasts::Left(_) => "timed",
                }
                .into(),
                seconds_left: match lasts {
                    Lasts::Left(left) => Some(left.as_secs()),
                    _ => None,
                },
            })
            .collect()
    }

    /// Takes back grants of `agent` (all agents' without one), only those for `target` when
    /// given, and the answers not yet used; returns how many grants went.
    pub fn revoke_grants(&mut self, agent: Option<&str>, target: Option<&str>) -> usize {
        self.asking.reread();
        let target = target.map(Target::from_name);
        self.asking.questions.revoke(agent, target.as_ref());
        let (count, write) = self.asking.permissions.revoke(agent, target.as_ref());
        if write {
            self.asking.write();
        }
        count
    }

    /// Questions of stopped agents are dropped unanswered.
    pub fn drop_questions(&mut self) {
        self.redraw_requested |= self.banner_shown();
        self.asking.questions.drop_agent(None);
        self.schedule_question_end();
        self.asking.shown = None;
        self.asking.hand_over = None;
    }
}

impl State {
    /// Does `op` on the user's desktop for `agent`, once the user allows it.
    pub fn user_desktop(
        &mut self,
        agent: &str,
        op: agentwm_ipc::UserOp,
        reason: &str,
        ticket: Option<u64>,
    ) -> Reply {
        use agentwm_config::Action;
        use agentwm_ipc::UserOp;
        let error = |message: String| Reply::Error { message };
        let acting = match op {
            UserOp::HandOver { .. } => self.handing_over(agent),
            _ => self.acting(agent),
        };
        if let Err(message) = acting {
            return error(message);
        }
        if self.locked() {
            return error(
                "the user's screen is locked; nothing on their desktop can be reached now".into(),
            );
        }
        let user_screens: Vec<String> = self.user_outputs().iter().map(|o| o.name()).collect();
        let users_window = |state: &State, id: u64| {
            state
                .workspaces
                .screen_of(agentwm_layout::WindowId(id))
                .is_some_and(|s| user_screens.iter().any(|u| u == s))
        };
        // Check what can be checked before the user is bothered.
        let action = match &op {
            UserOp::Action { action } => match action.parse::<Action>() {
                Ok(
                    Action::Spawn(_)
                    | Action::Quit
                    | Action::StopAgents
                    | Action::ToggleAgentPreview
                    | Action::TakeOverAgent
                    | Action::RevokePermissions
                    | Action::OpenAgentReplay
                    | Action::StopCasts
                    | Action::NextWindow(_)
                    | Action::PreviousWindow(_)
                    | Action::PowerOffMonitors,
                ) => {
                    return error(format!(
                        "{action:?} is not for agents; to start a program use launch"
                    ));
                }
                Ok(a) => Some(a),
                Err(message) => return error(message),
            },
            _ => None,
        };
        match &op {
            UserOp::Focus { window } | UserOp::Close { window } if !users_window(self, *window) => {
                return error(format!("the user has no window {window}"));
            }
            UserOp::Screenshot {
                output: Some(name), ..
            } if !user_screens.contains(name) => {
                return error(format!("the user has no screen {name}"));
            }
            UserOp::Launch { command } if command.is_empty() => {
                return error("no program given".into());
            }
            UserOp::HandOver { text } => return self.hand_over(agent, text, ticket),
            _ => {}
        }
        if let UserOp::Screenshot {
            window: Some(w), ..
        }
        | UserOp::Input { window: w, .. }
        | UserOp::A11y { window: w, .. } = &op
            && !users_window(self, *w)
        {
            return error(format!("the user has no window {w}"));
        }
        if self.needs_relayout {
            self.relayout();
        }
        let info = |state: &State, id: u64| state.window_info().into_iter().find(|w| w.id == id);
        let app = |state: &State, id: u64| {
            Target::App(
                info(state, id)
                    .and_then(|w| w.app_id)
                    .filter(|a| !a.is_empty())
                    .unwrap_or_else(|| "?".into()),
            )
        };
        let (access, target) = match &op {
            UserOp::Screenshot {
                window: Some(w), ..
            } => (Access::See, app(self, *w)),
            UserOp::Input { window, .. } => (Access::Touch, app(self, *window)),
            UserOp::A11y { window, touch } => (
                if *touch { Access::Touch } else { Access::See },
                app(self, *window),
            ),
            UserOp::Notifications { .. } => (Access::See, Target::Notifications),
            UserOp::Clipboard { text } => (
                if text.is_some() {
                    Access::Touch
                } else {
                    Access::See
                },
                Target::Clipboard,
            ),
            UserOp::Desktop | UserOp::Screenshot { .. } => (Access::See, Target::Desktop),
            _ => (Access::Touch, Target::Desktop),
        };
        let rule = Rule {
            agent: agent.to_string(),
            access,
            target,
        };
        let act = act(&op);
        // Input would reach a window the user is typing in; the others can bring another window
        // under what they type (a password a step asks for). None is done while one is up.
        let input = matches!(op, UserOp::Input { .. } | UserOp::A11y { touch: true, .. });
        let moves = matches!(
            op,
            UserOp::Focus { .. }
                | UserOp::Close { .. }
                | UserOp::Action { .. }
                | UserOp::Launch { .. }
        );
        if (input || moves) && self.banner_shown() {
            self.asking.reread();
            let allowed = self.asking.permissions.allows(&rule, Instant::now());
            let refused = self.asking.questions.refused(&rule, Instant::now());
            let refused = refused.is_some();
            let up = self.asking.questions.shown();
            let own =
                up.is_some_and(|q| Some(q.ticket) == ticket && q.rule == rule && q.act == act);
            let up = up.map(|q| q.ticket);
            match ticket {
                // Asking after the question on screen: `may` answers that.
                _ if own && !allowed => {}
                // Its question may be answered already: it learns that, and acts, once what is
                // on screen has gone.
                Some(ticket) if own || up != Some(ticket) => return Reply::Asked { ticket },
                // Refused lately: `may` says so.
                None if !allowed && refused => {}
                _ if input || allowed => return error(ANSWERING.into()),
                _ => {}
            }
        }
        let once = match self.may(rule, &act, reason, ticket) {
            Ok(once) => once,
            Err(reply) => return reply,
        };
        self.redraw_requested |= crate::ipc::op_draws(&op);
        if self.needs_relayout {
            self.relayout();
        }
        let done = self.carry_out(agent, op, action, &user_screens);
        if self.needs_relayout {
            self.relayout();
        }
        let not_done = match done {
            Ok(reply) => return reply,
            Err(not_done) => not_done,
        };
        if let Some(once) = once
            && !matches!(not_done, NotDone::Moved(_))
        {
            self.asking.questions.give_back(once);
        }
        match (not_done, ticket) {
            // Asked for again, it goes through once the user lets go.
            (NotDone::ForNow(_), Some(ticket)) => Reply::Asked { ticket },
            (NotDone::ForNow(message) | NotDone::Refused(message) | NotDone::Moved(message), _) => {
                error(message)
            }
        }
    }

    /// Does `op`, which the user allowed. `NotDone` other than `Moved` gives the agent its
    /// yes back, so only when it got nothing of what it asked for.
    fn carry_out(
        &mut self,
        agent: &str,
        op: agentwm_ipc::UserOp,
        action: Option<agentwm_config::Action>,
        user_screens: &[String],
    ) -> Result<Reply, NotDone> {
        use agentwm_ipc::UserOp;
        let info = |state: &State, id: u64| state.window_info().into_iter().find(|w| w.id == id);
        // A picture that failed may be written in part already: that counts as done.
        let error = |message: String| Reply::Error { message };
        Ok(match op {
            UserOp::Clipboard { text: Some(text) } => {
                let seat = self.seat.clone();
                self.write_clipboard(&seat, text);
                Reply::Clipboard {
                    text: String::new(),
                }
            }
            UserOp::Clipboard { text: None } => {
                let seat = self.seat.clone();
                let text = self.read_clipboard(&seat)?;
                Reply::Clipboard { text }
            }
            UserOp::Notifications { limit } => Reply::Notifications {
                notifications: self.latest_notifications(limit.clamp(1, 50)),
            },
            UserOp::Desktop => {
                let Reply::Outputs { outputs } = self.handle_ipc(agentwm_ipc::Request::Outputs)
                else {
                    unreachable!("outputs always answer with outputs")
                };
                let mine = |o: &String| user_screens.contains(o);
                Reply::Desktop {
                    outputs: outputs.into_iter().filter(|o| mine(&o.name)).collect(),
                    workspaces: self
                        .workspace_info()
                        .into_iter()
                        .filter(|w| mine(&w.output))
                        .collect(),
                    windows: self
                        .window_info()
                        .into_iter()
                        .filter(|w| mine(&w.output))
                        .collect(),
                }
            }
            UserOp::Screenshot {
                path,
                output: _,
                window: Some(id),
            } => {
                let Some(w) = info(self, id).filter(|w| w.visible) else {
                    return Err(NotDone::Refused(format!(
                        "window {id} is not shown now; it can be brought up with user_window"
                    )));
                };
                let Reply::Outputs { outputs } = self.handle_ipc(agentwm_ipc::Request::Outputs)
                else {
                    unreachable!("outputs always answer with outputs")
                };
                let outputs: Vec<_> = outputs.into_iter().filter(|o| o.name == w.output).collect();
                match self.window_picture(&path, agentwm_layout::WindowId(id)) {
                    Ok(()) => Reply::Desktop {
                        outputs,
                        workspaces: Vec::new(),
                        windows: vec![w],
                    },
                    Err(e) => error(format!("{e:#}")),
                }
            }
            UserOp::Screenshot { path, output, .. } => {
                let name = output.unwrap_or_else(|| self.workspaces.focused_screen().to_string());
                match self.screenshot(&path, Some(&name), true) {
                    Ok(()) => Reply::Ok,
                    Err(e) => error(format!("{e:#}")),
                }
            }
            UserOp::HandOver { .. } => unreachable!("answered above"),
            UserOp::A11y { window, touch } => {
                let w = info(self, window).ok_or("the window is gone".to_string())?;
                if touch {
                    self.mark_touched(agent, agentwm_layout::WindowId(window))?;
                }
                let others = self
                    .window_info()
                    .into_iter()
                    .filter(|o| o.id != w.id && o.pid.is_some() && o.pid == w.pid)
                    .filter_map(|o| o.title)
                    .collect();
                Reply::UserA11y {
                    address: std::env::var("DBUS_SESSION_BUS_ADDRESS").ok(),
                    window: Box::new(w),
                    others,
                }
            }
            UserOp::Input { window, events } => {
                self.user_input(agent, agentwm_layout::WindowId(window), events)?;
                Reply::Ok
            }
            UserOp::Action { .. } => {
                self.run_action(action.expect("parsed above"));
                Reply::Ok
            }
            UserOp::Focus { window } => {
                self.workspaces
                    .focus_window(agentwm_layout::WindowId(window));
                self.needs_relayout = true;
                Reply::Ok
            }
            UserOp::Close { window } => {
                if let Some(t) = self
                    .windows
                    .get(&agentwm_layout::WindowId(window))
                    .and_then(|w| w.toplevel())
                {
                    t.send_close();
                }
                Reply::Ok
            }
            UserOp::Launch { command } => {
                self.spawn(&command);
                Reply::Ok
            }
        })
    }
}
