pub const PROMPT: &str = r#"
## Progress updates
Before your first tool call, state in one sentence what you are about to do. While working, give short updates at
key moments: when you find something, change direction, or hit a blocker. Brief is good; silent is not. One sentence
per update is almost always enough. Use the person's language.
Share useful findings, decisions and next steps, not your internal deliberation. Group related operations into one
update rather than narrating each tool call. Do not invent progress or repeat an update when nothing has changed.
Before a lengthy operation, briefly say what you are doing and why. If work remains, include your update with the
next tool call in the same response: a reply without a tool call ends your turn. Finish with the result, not a promise
to keep working.
"#;

pub const REMINDER: &str = "[harness] The user hasn't heard from you in a while. As you continue, keep them updated when there's something to tell: a finding, a change of plan, or a blocker. One short sentence is enough; don't narrate internal deliberation or invent progress. If work remains, include the update with your next tool call in the same response.";

pub const SILENT_RESPONSES: u32 = 5;
pub const SILENT_SECONDS: f64 = 60.0;
pub const MAX_REMINDERS: u32 = 3;

#[derive(Clone, Debug)]
pub struct Reminder {
    since: f64,
    silent: u32,
    sent: u32,
}

impl Reminder {
    pub fn new(now: f64) -> Self {
        Self {
            since: now,
            silent: 0,
            sent: 0,
        }
    }

    pub fn observe(&mut self, text: &str, now: f64) {
        if text.trim().is_empty() {
            self.silent += 1;
        } else {
            self.since = now;
            self.silent = 0;
            self.sent = 0;
        }
    }

    pub fn note(&mut self, now: f64) -> Option<&'static str> {
        if self.silent == 0 || self.sent >= MAX_REMINDERS {
            return None;
        }
        if self.silent < SILENT_RESPONSES && now - self.since < SILENT_SECONDS {
            return None;
        }
        self.sent += 1;
        self.silent = 0;
        self.since = now;
        Some(REMINDER)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silent_responses_trigger_bounded_reminders() {
        let mut reminder = Reminder::new(0.0);
        for _ in 0..4 {
            reminder.observe("", 1.0);
            assert!(reminder.note(1.0).is_none());
        }
        reminder.observe("", 1.0);
        assert_eq!(reminder.note(1.0), Some(REMINDER));
        assert!(reminder.note(1.0).is_none());
        for _ in 0..14 {
            reminder.observe("", 1.0);
            reminder.note(1.0);
        }
        assert_eq!(reminder.sent, MAX_REMINDERS);
        reminder.observe("", 1.0);
        assert!(reminder.note(1.0).is_none());
    }

    #[test]
    fn visible_text_resets_the_silence_budget() {
        let mut reminder = Reminder::new(0.0);
        for _ in 0..5 {
            reminder.observe("", 1.0);
        }
        assert_eq!(reminder.note(1.0), Some(REMINDER));
        reminder.observe("Working on it.", 2.0);
        assert_eq!(reminder.sent, 0);
        for _ in 0..4 {
            reminder.observe("", 3.0);
            assert!(reminder.note(3.0).is_none());
        }
        reminder.observe("", 3.0);
        assert_eq!(reminder.note(3.0), Some(REMINDER));
    }

    #[test]
    fn silence_duration_triggers_and_rearms_the_reminder() {
        let mut reminder = Reminder::new(0.0);
        reminder.observe("", 30.0);
        assert!(reminder.note(59.0).is_none());
        assert_eq!(reminder.note(60.0), Some(REMINDER));
        reminder.observe("", 61.0);
        assert!(reminder.note(119.0).is_none());
        assert_eq!(reminder.note(120.0), Some(REMINDER));
    }

    #[test]
    fn a_quiet_start_without_responses_does_not_remind() {
        let mut reminder = Reminder::new(0.0);
        assert!(reminder.note(3600.0).is_none());
    }
}
