use super::*;

fn foreground(t: Instant) -> Input {
    Input {
        account: 7,
        generation: 4,
        focused: true,
        allow: true,
        offline_after: false,
        last_input: t,
    }
}

#[test]
fn opening_and_reading_trigger_periodic_online_without_a_send() {
    let start = Instant::now();
    let mut p = Schedule::default();
    p.set(foreground(start), start);
    assert_eq!(p.advance(start, None), None);
    assert_eq!(p.next, Some(start + FOCUS));
    let focus = start + FOCUS;
    assert_eq!(p.advance(focus, None), Some(true));
    p.result(focus, true, true);
    p.after_action(focus);
    assert_eq!(p.advance(focus, None), None);
    let due = focus + p.timing.period;
    assert_eq!(p.advance(due - Duration::from_millis(1), Some(due)), None);
    assert_eq!(p.next, Some(due));
    assert_eq!(p.advance(due, Some(due)), Some(true));
    assert_eq!(p.advance(due, Some(due)), None);
}

#[test]
fn a_short_blur_is_cancelled_then_tray_goes_offline_once() {
    let t = Instant::now();
    let mut p = Schedule::default();
    let s = foreground(t);
    p.set(s, t);
    let a = t + FOCUS;
    assert_eq!(p.advance(a, None), Some(true));
    let blurred = Input {
        focused: false,
        ..s
    };
    p.set(blurred, a);
    p.set(s, a + Duration::from_secs(3));
    assert_eq!(p.advance(a + Duration::from_secs(6), None), None);
    let b = a + Duration::from_secs(7);
    p.set(blurred, b);
    assert_eq!(p.advance(b, None), None);
    assert_eq!(p.next, Some(b + p.timing.blur));
    assert_eq!(p.advance(b + p.timing.blur, None), Some(false));
    assert_eq!(p.next, None);
    assert_eq!(p.advance(b + Duration::from_secs(10), None), None);
    p.observe(Presence::Offline { was_online: 10 }, b);
    assert_eq!(p.next, None);
}

#[test]
fn idle_expires_and_user_activity_resumes_even_without_a_new_focus_event() {
    let t = Instant::now();
    let mut p = Schedule {
        timing: Timing::from_config(25000, 2500, 19000),
        ..Default::default()
    };
    p.set(foreground(t), t);
    assert_eq!(p.advance(t + FOCUS, None), Some(true));
    assert_eq!(p.next, Some(t + Duration::from_secs(19)));
    let idle = t + p.timing.idle;
    assert_eq!(p.advance(idle, None), Some(false));
    assert_eq!(p.next, Some(idle + CHECK_IDLE));
    assert_eq!(p.advance(idle + CHECK_IDLE, None), None);
    let back = idle + CHECK_IDLE * 2;
    assert_eq!(p.advance(back, Some(back)), Some(true));
    p.observe(Presence::Offline { was_online: 10 }, back);
    assert_eq!(p.advance(back, Some(back)), Some(true));
    assert_eq!(Timing::from_config(-1, 0, -50), Timing::default());
}

#[test]
fn inactive_or_short_focus_never_announces_online_and_owner_must_match() {
    let t = Instant::now();
    let s = foreground(t);
    assert!(s.current(7, 4));
    assert!(!s.current(7, 5));
    assert!(!s.current(8, 4));
    assert!(s.changed(None));
    assert!(!s.changed(Some(s)));
    let mut p = Schedule::default();
    p.set(
        Input {
            focused: false,
            ..s
        },
        t,
    );
    assert_eq!(p.advance(t, None), None);
    assert_eq!(p.next, None);
    p.set(s, t);
    p.set(
        Input {
            focused: false,
            ..s
        },
        t + FOCUS / 2,
    );
    assert_eq!(p.advance(t + FOCUS, None), None);
    assert_eq!(p.next, None);
}

#[test]
fn ghost_never_announces_even_with_other_sessions_input_or_reconnect() {
    let t = Instant::now();
    for _ in 0..2 {
        let mut p = Schedule::default();
        p.set(
            Input {
                allow: false,
                offline_after: true,
                ..foreground(t)
            },
            t,
        );
        p.after_action(t + FOCUS);
        assert_eq!(p.advance(t + FOCUS, None), None);
        assert_eq!(p.advance(t + GHOST_DELAY, None), Some(false));
        let seen = t + GHOST_DELAY * 2;
        p.observe(Presence::Online { expires: 55 }, seen);
        p.after_action(seen + FOCUS);
        assert_eq!(p.advance(seen, Some(seen)), None);
        assert_eq!(p.advance(seen + GHOST_DELAY, Some(seen)), Some(false));
        p.observe(Presence::Unknown, seen + GHOST_DELAY);
        assert_eq!(p.advance(seen + GHOST_DELAY * 2, Some(seen)), None);
        assert_eq!(p.next, None);
    }
}

#[test]
fn old_online_retry_is_dropped_on_privacy_change_and_failed_offline_retries() {
    let t = Instant::now();
    let mut p = Schedule::default();
    let s = foreground(t);
    p.set(s, t);
    let a = t + FOCUS;
    assert_eq!(p.advance(a, None), Some(true));
    p.result(a, true, false);
    assert_eq!(p.advance(a + FOCUS, None), None);
    p.set(Input { allow: false, ..s }, a + FOCUS);
    assert_eq!(p.advance(a + FOCUS, None), Some(false));
    p.result(a + FOCUS, false, false);
    let retry = p.next.unwrap();
    assert_eq!(p.advance(retry, None), Some(false));
    p.result(retry, false, true);
    assert!(!p.may_be_online);
    p.set(s, retry);
    assert_eq!(p.advance(retry, None), Some(true));
}

#[test]
fn custom_offline_option_does_not_loop_after_sending_online() {
    let t = Instant::now();
    let mut p = Schedule::default();
    p.set(
        Input {
            offline_after: true,
            ..foreground(t)
        },
        t,
    );
    assert_eq!(p.advance(t + FOCUS, None), Some(true));
    assert_eq!(p.advance(t + GHOST_DELAY, None), Some(false));
    assert_eq!(p.advance(t + GHOST_DELAY, None), None);
    assert!(p.next.is_some_and(|next| next > t + GHOST_DELAY));
}

#[test]
fn watching_video_keeps_a_focused_session_alive_but_stopping_or_hiding_does_not() {
    let t = Instant::now();
    let mut p = Schedule::default();
    let input = foreground(t);
    p.set(input, t);
    assert_eq!(p.advance(t + FOCUS, Some(t)), Some(true));
    let at = t + p.timing.idle;
    p.set(
        Input {
            last_input: at,
            ..input
        },
        at,
    );
    assert_eq!(p.advance(at, Some(t)), None);
    assert_eq!(p.next, Some(at + p.timing.idle));
    let pause = at + p.timing.idle;
    assert_eq!(p.advance(pause, Some(t)), Some(false));
    let resume = pause + FOCUS;
    p.set(
        Input {
            last_input: resume,
            ..input
        },
        resume,
    );
    assert_eq!(p.advance(resume, Some(t)), Some(true));
    p.set(
        Input {
            last_input: resume,
            focused: false,
            ..input
        },
        resume,
    );
    let blur = resume + p.timing.blur;
    assert_eq!(p.advance(blur, Some(blur)), Some(false));
}

#[test]
fn late_confirmation_cannot_overwrite_a_more_recent_update_from_another_client() {
    let mut status = Feedback::default();
    let phone = Presence::Online { expires: 200 };
    let offline = Presence::Offline { was_online: 112 };
    assert_eq!(status.begin(false), None);
    assert_eq!(status.observe(phone, false, 110), Some(phone));
    assert_eq!(status.completed(Some(offline)), None);
    assert_eq!(status.begin(true), None);
    assert_eq!(status.observe(offline, false, 113), Some(offline));
    assert_eq!(status.completed(Some(phone)), None);
    assert_eq!(status.online_until, 0);
}

#[test]
fn another_client_going_offline_can_only_hold_an_unexpired_confirmation() {
    let mut status = Feedback::default();
    let last = Presence::Online { expires: 200 };
    let refreshed = Presence::Online { expires: 235 };
    let exact = Presence::Offline { was_online: 112 };
    assert_eq!(status.observe(exact, true, 113), Some(exact));
    status.begin(true);
    assert_eq!(status.completed(Some(last)), Some(last));
    assert_eq!(status.observe(exact, true, 113), None);
    assert_eq!(status.begin(true), None);
    assert_eq!(status.completed(Some(refreshed)), Some(refreshed));
    assert_eq!(status.observe(exact, true, 235), Some(exact));
    assert_eq!(status.begin(false), None);
    for fail in [true, false] {
        status.observe(last, false, 100);
        assert_eq!(status.observe(exact, true, 113), None);
        assert_eq!(status.begin(true), None);
        // Network failure, or a switch to privacy/idle before completion.
        let fallback = if fail {
            status.completed(None)
        } else {
            status.begin(false)
        };
        assert_eq!(fallback, Some(exact));
        assert_eq!(status.flush(), None);
        assert_eq!(status.online_until, 0);
    }
}

#[test]
fn refreshed_presence_does_not_leak_through_idle_or_privacy() {
    let t = Instant::now();
    let mut app = State::default();
    let focused = foreground(t);
    app.plan.set(focused, t);
    let now = t + FOCUS;
    assert_eq!(app.plan.advance(now, None), Some(true));
    let last = Presence::Online { expires: i32::MAX };
    let offline = Presence::Offline { was_online: 100 };
    assert_eq!(app.observe(last), Some(last));
    assert_eq!(app.observe(offline), None);
    assert_eq!(app.plan.advance(now, None), Some(true));
    assert_eq!(app.feedback.begin(true), None);
    app.plan.set(
        Input {
            allow: false,
            ..focused
        },
        now,
    );
    assert_eq!(app.plan.advance(now, None), Some(false));
    assert_eq!(app.feedback.begin(false), Some(offline));
    assert_eq!(app.observe(last), Some(last));
    assert_eq!(app.observe(offline), Some(offline));
    assert_eq!(app.plan.advance(now, Some(now)), None);
}

#[test]
fn forced_offline_echo_does_not_cause_an_online_offline_loop() {
    let start = Instant::now();
    let mut p = Schedule::default();
    p.set(
        Input {
            offline_after: true,
            ..foreground(start)
        },
        start,
    );
    let at = start + FOCUS;
    assert_eq!(p.advance(at, None), Some(true));
    p.result(at, true, true);
    let forced = start + GHOST_DELAY;
    assert_eq!(p.advance(forced, None), Some(false));
    p.observe(Presence::Offline { was_online: 10 }, forced);
    p.result(forced, false, true);
    assert_eq!(p.advance(forced, Some(forced)), None);
    assert_eq!(p.advance(forced + GHOST_DELAY, Some(forced)), None);
    assert_eq!(
        p.advance(at + p.timing.period, Some(at + p.timing.period)),
        Some(true)
    );
}
