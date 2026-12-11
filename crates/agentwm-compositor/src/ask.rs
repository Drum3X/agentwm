//! Agents asking the user for access to their desktop: the question on screen, the user's
//! answer from their own keyboard, and `permissions.toml`.
//!
//! While a question is shown the user's keyboard goes to it alone, and agents' input waits.
//! Agent input never takes this path: it goes through the agents' own seats.

use std::{
    path::PathBuf,
    time::{Duration, Instant, SystemTime},
};

use agentwm_agent::permissions::{Access, Answer, Permissions, Rule, Status, Target};
use agentwm_ipc::Reply;

use crate::{
    notice::{Notice, NoticeKind},
    state::State,
};

/// Keys pressed this soon after a question appears answer nothing: the user was typing.
const SETTLE: Duration = Duration::from_millis(600);

// evdev codes.
const KEY_ESC: u32 = 1;
const KEY_1: u32 = 2;
const KEY_2: u32 = 3;
const KEY_3: u32 = 4;

#[derive(Default)]
pub struct Asking {
    pub permissions: Permissions,
    pub questions: agentwm_agent::permissions::Questions,
    file: Option<PathBuf>,
    /// The file's modification time when last read, to take in the user's edits.
    stamp: Option<SystemTime>,
    /// The question on screen, when it appeared, and its banner.
    shown: Option<(u64, Instant, Notice)>,
}

impl Asking {
    pub fn new(file: Option<PathBuf>) -> Asking {
        let mut asking = Asking {
            file,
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
    pub fn notice_mut(&mut self) -> Option<&mut Notice> {
        self.shown.as_mut().map(|(_, _, n)| n)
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

/// `permissions.toml` next to the config file.
pub fn permissions_file(config: Option<&std::path::Path>) -> Option<PathBuf> {
    Some(config?.parent()?.join("permissions.toml"))
}

fn describe(rule: &Rule) -> String {
    match (&rule.access, &rule.target) {
        (Access::See, Target::Desktop) => {
            "see your desktop: your windows, workspaces and screens".into()
        }
        (Access::Touch, Target::Desktop) => {
            "arrange your desktop: workspaces, layouts, and moving, focusing, closing and \
             starting windows"
                .into()
        }
        (Access::See, Target::App(id)) => format!("see the windows of {id}"),
        (Access::Touch, Target::App(id)) => format!("click and type in the windows of {id}"),
    }
}

impl State {
    /// Whether `agent` may do what `rule` says now. Otherwise the reply to send: the ticket of
    /// the question put to the user (pass it back to learn the answer), or a refusal.
    pub fn may(&mut self, rule: Rule, reason: &str, ticket: Option<u64>) -> Result<(), Reply> {
        let now = Instant::now();
        self.asking.reread();
        if self.asking.permissions.allows(&rule) {
            return Ok(());
        }
        if let Some(ticket) = ticket {
            let collected = self.asking.questions.collect(&rule.agent, ticket, now);
            // Collecting drops questions that waited too long; the banner follows.
            self.show_question();
            match collected {
                (Status::Granted, _) => return Ok(()),
                (Status::Waiting, _) => return Err(Reply::Asked { ticket }),
                (Status::Denied, _) => {
                    return Err(Reply::Error {
                        message: "the user said no".into(),
                    });
                }
                (Status::Expired, _) => {}
            }
        }
        let ticket = self.asking.questions.ask(rule, reason, now);
        self.show_question();
        Err(Reply::Asked { ticket })
    }

    pub fn question_shown(&self) -> bool {
        self.asking.shown.is_some()
    }

    /// Puts the oldest waiting question on screen, or takes the answered one away.
    pub fn show_question(&mut self) {
        let next = self.asking.questions.shown().cloned();
        let same =
            matches!((&next, &self.asking.shown), (Some(q), Some((t, _, _))) if q.ticket == *t);
        if same {
            return;
        }
        self.asking.shown = next.map(|q| {
            let reason = if q.reason.trim().is_empty() {
                String::new()
            } else {
                format!("\nIt says: {}", q.reason.trim())
            };
            let text = format!(
                "Agent {} asks to {}.{reason}\n\n1  once      2  this session      3  always      Esc  no",
                q.rule.agent,
                describe(&q.rule)
            );
            (q.ticket, Instant::now(), Notice::new(NoticeKind::Question, text))
        });
    }

    /// A key press of the user's own keyboard: while a question is shown every key goes here,
    /// and 1, 2, 3 or Esc answer once it has been up a moment. True when it was taken.
    pub fn question_key(&mut self, code: u32) -> bool {
        let Some((_, since, _)) = &self.asking.shown else {
            return false;
        };
        if since.elapsed() < SETTLE {
            return true;
        }
        let answer = match code {
            KEY_1 => Answer::Once,
            KEY_2 => Answer::Session,
            KEY_3 => Answer::Always,
            KEY_ESC => Answer::Deny,
            _ => return true,
        };
        if let Some((rule, answer)) = self.asking.questions.answer_shown(answer, Instant::now())
            && self.asking.permissions.answer(rule, answer)
        {
            self.asking.write();
        }
        self.asking.shown = None;
        self.show_question();
        true
    }

    /// Questions of stopped agents are dropped unanswered.
    pub fn drop_questions(&mut self) {
        self.asking.questions.drop_agent(None);
        self.asking.shown = None;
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
        if let Err(message) = self.acting(agent) {
            return error(message);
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
                    | Action::TakeOverAgent,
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
            _ => {}
        }
        let access = match op {
            UserOp::Desktop | UserOp::Screenshot { .. } => Access::See,
            _ => Access::Touch,
        };
        let rule = Rule {
            agent: agent.to_string(),
            access,
            target: Target::Desktop,
        };
        if let Err(reply) = self.may(rule, reason, ticket) {
            return reply;
        }
        if self.needs_relayout {
            self.relayout();
        }
        let reply = match op {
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
            UserOp::Screenshot { path, output } => {
                let name = output.unwrap_or_else(|| self.workspaces.focused_screen().to_string());
                match self.screenshot(&path, Some(&name)) {
                    Ok(()) => Reply::Ok,
                    Err(e) => error(format!("{e:#}")),
                }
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
        };
        if self.needs_relayout {
            self.relayout();
        }
        reply
    }
}
