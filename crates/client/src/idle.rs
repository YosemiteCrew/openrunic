//! When nobody is there any more.
//!
//! A chart left open on a shared screen is what this is about. The time is taken from the clock on
//! the wall and not from a timer, because a laptop that sleeps stops its timers and must not give
//! an hour more to whoever opens it next.
//!
//! The server counts as well, from the last time it heard that somebody is there. So this counts
//! from the moment the server was told and not from the last key: the screen never goes on showing
//! a chart after the server has ended the session it belongs to.

/// How long the server may go without hearing that somebody is there, in milliseconds. Somebody
/// who reads for twenty minutes asks it nothing.
const TELL_AFTER: f64 = 60_000.0;

/// How long the server is not asked again whether the session is still there, in milliseconds. A tab
/// that somebody chooses comes into view and gets the focus as well.
pub const ASK_AFTER: f64 = 3_000.0;

/// What a key, a press or a turn of the wheel means.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sign {
    /// Somebody is there, and the server knows.
    Known,
    /// Somebody is there, and the server has to be told.
    Tell,
    /// The time was over before they came back. What was on the screen is not theirs to see until
    /// they have signed in again.
    TooLate,
}

/// Keeps the time since the server last heard that somebody is there. Every time is in
/// milliseconds since any one moment.
#[derive(Clone, Copy, Debug)]
pub struct Presence {
    limit: f64,
    told: f64,
    asked: f64,
    ends: f64,
}

impl Presence {
    /// Starts with somebody who has just arrived, which the server knows, because it was asked for
    /// the page.
    #[must_use]
    pub fn new(limit_seconds: f64, now: f64) -> Self {
        Self {
            limit: limit_seconds * 1000.0,
            told: now,
            asked: now,
            ends: f64::INFINITY,
        }
    }

    /// Somebody did something.
    pub fn sign(&mut self, now: f64) -> Sign {
        if self.remaining(now) <= 0.0 {
            return Sign::TooLate;
        }
        // Under a limit of a minute or less, somebody at work would otherwise never be in time.
        if now - self.told < TELL_AFTER.min(self.limit / 2.0) {
            return Sign::Known;
        }
        self.told = now;
        Sign::Tell
    }

    /// The server was asked for something somebody wanted, so it knows.
    pub fn told(&mut self, now: f64) {
        self.told = now;
    }

    /// Somebody has come back to the page, which is no sign of them yet. Says whether the server has
    /// to be asked at once if the session is still there: they may have signed out in another tab.
    /// When it was asked a moment ago, it is asked again after [`ASK_AFTER`].
    pub fn has_to_ask(&mut self, now: f64) -> bool {
        // After a clock was put back, nobody knows how long ago the last time was.
        let is_known = (0.0..ASK_AFTER).contains(&(now - self.asked));
        if !is_known {
            self.asked = now;
        }
        !is_known
    }

    /// The session itself is over in so many seconds, however much somebody does until then.
    pub fn ends_in(&mut self, seconds: f64, now: f64) {
        self.ends = now + seconds * 1000.0;
    }

    /// Whether the session itself is over, and not only the time without a sign.
    #[must_use]
    pub fn has_ended(&self, now: f64) -> bool {
        now >= self.ends
    }

    /// How long until the time is over, in milliseconds, and zero or less when it is. A clock that
    /// was put back starts the time again and does not add to it.
    pub fn remaining(&mut self, now: f64) -> f64 {
        if now < self.told {
            self.told = now;
        }
        (self.limit - (now - self.told)).min(self.ends - now)
    }
}
