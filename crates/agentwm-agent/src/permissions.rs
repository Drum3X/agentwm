//! What agents may do outside their own screens, and the questions put to the user about it.
//!
//! There are two kinds of access, to two kinds of targets. Seeing the desktop means the list of
//! the user's windows and workspaces and pictures of whole screens; touching it means arranging
//! it: workspaces, layouts, moving, focusing, closing and starting windows. Seeing an app means
//! pictures and the accessibility tree of its windows; touching it means input into them.
//! Touching includes seeing, and seeing the desktop includes seeing every app on it, not the
//! user's notifications or clipboard, which are asked for on their own.
//!
//! "Always" answers are kept in `permissions.toml`, which the user may edit; "this session"
//! ones until agentwm stops; timed ones until their time is up; "once" ones for the one request
//! they were asked for. The user can list every grant and take any of them back.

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
    /// The notifications programs send the user.
    Notifications,
    /// The user's clipboard: seeing reads it, touching writes it.
    Clipboard,
}

/// Before the id of an app that calls itself like one of the other targets.
const APP: &str = "app:";

impl Target {
    /// The name in `permissions.toml` and for the user. A program picks its own app id, so one
    /// named "desktop" must not read back as the desktop.
    pub fn name(&self) -> String {
        match self {
            Target::Desktop => "desktop".into(),
            Target::Notifications => "notifications".into(),
            Target::Clipboard => "clipboard".into(),
            Target::App(id) => match Target::from_name(id) {
                Target::App(same) if same == *id => same,
                _ => format!("{APP}{id}"),
            },
        }
    }

    pub fn from_name(name: &str) -> Target {
        match name {
            "desktop" => Target::Desktop,
            "notifications" => Target::Notifications,
            "clipboard" => Target::Clipboard,
            id => Target::App(id.strip_prefix(APP).unwrap_or(id).to_string()),
        }
    }
}

impl Serialize for Target {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.name())
    }
}

impl<'de> Deserialize<'de> for Target {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(Target::from_name(&String::deserialize(d)?))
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
                    && matches!(wanted.target, Target::App(_))
                    && self.access == Access::See
                    && wanted.access == Access::See))
    }

    /// Whether taking back what `agent` (any without one) may do with `target` (likewise)
    /// means this rule.
    fn belongs_to(&self, agent: Option<&str>, target: Option<&Target>) -> bool {
        agent.is_none_or(|a| self.agent == a) && target.is_none_or(|t| self.target == *t)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Once,
    /// Until agentwm stops or this much time has passed, whichever comes first.
    For(Duration),
    Session,
    Always,
    Deny,
}

/// How long a grant lasts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lasts {
    Always,
    Session,
    /// This much longer.
    Left(Duration),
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
    /// With the moment a timed grant runs out.
    session: Vec<(Rule, Option<Instant>)>,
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

    pub fn allows(&self, wanted: &Rule, now: Instant) -> bool {
        self.grants(now).any(|(r, _)| r.covers(wanted))
    }

    /// Records an answer; true when the file has to be written.
    pub fn answer(&mut self, rule: Rule, answer: Answer, now: Instant) -> bool {
        match answer {
            Answer::Once | Answer::Deny => false,
            Answer::Session => {
                self.session.push((rule, None));
                false
            }
            Answer::For(time) => {
                self.session.push((rule, Some(now + time)));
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

    /// Every grant still in force, "always" ones first.
    pub fn grants(&self, now: Instant) -> impl Iterator<Item = (&Rule, Lasts)> {
        let always = self.always.iter().map(|r| (r, Lasts::Always));
        let session = self
            .session
            .iter()
            .filter_map(move |(r, until)| match until {
                None => Some((r, Lasts::Session)),
                Some(until) => (*until > now).then(|| (r, Lasts::Left(*until - now))),
            });
        always.chain(session)
    }

    /// Takes back the grants of `agent` (every agent's without one), only those for `target`
    /// when given. Returns how many went and whether the file has to be written.
    pub fn revoke(&mut self, agent: Option<&str>, target: Option<&Target>) -> (usize, bool) {
        let goes = |r: &Rule| r.belongs_to(agent, target);
        let (always, session) = (self.always.len(), self.session.len());
        self.always.retain(|r| !goes(r));
        self.session.retain(|(r, _)| !goes(r));
        let from_file = always - self.always.len();
        (from_file + session - self.session.len(), from_file > 0)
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
    /// What exactly it was asked for, in the caller's words: a "once" is good for that alone.
    pub act: String,
    /// What the agent says it wants this for, as the agent put it.
    pub reason: String,
    asked: Instant,
    status: Status,
    /// A "once" grant is used up by the request it was asked for.
    once: bool,
}

impl Question {
    /// Whether it holds a "once" nothing was done with yet.
    fn unused(&self) -> bool {
        self.once && self.status == Status::Granted
    }
}

/// Questions waiting for the user, oldest first, and the answers not yet collected.
#[derive(Debug)]
pub struct Questions {
    list: Vec<Question>,
    next: u64,
    wait: Duration,
    /// What the user said no to, and when: not asked again for `refusal`.
    refused: Vec<(Rule, Instant)>,
    refusal: Duration,
}

/// How long a question waits for the user, and an answer for the agent to collect it.
pub const WAIT: Duration = Duration::from_secs(120);

/// How long the user's no keeps the same agent from asking for the same thing again.
pub const REFUSAL: Duration = Duration::from_secs(5 * 60);

impl Default for Questions {
    fn default() -> Self {
        Questions::with_wait(WAIT)
    }
}

impl Questions {
    /// Questions that wait `wait` instead of [`WAIT`], never longer than it.
    pub fn with_wait(wait: Duration) -> Self {
        Questions {
            list: Vec::new(),
            next: 0,
            wait: wait.min(WAIT),
            refused: Vec::new(),
            refusal: REFUSAL,
        }
    }

    /// A no that holds for `refusal` instead of [`REFUSAL`]: never longer, nor under a second.
    pub fn with_refusal(self, refusal: Duration) -> Self {
        Questions {
            refusal: refusal.clamp(Duration::from_secs(1), REFUSAL),
            ..self
        }
    }

    /// How much longer `rule` may not be asked for, since the user said no to exactly that.
    pub fn refused(&self, rule: &Rule, now: Instant) -> Option<Duration> {
        let (_, at) = self.refused.iter().rev().find(|(r, _)| r == rule)?;
        (*at + self.refusal)
            .checked_duration_since(now)
            .filter(|left| !left.is_zero())
    }

    /// Asks for `act`, which needs `rule`, unless the same agent already waits for exactly that
    /// or has a "once" for it that is not used yet; returns the ticket.
    pub fn ask_for(&mut self, rule: Rule, act: &str, reason: &str, now: Instant) -> u64 {
        self.expire(now);
        if let Some(q) = self
            .list
            .iter()
            .find(|q| (q.status == Status::Waiting || q.unused()) && q.rule == rule && q.act == act)
        {
            return q.ticket;
        }
        self.next += 1;
        self.list.push(Question {
            ticket: self.next,
            rule,
            act: act.to_string(),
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

    /// When the question on screen has waited long enough: [`Self::expire`] then drops it.
    pub fn shown_ends(&self) -> Option<Instant> {
        self.shown().map(|q| q.asked + self.wait)
    }

    /// Answers the question on screen; returns its rule and the answer for [`Permissions`].
    /// An answer that comes when the question's time is over counts for nothing, and never for
    /// the question behind it. A no, or a lasting yes, is about the whole rule: it answers the
    /// agent's other open questions about it too.
    pub fn answer_shown(&mut self, answer: Answer, now: Instant) -> Option<(Rule, Answer)> {
        if self.shown_ends()? <= now {
            self.expire(now);
            return None;
        }
        let q = self.list.iter_mut().find(|q| q.status == Status::Waiting)?;
        q.status = match answer {
            Answer::Deny => Status::Denied,
            _ => Status::Granted,
        };
        q.once = answer == Answer::Once;
        q.asked = now;
        let (rule, status) = (q.rule.clone(), q.status);
        for q in &mut self.list {
            let answered = match answer {
                Answer::Once => false,
                Answer::Deny => q.rule == rule,
                _ => rule.covers(&q.rule),
            };
            if answered && q.status == Status::Waiting {
                q.status = status;
                q.asked = now;
            }
        }
        if answer == Answer::Deny {
            let refusal = self.refusal;
            self.refused.retain(|(_, at)| now < *at + refusal);
            self.refused.push((rule.clone(), now));
        }
        Some((rule, answer))
    }

    /// The state of `ticket` for a request to do `act`, which needs `wanted`: it answers only
    /// for exactly what the user was asked, and stays as it was for anything else. A collected "once" grant
    /// lets one request through: it is taken out and handed over, to [`Self::give_back`] when
    /// that request was not done after all. A lasting one is up to [`Permissions`] alone.
    pub fn take_for(
        &mut self,
        wanted: &Rule,
        act: &str,
        ticket: u64,
        now: Instant,
    ) -> (Status, Option<Question>) {
        self.expire(now);
        let Some(i) = self
            .list
            .iter()
            .position(|q| q.ticket == ticket && q.rule == *wanted && q.act == act)
        else {
            return (Status::Expired, None);
        };
        let status = self.list[i].status;
        if status == Status::Waiting {
            return (status, None);
        }
        (status, Some(self.list.remove(i)).filter(Question::unused))
    }

    /// The request a "once" was taken for was not done: it is good again for the rest of its
    /// time, still for one request.
    pub fn give_back(&mut self, once: Question) {
        self.list.push(once);
    }

    /// Drops every question of `agent` (it was stopped), or of all agents.
    pub fn drop_agent(&mut self, agent: Option<&str>) {
        self.list
            .retain(|q| agent.is_some_and(|a| q.rule.agent != a));
    }

    /// Drops the uncollected yeses that [`Permissions::revoke`] with the same arguments takes
    /// back. Open questions and noes stay.
    pub fn revoke(&mut self, agent: Option<&str>, target: Option<&Target>) {
        self.list
            .retain(|q| q.status != Status::Granted || !q.rule.belongs_to(agent, target));
    }

    /// Drops the questions, and the answers nobody collected, whose time is over.
    pub fn expire(&mut self, now: Instant) {
        self.list.retain(|q| now < q.asked + self.wait);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// For the tests where every request about a rule is the same one.
    impl Questions {
        fn ask(&mut self, rule: Rule, reason: &str, now: Instant) -> u64 {
            self.ask_for(rule, "", reason, now)
        }

        fn take(&mut self, wanted: &Rule, t: u64, now: Instant) -> (Status, Option<Question>) {
            self.take_for(wanted, "", t, now)
        }

        /// The state of a ticket, and whether it lets one request through.
        fn collect(&mut self, wanted: &Rule, ticket: u64, now: Instant) -> (Status, bool) {
            let (status, once) = self.take(wanted, ticket, now);
            (status, once.is_some())
        }
    }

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
        let t = Instant::now();
        let mut p = Permissions::default();
        p.answer(rule("claude", Touch, app("firefox")), Answer::Session, t);
        p.answer(rule("claude", See, Target::Desktop), Answer::Session, t);
        assert!(p.allows(&rule("claude", See, app("firefox")), t));
        assert!(p.allows(&rule("claude", Touch, app("firefox")), t));
        assert!(
            p.allows(&rule("claude", See, app("kate")), t),
            "seeing the desktop shows every app"
        );
        assert!(!p.allows(&rule("claude", Touch, app("kate")), t));
        assert!(!p.allows(&rule("claude", Touch, Target::Desktop), t));
        assert!(!p.allows(&rule("codex", See, app("firefox")), t));

        let mut q = Permissions::default();
        q.answer(rule("claude", Touch, Target::Desktop), Answer::Session, t);
        assert!(q.allows(&rule("claude", See, Target::Desktop), t));
        assert!(
            !q.allows(&rule("claude", Touch, app("firefox")), t),
            "arranging the desktop is not typing into an app"
        );
    }

    #[test]
    fn only_always_reaches_the_file_and_it_reads_back() {
        let t = Instant::now();
        let mut p = Permissions::default();
        assert!(!p.answer(rule("claude", Access::See, app("kate")), Answer::Once, t));
        assert!(!p.answer(rule("claude", Access::See, app("kate")), Answer::Deny, t));
        assert!(!p.allows(&rule("claude", Access::See, app("kate")), t));
        assert!(!p.answer(
            rule("claude", Access::See, app("dolphin")),
            Answer::Session,
            t
        ));
        assert!(p.answer(rule("claude", Access::See, app("kate")), Answer::Always, t));
        assert!(p.answer(
            rule("claude", Access::Touch, app("kate")),
            Answer::Always,
            t
        ));
        assert!(
            !p.answer(rule("claude", Access::See, app("kate")), Answer::Always, t),
            "already covered"
        );
        let text = p.to_file();
        assert!(text.starts_with("# What agents may do"));
        let back = Permissions::parse(&text).unwrap();
        assert_eq!(
            back.grants(t).map(|(r, _)| r.clone()).collect::<Vec<_>>(),
            [rule("claude", Access::Touch, app("kate"))],
            "the narrower rule went away, the session one stayed out: {text}"
        );
        p.reload(Permissions::parse("").unwrap());
        assert!(!p.allows(&rule("claude", Access::See, app("kate")), t));
        assert!(p.allows(&rule("claude", Access::See, app("dolphin")), t));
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
        assert_eq!(
            q.collect(&rule("claude", Access::Touch, Target::Desktop), a, t0),
            (Status::Waiting, false)
        );
        assert_eq!(
            q.collect(&rule("codex", Access::Touch, Target::Desktop), a, t0),
            (Status::Expired, false),
            "not codex's ticket"
        );

        assert_eq!(q.answer_shown(Answer::Once, t0).unwrap().1, Answer::Once);
        assert_eq!(q.shown().unwrap().ticket, b);
        assert_eq!(
            q.collect(&rule("claude", Access::Touch, Target::Desktop), a, t0),
            (Status::Granted, true)
        );
        assert_eq!(
            q.collect(&rule("claude", Access::Touch, Target::Desktop), a, t0),
            (Status::Expired, false),
            "used up"
        );

        q.answer_shown(Answer::Deny, t0);
        assert!(q.shown().is_none());
        assert_eq!(
            q.collect(&rule("codex", Access::See, app("kate")), b, t0),
            (Status::Denied, false)
        );

        let c = q.ask(rule("claude", Access::See, app("x")), "", t0);
        assert_eq!(
            q.collect(&rule("claude", Access::See, app("x")), c, t0 + WAIT),
            (Status::Expired, false)
        );
        let d = q.ask(rule("claude", Access::See, app("x")), "", t0);
        q.drop_agent(Some("claude"));
        assert!(q.shown().is_none());
        assert_eq!(
            q.collect(&rule("claude", Access::See, app("x")), d, t0),
            (Status::Expired, false)
        );
    }

    #[test]
    fn a_no_holds_for_its_time_for_that_agent_and_rule_alone() {
        use Access::*;
        let t = Instant::now();
        let s = Duration::from_secs;
        let kate = rule("claude", Touch, app("kate"));
        let others = [
            rule("codex", Touch, app("kate")),
            rule("claude", See, app("kate")),
            rule("claude", Touch, app("foot")),
            rule("claude", Touch, Target::Desktop),
        ];
        let mut q = Questions::default();
        q.ask(kate.clone(), "", t);
        q.answer_shown(Answer::Deny, t + s(10)).unwrap();
        assert_eq!(q.refused(&kate, t + s(10)), Some(REFUSAL));
        assert_eq!(
            q.refused(&kate, t + s(309)),
            Some(s(1)),
            "looking adds none"
        );
        assert_eq!(q.refused(&kate, t + s(310)), None);
        for other in &others {
            assert_eq!(q.refused(other, t + s(10)), None, "{other:?}");
        }
        // Another no meanwhile leaves this one, and taking rights back is no answer.
        q.ask(others[0].clone(), "", t + s(20));
        q.answer_shown(Answer::Deny, t + s(20)).unwrap();
        q.revoke(None, None);
        q.drop_agent(None);
        assert_eq!(q.refused(&kate, t + s(309)), Some(s(1)));

        // A yes, a question that ran out (also when the no comes too late) or was dropped.
        for answer in [
            Answer::Once,
            Answer::For(s(1)),
            Answer::Session,
            Answer::Always,
        ] {
            let mut q = Questions::default();
            q.ask(kate.clone(), "", t);
            q.answer_shown(answer, t).unwrap();
            assert_eq!(q.refused(&kate, t), None);
        }
        let mut q = Questions::default();
        q.ask(kate.clone(), "", t);
        assert!(q.answer_shown(Answer::Deny, t + WAIT).is_none());
        assert_eq!(q.refused(&kate, t + WAIT), None);
        q.ask(kate.clone(), "", t);
        q.drop_agent(None);
        assert_eq!(q.refused(&kate, t), None);

        // Shortened, never lengthened or taken away.
        for (given, held) in [(0, s(1)), (2, s(2)), (3600, REFUSAL)] {
            let mut q = Questions::default().with_refusal(s(given));
            q.ask(kate.clone(), "", t);
            q.answer_shown(Answer::Deny, t).unwrap();
            assert_eq!(q.refused(&kate, t), Some(held));
        }
    }

    #[test]
    fn a_once_given_back_is_good_for_its_rule_and_time_and_one_request() {
        let t = Instant::now();
        let s = Duration::from_secs;
        let kate = rule("claude", Access::Touch, app("kate"));
        let foot = rule("claude", Access::Touch, app("foot"));
        let mut q = Questions::default();
        let ticket = q.ask(kate.clone(), "", t);
        q.answer_shown(Answer::Once, t).unwrap();
        for _ in 0..2 {
            let once = q.take(&kate, ticket, t + s(1)).1.expect("the yes");
            // While it is out it is nobody else's.
            assert_eq!(q.collect(&kate, ticket, t + s(1)), (Status::Expired, false));
            q.give_back(once);
        }
        assert_eq!(q.collect(&foot, ticket, t + s(1)), (Status::Expired, false));
        // Asked for again it is found, not asked anew; another rule is.
        assert_eq!(q.ask(kate.clone(), "", t + s(1)), ticket);
        assert!(q.shown().is_none());
        assert_ne!(q.ask(foot.clone(), "", t + s(1)), ticket);
        assert_eq!(q.collect(&kate, ticket, t + s(1)), (Status::Granted, true));
        assert_ne!(q.ask(kate.clone(), "", t + s(1)), ticket, "used twice");

        // Its time runs on, and taking rights back takes it too.
        for revoked in [false, true] {
            let mut q = Questions::default();
            let ticket = q.ask(kate.clone(), "", t);
            q.answer_shown(Answer::Once, t).unwrap();
            let once = q.take(&kate, ticket, t + WAIT - s(1)).1.unwrap();
            q.give_back(once);
            if revoked {
                q.revoke(Some("claude"), None);
            }
            let later = if revoked { t } else { t + WAIT };
            assert_eq!(q.collect(&kate, ticket, later), (Status::Expired, false));
        }
    }

    #[test]
    fn a_once_is_good_for_what_was_asked_and_other_answers_for_the_whole_rule() {
        let t = Instant::now();
        let desktop = rule("claude", Access::Touch, Target::Desktop);
        let codex = rule("codex", Access::Touch, Target::Desktop);
        let start = || {
            let mut q = Questions::default();
            let focus = q.ask_for(desktop.clone(), "focus 1", "look at it", t);
            let close = q.ask_for(desktop.clone(), "close 1", "tidy up", t);
            let other = q.ask_for(codex.clone(), "close 1", "", t);
            assert_ne!(focus, close);
            assert_eq!(q.ask_for(desktop.clone(), "focus 1", "", t), focus);
            (q, focus, close, other)
        };

        let (mut q, focus, close, _) = start();
        q.answer_shown(Answer::Once, t).unwrap();
        let shown = q.shown().unwrap();
        assert_eq!((shown.ticket, &*shown.reason), (close, "tidy up"));
        let (status, once) = q.take_for(&desktop, "close 1", focus, t);
        assert_eq!((status, once.is_none()), (Status::Expired, true));
        let (status, once) = q.take_for(&desktop, "close 1", close, t);
        assert_eq!((status, once.is_none()), (Status::Waiting, true));
        // Not used yet, it is no answer to another request either.
        assert_ne!(q.ask_for(desktop.clone(), "launch", "", t), focus);
        assert!(q.take_for(&desktop, "focus 1", focus, t).1.is_some());

        for (answer, status) in [
            (Answer::Deny, Status::Denied),
            (Answer::Session, Status::Granted),
        ] {
            let (mut q, focus, close, other) = start();
            q.answer_shown(answer, t).unwrap();
            assert_eq!(q.shown().unwrap().ticket, other);
            for (act, ticket) in [("focus 1", focus), ("close 1", close)] {
                let (got, once) = q.take_for(&desktop, act, ticket, t);
                assert_eq!((got, once.is_none()), (status, true), "{answer:?} {act}");
            }
        }
    }

    #[test]
    fn a_question_ends_on_time_and_the_next_one_comes_up() {
        let t0 = Instant::now();
        let ms = Duration::from_millis;
        let mut q = Questions::default();
        assert_eq!(q.shown_ends(), None);
        let wanted = rule("claude", Access::See, app("kate"));
        let a = q.ask(wanted.clone(), "", t0);
        let b = q.ask(rule("codex", Access::See, app("kate")), "", t0 + ms(5000));
        // Neither asking again nor another agent moves the end.
        assert_eq!(q.ask(wanted.clone(), "", t0 + ms(9000)), a);
        assert_eq!(
            q.collect(&rule("claude", Access::See, app("kate")), a, t0 + ms(9000))
                .0,
            Status::Waiting
        );
        assert_eq!(
            q.collect(&rule("codex", Access::See, app("kate")), a, t0 + ms(9000))
                .0,
            Status::Expired
        );
        assert_eq!(q.shown_ends(), Some(t0 + WAIT));

        q.expire(t0 + WAIT - ms(1));
        assert_eq!(q.shown().unwrap().ticket, a);
        q.expire(t0 + WAIT);
        assert_eq!(q.shown().unwrap().ticket, b);
        assert_eq!(q.shown_ends(), Some(t0 + ms(5000) + WAIT));
        q.expire(t0 + ms(5000) + WAIT);
        assert!(q.shown().is_none());
        assert_eq!(q.shown_ends(), None);

        let mut short = Questions::with_wait(ms(10));
        short.ask(wanted.clone(), "", t0);
        assert_eq!(short.shown_ends(), Some(t0 + ms(10)));
        let mut long = Questions::with_wait(WAIT * 2);
        long.ask(wanted, "", t0);
        assert_eq!(long.shown_ends(), Some(t0 + WAIT), "never longer");
    }

    #[test]
    fn a_late_answer_grants_nothing_and_not_the_next_question_either() {
        let t0 = Instant::now();
        let ms = Duration::from_millis;
        for answer in [
            Answer::Once,
            Answer::For(WAIT),
            Answer::Session,
            Answer::Always,
        ] {
            let mut q = Questions::default();
            let a = q.ask(rule("claude", Access::See, app("kate")), "", t0);
            let b = q.ask(rule("codex", Access::See, app("kate")), "", t0 + ms(5000));
            // Nothing dropped the question yet: the timer has not run.
            assert_eq!(q.shown().unwrap().ticket, a);
            assert_eq!(q.answer_shown(answer, t0 + WAIT), None);
            assert_eq!(
                q.collect(&rule("claude", Access::See, app("kate")), a, t0 + WAIT),
                (Status::Expired, false)
            );
            assert_eq!(q.shown().unwrap().ticket, b);
            assert_eq!(
                q.collect(&rule("codex", Access::See, app("kate")), b, t0 + WAIT),
                (Status::Waiting, false)
            );
            let in_time = t0 + ms(4999) + WAIT;
            assert!(q.answer_shown(answer, in_time).is_some());
            assert_eq!(
                q.collect(&rule("codex", Access::See, app("kate")), b, in_time)
                    .0,
                Status::Granted
            );
        }
    }

    #[test]
    fn timed_grants_run_out_and_any_grant_can_be_taken_back() {
        use Access::*;
        let t = Instant::now();
        let minute = Duration::from_secs(60);
        let mut p = Permissions::default();
        assert!(!p.answer(
            rule("claude", Touch, app("kate")),
            Answer::For(10 * minute),
            t
        ));
        assert!(p.allows(&rule("claude", See, app("kate")), t + 9 * minute));
        assert!(!p.allows(&rule("claude", See, app("kate")), t + 10 * minute));
        assert_eq!(
            p.grants(t + minute).map(|(_, l)| l).collect::<Vec<_>>(),
            [Lasts::Left(9 * minute)]
        );
        assert!(p.grants(t + 11 * minute).next().is_none());
        assert!(
            !p.to_file().contains("kate"),
            "timed grants stay out of the file"
        );

        p.answer(rule("claude", See, Target::Desktop), Answer::Always, t);
        p.answer(rule("claude", Touch, app("kate")), Answer::Session, t);
        p.answer(rule("codex", See, app("kate")), Answer::Session, t);
        p.answer(rule("codex", Touch, app("firefox")), Answer::Always, t);
        assert_eq!(
            p.grants(t)
                .map(|(r, l)| (r.agent.as_str(), l))
                .collect::<Vec<_>>(),
            [
                ("claude", Lasts::Always),
                ("codex", Lasts::Always),
                ("claude", Lasts::Left(10 * minute)),
                ("claude", Lasts::Session),
                ("codex", Lasts::Session),
            ]
        );
        assert_eq!(p.revoke(Some("nobody"), None), (0, false));
        assert_eq!(p.revoke(Some("claude"), Some(&app("kate"))), (2, false));
        assert!(
            p.allows(&rule("claude", See, app("kate")), t),
            "the desktop grant stays"
        );
        assert!(p.allows(&rule("codex", See, app("kate")), t));
        assert_eq!(p.revoke(Some("claude"), None), (1, true));
        assert!(!p.allows(&rule("claude", See, app("kate")), t));
        assert!(p.allows(&rule("codex", Touch, app("firefox")), t));
        assert_eq!(p.revoke(None, None), (2, true));
        assert!(p.grants(t).next().is_none());
        assert!(!p.to_file().contains("[[allow]]"));
    }

    #[test]
    fn notifications_and_the_clipboard_are_asked_for_on_their_own() {
        use Access::*;
        let t = Instant::now();
        let mut p = Permissions::default();
        p.answer(rule("claude", Touch, Target::Desktop), Answer::Session, t);
        p.answer(rule("claude", See, Target::Desktop), Answer::Session, t);
        assert!(!p.allows(&rule("claude", See, Target::Notifications), t));
        assert!(!p.allows(&rule("claude", See, Target::Clipboard), t));
        p.answer(rule("claude", Touch, Target::Clipboard), Answer::Always, t);
        assert!(
            p.allows(&rule("claude", See, Target::Clipboard), t),
            "writing includes reading"
        );
        assert!(!p.allows(&rule("claude", See, Target::Notifications), t));
        let back = Permissions::parse(&p.to_file()).unwrap();
        assert!(back.allows(&rule("claude", Touch, Target::Clipboard), t));
        assert!(p.to_file().contains("target = \"clipboard\""));
    }

    #[test]
    fn a_ticket_answers_only_for_the_rule_the_user_was_shown() {
        use Access::*;
        let t = Instant::now();
        let shown = rule("claude", See, Target::Desktop);
        let others = [
            rule("claude", Touch, Target::Desktop),
            rule("claude", Touch, app("kate")),
            rule("claude", See, app("kate")),
            rule("claude", See, Target::Clipboard),
            rule("codex", See, Target::Desktop),
        ];
        for (answer, status) in [
            (None, (Status::Waiting, false)),
            (Some(Answer::Once), (Status::Granted, true)),
            (Some(Answer::Session), (Status::Granted, false)),
            (Some(Answer::Deny), (Status::Denied, false)),
        ] {
            let mut q = Questions::default();
            let ticket = q.ask(shown.clone(), "", t);
            if let Some(answer) = answer {
                q.answer_shown(answer, t).unwrap();
            }
            for other in &others {
                assert_eq!(
                    q.collect(other, ticket, t),
                    (Status::Expired, false),
                    "{answer:?} {other:?}"
                );
            }
            assert_eq!(
                q.collect(&shown, ticket, t),
                status,
                "still good for its rule"
            );
            if answer.is_some() {
                assert_eq!(q.collect(&shown, ticket, t), (Status::Expired, false));
            }
        }
    }

    #[test]
    fn a_lasting_yes_gives_nothing_beyond_its_grant() {
        let t = Instant::now();
        let ms = Duration::from_millis;
        let wanted = rule("claude", Access::Touch, app("kate"));
        let (mut p, mut q) = (Permissions::default(), Questions::default());
        let ticket = q.ask(wanted.clone(), "", t);
        let (granted, answer) = q.answer_shown(Answer::For(ms(50)), t).unwrap();
        p.answer(granted, answer, t);
        assert!(p.allows(&wanted, t + ms(49)));
        assert!(!p.allows(&wanted, t + ms(50)));
        assert!(!q.collect(&wanted, ticket, t + ms(50)).1);
    }

    #[test]
    fn revoking_drops_the_uncollected_yeses_it_covers() {
        use Access::*;
        let t = Instant::now();
        let kate = rule("claude", Touch, app("kate"));
        let desktop = rule("claude", See, Target::Desktop);
        let codex = rule("codex", Touch, app("kate"));
        // Which of the three are left after taking back this agent's rights on this target.
        for (agent, target, left) in [
            (Some("claude"), None, [false, false, true]),
            (Some("claude"), Some(app("kate")), [false, true, true]),
            (None, Some(app("kate")), [false, true, false]),
            (None, None, [false, false, false]),
        ] {
            for answer in [Answer::Once, Answer::Session] {
                let mut q = Questions::default();
                let rules = [&kate, &desktop, &codex];
                let tickets = rules.map(|r| q.ask(r.clone(), "", t));
                for _ in rules {
                    q.answer_shown(answer, t).unwrap();
                }
                q.revoke(agent, target.as_ref());
                for ((rule, ticket), left) in rules.into_iter().zip(tickets).zip(left) {
                    let status = q.collect(rule, ticket, t).0;
                    assert_eq!(
                        status == Status::Granted,
                        left,
                        "{agent:?} {target:?} {rule:?}"
                    );
                }
            }
        }

        let mut q = Questions::default();
        let no = q.ask(kate.clone(), "", t);
        q.answer_shown(Answer::Deny, t).unwrap();
        let open = q.ask(desktop.clone(), "", t);
        q.revoke(None, None);
        assert_eq!(q.collect(&kate, no, t).0, Status::Denied);
        assert_eq!(q.collect(&desktop, open, t).0, Status::Waiting);
    }

    #[test]
    fn an_app_named_like_another_target_reads_back_as_an_app() {
        let t = Instant::now();
        for id in [
            "desktop",
            "notifications",
            "clipboard",
            "app:desktop",
            "app:",
        ] {
            let wanted = rule("claude", Access::Touch, app(id));
            let mut p = Permissions::default();
            p.answer(wanted.clone(), Answer::Always, t);
            let back = Permissions::parse(&p.to_file()).unwrap();
            assert_eq!(
                back.grants(t).map(|(r, _)| r).collect::<Vec<_>>(),
                [&wanted]
            );
        }
        assert_eq!(app("kate").name(), "kate");
        assert_eq!(Target::from_name("desktop"), Target::Desktop);
    }
}
