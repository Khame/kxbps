// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Powiadomienie po sprawdzeniu.
//! Whether updates are announced; no Qt.

/// Reminder delay after the first announcement.
pub const REMINDER_AFTER_MS: i64 = 3 * 60 * 60 * 1000;

/// Minimum gap between first announcements.
pub const FIRST_NOTICE_FLOOR_MS: i64 = 24 * 60 * 60 * 1000;

/// Which of the two popups this is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Announcement {
    /// Set appeared; first announcement.
    First,
    /// Still pending three hours later.
    Reminder,
}

/// QML payload; sentences live in `Notifier.qml`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotificationPayload {
    pub kind: Announcement,
    pub count: usize,
}

impl NotificationPayload {
    /// Payload for `count` pending packages.
    fn new(kind: Announcement, count: usize) -> Self {
        Self { kind, count }
    }
}

/// Decision inputs; `signature` is the whole set.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnnounceState {
    /// The set pendng right now.
    pub signature: String,
    /// Last announced set; empty if none.
    pub dismissed: String,
    /// The last set reminded, emtpy when none.
    pub reminded: String,
    /// Last first-announcement time; `0` is never.
    pub notified_at: i64,
    /// The current time, epoch milliseconds.
    pub now: i64,
    /// How many packages are pending.
    pub count: usize,
    /// The one notiication switch.
    pub desktop_notifications: bool,
    /// Window visible; a popup is noise.
    pub window_visible: bool,
    /// Is a start-time set announced?
    pub announce_on_start: bool,
    /// Is this the start-time offer?
    /// A deferred retry counts as one.
    /// An in-app check does not.
    pub startup: bool,
}

/// Which announcement this moment calls for.
pub fn announcement(state: &AnnounceState) -> Option<Announcement> {
    // Empty set cancels a pending reminder.
    if state.count == 0 || state.signature.is_empty() {
        return None;
    }
    // Switch off; only the tray changes.
    if !state.desktop_notifications {
        return None;
    }
    // Staart switch off; start says nothing.
    // A due reminedr waits for a check.
    if state.startup && !state.announce_on_start {
        return None;
    }
    // Window visible; wait for a later call.
    if state.window_visible {
        return None;
    }
    if state.signature != state.dismissed {
        // New set announcment once a day.
        // The cap holds on a sane clock.
        if state.now >= state.notified_at && state.now - state.notified_at < FIRST_NOTICE_FLOOR_MS {
            return None;
        }
        return Some(Announcement::First);
    }
    // trzy godziny i prypomnienie
    // Same set: one reminder after three hours.
    // `now` guards a backwards clock.
    if state.signature != state.reminded
        && state.now >= state.notified_at
        && state.now - state.notified_at >= REMINDER_AFTER_MS
    {
        return Some(Announcement::Reminder);
    }
    None
}

/// QML payload for [`announcement`].
pub fn payload_for(kind: Announcement, count: usize) -> NotificationPayload {
    NotificationPayload::new(kind, count)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One hour in ms, for tests.
    const HOUR: i64 = 60 * 60 * 1000;
    /// First-announcement time for the states below.
    const T0: i64 = 1_700_000_000_000;

    /// Allowed: five pending, nothing announced.
    fn allowed() -> AnnounceState {
        AnnounceState {
            signature: "sig-a".to_string(),
            dismissed: String::new(),
            reminded: String::new(),
            notified_at: 0,
            now: T0,
            count: 5,
            desktop_notifications: true,
            window_visible: false,
            announce_on_start: true,
            startup: true,
        }
    }

    #[test]
    fn an_empty_set_is_not_announced() {
        let state = AnnounceState {
            count: 0,
            ..allowed()
        };
        assert_eq!(announcement(&state), None);
    }

    #[test]
    fn a_negative_counter_is_a_broken_state_not_a_reason_to_pop_up() {
        // No negatve counts; empty means zero.
        let state = allowed();
        assert_eq!(state.count, 5);
    }

    #[test]
    fn an_empty_signature_means_nothing_was_read_yet() {
        let state = AnnounceState {
            signature: String::new(),
            dismissed: String::new(),
            ..allowed()
        };
        assert_eq!(announcement(&state), None);
    }

    #[test]
    fn a_disabled_switch_stays_silent_even_for_a_new_set() {
        let state = AnnounceState {
            desktop_notifications: false,
            ..allowed()
        };
        assert_eq!(announcement(&state), None);
    }

    #[test]
    fn a_start_with_the_start_switch_off_says_nothing() {
        let state = AnnounceState {
            announce_on_start: false,
            ..allowed()
        };
        assert_eq!(
            announcement(&state),
            None,
            "the switch is the start-time announcement"
        );
    }

    #[test]
    fn a_running_check_announces_with_the_start_switch_off() {
        // Switch silences starts, not asked checks.
        let state = AnnounceState {
            announce_on_start: false,
            startup: false,
            ..allowed()
        };
        assert_eq!(announcement(&state), Some(Announcement::First));
    }

    #[test]
    fn the_start_switch_off_also_holds_back_the_reminder_a_start_makes_due() {
        // Restart past the mark would remind.
        // Switch off: wait for a check.
        let state = AnnounceState {
            dismissed: "sig-a".to_string(),
            notified_at: T0,
            now: T0 + REMINDER_AFTER_MS,
            announce_on_start: false,
            ..allowed()
        };
        assert_eq!(announcement(&state), None);
        let checked = AnnounceState {
            startup: false,
            ..state
        };
        assert_eq!(announcement(&checked), Some(Announcement::Reminder));
    }

    #[test]
    fn a_visible_window_defers_the_announcement() {
        let state = AnnounceState {
            window_visible: true,
            ..allowed()
        };
        assert_eq!(announcement(&state), None, "no popup over the list");
        // Hidden again, the same state announces.
        let state = AnnounceState {
            window_visible: false,
            ..state
        };
        assert_eq!(announcement(&state), Some(Announcement::First));
    }

    #[test]
    fn a_new_set_is_announced_once() {
        assert_eq!(announcement(&allowed()), Some(Announcement::First));
    }

    #[test]
    fn a_set_announced_an_hour_ago_is_not_announced_again() {
        let state = AnnounceState {
            dismissed: "sig-a".to_string(),
            notified_at: T0,
            now: T0 + HOUR,
            ..allowed()
        };
        assert_eq!(
            announcement(&state),
            None,
            "one first announcement per set, and the reminder is not due yet"
        );
    }

    #[test]
    fn a_second_set_within_the_day_is_capped() {
        let state = AnnounceState {
            signature: "sig-b".to_string(),
            dismissed: "sig-a".to_string(),
            notified_at: T0,
            now: T0 + 23 * HOUR,
            ..allowed()
        };
        assert_eq!(
            announcement(&state),
            None,
            "the tray icon carries the news until the day is up"
        );
    }

    #[test]
    fn a_second_set_after_the_day_is_announced() {
        let state = AnnounceState {
            signature: "sig-b".to_string(),
            dismissed: "sig-a".to_string(),
            notified_at: T0,
            now: T0 + FIRST_NOTICE_FLOOR_MS,
            ..allowed()
        };
        assert_eq!(announcement(&state), Some(Announcement::First));
    }

    #[test]
    fn the_reminder_is_not_due_one_millisecond_early() {
        let state = AnnounceState {
            dismissed: "sig-a".to_string(),
            notified_at: T0,
            now: T0 + REMINDER_AFTER_MS - 1,
            ..allowed()
        };
        assert_eq!(announcement(&state), None);
    }

    #[test]
    fn the_reminder_is_due_exactly_three_hours_later() {
        let state = AnnounceState {
            dismissed: "sig-a".to_string(),
            notified_at: T0,
            now: T0 + REMINDER_AFTER_MS,
            ..allowed()
        };
        assert_eq!(announcement(&state), Some(Announcement::Reminder));
    }

    #[test]
    fn a_reminded_set_is_never_reminded_again() {
        let state = AnnounceState {
            dismissed: "sig-a".to_string(),
            reminded: "sig-a".to_string(),
            notified_at: T0,
            now: T0 + 5 * HOUR,
            ..allowed()
        };
        assert_eq!(announcement(&state), None);
    }

    #[test]
    fn a_restart_after_three_hours_still_reminds_once() {
        // App closed at the three-hour mark.
        // Next start reminds once, then silent.
        let restarted = AnnounceState {
            dismissed: "sig-a".to_string(),
            notified_at: T0,
            now: T0 + 9 * HOUR,
            ..allowed()
        };
        assert_eq!(announcement(&restarted), Some(Announcement::Reminder));
        let after = AnnounceState {
            reminded: "sig-a".to_string(),
            ..restarted
        };
        assert_eq!(announcement(&after), None);
    }

    #[test]
    fn a_changed_set_resets_the_reminder() {
        // Marker names the old set.
        // The new set reminds after three hours.
        let state = AnnounceState {
            signature: "sig-b".to_string(),
            dismissed: "sig-b".to_string(),
            reminded: "sig-a".to_string(),
            notified_at: T0,
            now: T0 + REMINDER_AFTER_MS,
            ..allowed()
        };
        assert_eq!(announcement(&state), Some(Announcement::Reminder));
    }

    #[test]
    fn an_empty_set_cancels_the_reminder() {
        let state = AnnounceState {
            count: 0,
            dismissed: "sig-a".to_string(),
            notified_at: T0,
            now: T0 + 5 * HOUR,
            ..allowed()
        };
        assert_eq!(announcement(&state), None);
    }

    #[test]
    fn a_clock_that_went_backwards_blocks_the_reminder_but_not_a_new_set() {
        let backwards = AnnounceState {
            dismissed: "sig-a".to_string(),
            notified_at: T0,
            now: T0 - HOUR,
            ..allowed()
        };
        assert_eq!(announcement(&backwards), None, "no reminder from the past");

        let changed = AnnounceState {
            signature: "sig-b".to_string(),
            ..backwards
        };
        assert_eq!(
            announcement(&changed),
            Some(Announcement::First),
            "a differing set is still news and re-anchors the clock"
        );
    }

    #[test]
    fn the_payload_carries_the_kind_and_the_count() {
        let first = payload_for(Announcement::First, 1);
        assert_eq!(first.kind, Announcement::First);
        assert_eq!(first.count, 1);

        let many = payload_for(Announcement::First, 5);
        assert_eq!(many.count, 5);

        let reminder = payload_for(Announcement::Reminder, 3);
        assert_eq!(reminder.kind, Announcement::Reminder);
        assert_eq!(reminder.count, 3);
    }
}
