//! What agents may do outside their own screens, and the questions put to the user about it.
//!
//! There are two kinds of access, to two kinds of targets. Seeing the desktop means the list of
//! the user's windows and workspaces and pictures of whole screens; touching it means arranging
//! it: workspaces, layouts, moving, focusing, closing and starting windows. Seeing an app means
//! pictures and the accessibility tree of its windows; touching it means input into them.
//! Touching includes seeing, and seeing the desktop includes seeing every app on it.
//!
//! "Always" answers are kept in `permissions.toml`, which the user may edit; "this session"
//! ones until agentwm stops; "once" ones for the one request they were asked for.

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Access {
    See,
    Touch,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Target {
    Desktop,
    /// The windows of the app with this app id.
    App(String),
}

impl Serialize for Target {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            Target::Desktop => s.serialize_str("desktop"),
            Target::App(id) => s.serialize_str(id),
        }
    }
}

impl<'de> Deserialize<'de> for Target {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Ok(match s.as_str() {
            "desktop" => Target::Desktop,
            _ => Target::App(s),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rule {
    pub agent: String,
    pub access: Access,
    pub target: Target,
}

impl Rule {
    /// Whether this grant covers `wanted`.
    pub fn covers(&self, wanted: &Rule) -> bool {
        self.agent == wanted.agent
            && self.access >= wanted.access
            && (self.target == wanted.target
                || (self.target == Target::Desktop
                    && self.access == Access::See
                    && wanted.access == Access::See))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Once,
    Session,
    Always,
    Deny,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct File {
    #[serde(default)]
    allow: Vec<Rule>,
}

const HEADER: &str = "\
# What agents may do on your desktop without asking, written when you answer \"always\".
# access: \"see\" or \"touch\"; target: \"desktop\" or an app id. Delete a block to take it back.
";

#[derive(Debug, Default)]
pub struct Permissions {
    always: Vec<Rule>,
    session: Vec<Rule>,
}

impl Permissions {
    /// Reads the text of `permissions.toml`.
    pub fn parse(text: &str) -> Result<Permissions, String> {
        let file: File = toml::from_str(text).map_err(|e| e.to_string())?;
        Ok(Permissions {
            always: file.allow,
            session: Vec::new(),
        })
    }

    /// The text of `permissions.toml` for the "always" answers.
    pub fn to_file(&self) -> String {
        let body = toml::to_string(&File {
            allow: self.always.clone(),
        })
        .expect("rules serialize");
        format!("{HEADER}\n{body}")
    }

    /// Takes the "always" answers of `other` (a reread file), keeping this session's.
    pub fn reload(&mut self, other: Permissions) {
        self.always = other.always;
    }

    pub fn allows(&self, wanted: &Rule) -> bool {
        self.always
            .iter()
            .chain(&self.session)
            .any(|r| r.covers(wanted))
    }

    /// Records an answer; true when the file has to be written.
    pub fn answer(&mut self, rule: Rule, answer: Answer) -> bool {
        match answer {
            Answer::Once | Answer::Deny => false,
            Answer::Session => {
                self.session.push(rule);
                false
            }
            Answer::Always => {
                let new = !self.always.iter().any(|r| r.covers(&rule));
                if new {
                    self.always.retain(|r| !rule.covers(r));
                    self.always.push(rule);
                }
                new
            }
        }
    }

    pub fn rules(&self) -> impl Iterator<Item = &Rule> {
        self.always.iter().chain(&self.session)
    }
}

/// How a question stands for the agent that caused it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Waiting,
    Granted,
    Denied,
    /// Not answered in time, or the agent was stopped meanwhile.
    Expired,
}

#[derive(Debug, Clone)]
pub struct Question {
    pub ticket: u64,
    pub rule: Rule,
    /// What the agent says it wants this for, as the agent put it.
    pub reason: String,
    asked: Instant,
    status: Status,
    /// A "once" grant is used up by the request it was asked for.
    once: bool,
}

/// Questions waiting for the user, oldest first, and the answers not yet collected.
#[derive(Debug, Default)]
pub struct Questions {
    list: Vec<Question>,
    next: u64,
}

/// How long a question waits for the user, and an answer for the agent to collect it.
pub const WAIT: Duration = Duration::from_secs(120);

impl Questions {
    /// Asks, unless the same agent already waits for the same thing; returns the ticket.
    pub fn ask(&mut self, rule: Rule, reason: &str, now: Instant) -> u64 {
        self.expire(now);
        if let Some(q) = self
            .list
            .iter()
            .find(|q| q.status == Status::Waiting && q.rule == rule)
        {
            return q.ticket;
        }
        self.next += 1;
        self.list.push(Question {
            ticket: self.next,
            rule,
            reason: reason.chars().take(200).collect(),
            asked: now,
            status: Status::Waiting,
            once: false,
        });
        self.next
    }

    /// The question on screen: the oldest still waiting.
    pub fn shown(&self) -> Option<&Question> {
        self.list.iter().find(|q| q.status == Status::Waiting)
    }

    /// Answers the question on screen; returns its rule and the answer for [`Permissions`].
    pub fn answer_shown(&mut self, answer: Answer, now: Instant) -> Option<(Rule, Answer)> {
        let q = self.list.iter_mut().find(|q| q.status == Status::Waiting)?;
        q.status = match answer {
            Answer::Deny => Status::Denied,
            _ => Status::Granted,
        };
        q.once = answer == Answer::Once;
        q.asked = now;
        Some((q.rule.clone(), answer))
    }

    /// The state of `ticket` for `agent`. A collected "once" grant lets one request through
    /// (true in the second field) and is then gone.
    pub fn collect(&mut self, agent: &str, ticket: u64, now: Instant) -> (Status, bool) {
        self.expire(now);
        let Some(i) = self
            .list
            .iter()
            .position(|q| q.ticket == ticket && q.rule.agent == agent)
        else {
            return (Status::Expired, false);
        };
        let q = &self.list[i];
        let status = q.status;
        let once = q.once;
        if status != Status::Waiting {
            self.list.remove(i);
        }
        (status, once && status == Status::Granted)
    }

    /// Drops every question of `agent` (it was stopped), or of all agents.
    pub fn drop_agent(&mut self, agent: Option<&str>) {
        self.list
            .retain(|q| agent.is_some_and(|a| q.rule.agent != a));
    }

    fn expire(&mut self, now: Instant) {
        self.list
            .retain(|q| now.saturating_duration_since(q.asked) < WAIT);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(agent: &str, access: Access, target: Target) -> Rule {
        Rule {
            agent: agent.into(),
            access,
            target,
        }
    }

    fn app(id: &str) -> Target {
        Target::App(id.into())
    }

    #[test]
    fn grants_cover_less_and_never_another_agent() {
        use Access::*;
        let mut p = Permissions::default();
        p.answer(rule("claude", Touch, app("firefox")), Answer::Session);
        p.answer(rule("claude", See, Target::Desktop), Answer::Session);
        assert!(p.allows(&rule("claude", See, app("firefox"))));
        assert!(p.allows(&rule("claude", Touch, app("firefox"))));
        assert!(
            p.allows(&rule("claude", See, app("kate"))),
            "seeing the desktop shows every app"
        );
        assert!(!p.allows(&rule("claude", Touch, app("kate"))));
        assert!(!p.allows(&rule("claude", Touch, Target::Desktop)));
        assert!(!p.allows(&rule("codex", See, app("firefox"))));

        let mut q = Permissions::default();
        q.answer(rule("claude", Touch, Target::Desktop), Answer::Session);
        assert!(q.allows(&rule("claude", See, Target::Desktop)));
        assert!(
            !q.allows(&rule("claude", Touch, app("firefox"))),
            "arranging the desktop is not typing into an app"
        );
    }

    #[test]
    fn only_always_reaches_the_file_and_it_reads_back() {
        let mut p = Permissions::default();
        assert!(!p.answer(rule("claude", Access::See, app("kate")), Answer::Once));
        assert!(!p.answer(rule("claude", Access::See, app("kate")), Answer::Deny));
        assert!(!p.allows(&rule("claude", Access::See, app("kate"))));
        assert!(!p.answer(rule("claude", Access::See, app("dolphin")), Answer::Session));
        assert!(p.answer(rule("claude", Access::See, app("kate")), Answer::Always));
        assert!(p.answer(rule("claude", Access::Touch, app("kate")), Answer::Always));
        assert!(
            !p.answer(rule("claude", Access::See, app("kate")), Answer::Always),
            "already covered"
        );
        let text = p.to_file();
        assert!(text.starts_with("# What agents may do"));
        let back = Permissions::parse(&text).unwrap();
        assert_eq!(
            back.rules().cloned().collect::<Vec<_>>(),
            [rule("claude", Access::Touch, app("kate"))],
            "the narrower rule went away, the session one stayed out: {text}"
        );
        let mut p = p;
        p.reload(Permissions::parse("").unwrap());
        assert!(!p.allows(&rule("claude", Access::See, app("kate"))));
        assert!(p.allows(&rule("claude", Access::See, app("dolphin"))));
        assert!(
            Permissions::parse(
                "[[allow]]\nagent = \"x\"\naccess = \"everything\"\ntarget = \"desktop\""
            )
            .is_err()
        );
    }

    #[test]
    fn questions_wait_in_order_and_answers_are_collected_once() {
        let t0 = Instant::now();
        let mut q = Questions::default();
        let a = q.ask(
            rule("claude", Access::Touch, Target::Desktop),
            "arrange",
            t0,
        );
        let b = q.ask(rule("codex", Access::See, app("kate")), "look", t0);
        assert_eq!(
            q.ask(rule("claude", Access::Touch, Target::Desktop), "again", t0),
            a
        );
        assert_eq!(q.shown().unwrap().ticket, a);
        assert_eq!(q.collect("claude", a, t0), (Status::Waiting, false));
        assert_eq!(
            q.collect("codex", a, t0),
            (Status::Expired, false),
            "not codex's ticket"
        );

        assert_eq!(q.answer_shown(Answer::Once, t0).unwrap().1, Answer::Once);
        assert_eq!(q.shown().unwrap().ticket, b);
        assert_eq!(q.collect("claude", a, t0), (Status::Granted, true));
        assert_eq!(
            q.collect("claude", a, t0),
            (Status::Expired, false),
            "used up"
        );

        q.answer_shown(Answer::Deny, t0);
        assert!(q.shown().is_none());
        assert_eq!(q.collect("codex", b, t0), (Status::Denied, false));

        let c = q.ask(rule("claude", Access::See, app("x")), "", t0);
        assert_eq!(q.collect("claude", c, t0 + WAIT), (Status::Expired, false));
        let d = q.ask(rule("claude", Access::See, app("x")), "", t0);
        q.drop_agent(Some("claude"));
        assert!(q.shown().is_none());
        assert_eq!(q.collect("claude", d, t0), (Status::Expired, false));
    }
}
