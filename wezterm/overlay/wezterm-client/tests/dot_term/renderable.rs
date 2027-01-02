use super::{same_line_contents, update_line, LineEntry};
use std::time::{Duration, Instant};
use termwiz::cell::{CellAttributes, Underline};
use termwiz::color::AnsiColor;
use termwiz::hyperlink::Hyperlink;
use termwiz::surface::SequenceNo;
use wezterm_term::Line;

fn line(text: &str, seqno: SequenceNo) -> Line {
    Line::from_text(text, &CellAttributes::default(), seqno, None)
}

fn cached(entry: Option<LineEntry>) -> Line {
    match entry {
        Some(LineEntry::Line(line)) => line,
        other => panic!("expected a current line, got {:?}", other),
    }
}

#[test]
fn repeated_cursor_rows_preserve_selection_seqno() {
    let mut seqno = 40;
    let mut prompt = line("user@archie 界👩‍💻 $ ", seqno);
    prompt.scan_and_create_hyperlinks(&[]);
    for remote_seqno in [0, 1, 40, 100, 1000] {
        let mut incoming = line("user@archie 界👩‍💻 $ ", remote_seqno);
        incoming.compress_for_scrollback();
        // Hyperlink scan state and storage representation are not content changes.
        prompt = cached(update_line(
            Some(LineEntry::Line(prompt)),
            incoming,
            None,
            &mut seqno,
        ));
        assert_eq!(seqno, 40, "copy mode must not see a new version");
        assert!(!prompt.changed_since(40), "mouse selection must stay clean");
    }
}

#[test]
fn identical_fetches_and_stale_lines_keep_their_local_stamp() {
    let now = Instant::now();
    for (prior, fetch_start) in [
        (LineEntry::Stale(line("prompt", 40)), None),
        (LineEntry::LineAndFetching(line("prompt", 40), now), None),
        (
            LineEntry::LineAndFetching(line("prompt", 40), now),
            Some(now),
        ),
    ] {
        let mut seqno = 50;
        let result = cached(update_line(
            Some(prior),
            line("prompt", 100),
            fetch_start,
            &mut seqno,
        ));
        assert_eq!(seqno, 50);
        assert_eq!(result.current_seqno(), 40);
    }
}

#[test]
fn delayed_real_output_is_dirty_after_the_last_relay_update() {
    let now = Instant::now();
    let mut seqno = 100;
    let result = cached(update_line(
        Some(LineEntry::LineAndFetching(line("old output", 40), now)),
        line("new output", 41),
        Some(now),
        &mut seqno,
    ));
    assert!(seqno > 100);
    assert!(result.changed_since(100));
    assert_eq!(result.current_seqno(), seqno);

    // The server can send a dirty cursor row twice in the same update.
    let before_duplicate = seqno;
    let result = cached(update_line(
        Some(LineEntry::Line(result)),
        line("new output", 41),
        None,
        &mut seqno,
    ));
    assert_eq!(seqno, before_duplicate);
    assert!(!result.changed_since(before_duplicate));
}

#[test]
fn first_arrivals_are_dirty_even_with_a_zero_upstream_stamp() {
    let now = Instant::now();
    for (prior, fetch_start, remote_seqno) in [
        (None, None, 0),
        (Some(LineEntry::Fetching(now)), Some(now), 0),
        (None, None, 100),
    ] {
        let mut seqno = 40;
        let result = cached(update_line(
            prior,
            line("new row", remote_seqno),
            fetch_start,
            &mut seqno,
        ));
        assert!(seqno > 40);
        assert!(seqno >= remote_seqno);
        assert_eq!(result.current_seqno(), seqno);
        assert!(result.changed_since(40));
        assert!(!result.changed_since(seqno));
    }
}

#[test]
fn overtaken_fetches_do_not_advance_the_version_or_replace_content() {
    let now = Instant::now();
    let newer = now + Duration::from_millis(1);
    for prior in [
        None,
        Some(LineEntry::Line(line("pushed output", 40))),
        Some(LineEntry::Stale(line("pushed output", 40))),
        Some(LineEntry::Fetching(newer)),
        Some(LineEntry::LineAndFetching(line("pushed output", 40), newer)),
    ] {
        let expected_kind = prior.as_ref().map(LineEntry::kind);
        let mut seqno = 40;
        let result = update_line(prior, line("outdated output", 1000), Some(now), &mut seqno);
        assert_eq!(seqno, 40);
        assert_eq!(result.as_ref().map(LineEntry::kind), expected_kind);
        match result {
            Some(
                LineEntry::Line(line)
                | LineEntry::Stale(line)
                | LineEntry::LineAndFetching(line, _),
            ) => {
                assert_eq!(line.as_str(), "pushed output");
                assert_eq!(line.current_seqno(), 40);
            }
            _ => {}
        }
    }
}

#[test]
fn rendering_and_interaction_changes_still_reach_the_gui() {
    let old = line("prompt", 40);
    let mut underline = CellAttributes::default();
    underline.set_underline(Underline::Single);
    let mut color = CellAttributes::default();
    color.set_foreground(AnsiColor::Red);
    let mut link = CellAttributes::default();
    link.set_hyperlink(Some(std::sync::Arc::new(Hyperlink::new(
        "https://example.com",
    ))));
    let mut double_width = old.clone();
    double_width.set_double_width(40);
    let mut double_top = old.clone();
    double_top.set_double_height_top(40);
    let mut double_bottom = old.clone();
    double_bottom.set_double_height_bottom(40);
    let mut bidi = old.clone();
    bidi.set_bidi_enabled(true, 40);

    for incoming in [
        line("Prompt", 40),
        line("prompt ", 40),
        Line::from_text("prompt", &underline, 40, None),
        Line::from_text("prompt", &color, 40, None),
        Line::from_text("prompt", &link, 40, None),
        Line::from_text_with_wrapped_last_col("prompt", &CellAttributes::default(), 40),
        double_width,
        double_top,
        double_bottom,
        bidi,
    ] {
        assert!(!same_line_contents(&old, &incoming));
        let mut seqno = 40;
        let result = cached(update_line(
            Some(LineEntry::Line(old.clone())),
            incoming,
            None,
            &mut seqno,
        ));
        assert!(seqno > 40);
        assert!(result.changed_since(40));
    }
}

fn test_client_inner(overlay_lag_indicator: bool) -> std::sync::Arc<crate::domain::ClientInner> {
    std::sync::Arc::new(crate::domain::ClientInner::new(
        mux::domain::alloc_domain_id(),
        crate::client::Client::for_test(),
        None,
        overlay_lag_indicator,
        false,
        None,
    ))
}

fn test_renderable(overlay_lag_indicator: bool) -> super::RenderableState {
    let inner = super::RenderableInner::new(
        &test_client_inner(overlay_lag_indicator),
        1,
        1,
        mux::renderable::RenderableDimensions {
            cols: 80,
            viewport_rows: 24,
            scrollback_rows: 24,
            physical_top: 0,
            scrollback_top: 0,
            dpi: 96,
            pixel_width: 0,
            pixel_height: 0,
            reverse_video: false,
        },
        "test",
        ratelim::RateLimiter::new(|_| 100),
    );
    super::RenderableState {
        inner: std::cell::RefCell::new(inner),
    }
}

#[test]
fn line_cache_capacity_honors_scrollback_and_viewport_minimum() {
    assert_eq!(super::line_cache_capacity(30_000, 60).get(), 30_000);
    assert_eq!(super::line_cache_capacity(3_500, 60).get(), 3_500);
    assert_eq!(super::line_cache_capacity(500, 60).get(), 500);
    assert_eq!(super::line_cache_capacity(50, 24).get(), 128);
    assert_eq!(super::line_cache_capacity(1_000, 700).get(), 1_400);
}

#[test]
fn make_all_stale_preserves_cache_capacity_and_evicts_old_rows() {
    let state = test_renderable(false);
    {
        let mut inner = state.inner.borrow_mut();
        inner.lines = lru::LruCache::new(std::num::NonZeroUsize::new(8).unwrap());
        let config = config::configuration();
        for row in 0..8 {
            inner.put_line(row, line(&format!("row {row}"), 1), &config, None);
        }
        inner.make_all_stale();
        assert_eq!(inner.lines.cap().get(), 8);
        assert_eq!(inner.lines.len(), 8);
        for row in 0..8 {
            assert!(matches!(inner.lines.peek(&row), Some(LineEntry::Stale(_))));
        }
        for row in 8..32 {
            inner.put_line(row, line(&format!("row {row}"), 2), &config, None);
        }
        assert_eq!(inner.lines.cap().get(), 8);
        assert_eq!(inner.lines.len(), 8);
        assert!(inner.lines.peek(&0).is_none());
        assert!(inner.lines.peek(&31).is_some());
    }
}

#[test]
fn with_lines_mut_persists_appdata_allows_reentrancy_and_recovers_from_panic() {
    use mux::pane::{Pane, WithPaneLines};
    use std::sync::Arc;
    use wezterm_term::{StableRowIndex, TerminalSize};

    promise::spawn::set_schedulers(Box::new(drop), Box::new(drop));
    let pane = super::ClientPane::new(
        &test_client_inner(false),
        1,
        1,
        TerminalSize {
            rows: 24,
            cols: 80,
            ..TerminalSize::default()
        },
        "test",
    );
    {
        let renderable = pane.renderable.lock();
        let mut inner = renderable.inner.borrow_mut();
        let config = config::configuration();
        for row in 0..3 {
            inner.put_line(row, line(&format!("line {row}"), 1), &config, None);
        }
    }

    struct AttachAndReentrantCheck<'a> {
        pane: &'a super::ClientPane,
        retained: &'a mut Vec<Arc<u64>>,
        saw_existing: usize,
    }
    impl WithPaneLines for AttachAndReentrantCheck<'_> {
        fn with_lines_mut(&mut self, first_row: StableRowIndex, lines: &mut [&mut Line]) {
            // Re-entering ClientPane::get_metadata must not deadlock on renderable.
            let _ = self.pane.get_metadata();
            for (idx, line) in lines.iter().enumerate() {
                if let Some(app) = line.get_appdata() {
                    assert_eq!(
                        app.downcast_ref::<u64>(),
                        Some(&((first_row + idx as isize) as u64))
                    );
                    self.saw_existing += 1;
                } else {
                    let state = Arc::new((first_row + idx as isize) as u64);
                    line.set_appdata(Arc::clone(&state));
                    self.retained.push(state);
                }
            }
        }
    }

    let mut retained = Vec::new();
    let mut first = AttachAndReentrantCheck {
        pane: &pane,
        retained: &mut retained,
        saw_existing: 0,
    };
    pane.with_lines_mut(0..3, &mut first);
    assert_eq!(first.saw_existing, 0);

    let mut second = AttachAndReentrantCheck {
        pane: &pane,
        retained: &mut retained,
        saw_existing: 0,
    };
    pane.with_lines_mut(0..3, &mut second);
    assert_eq!(
        second.saw_existing, 3,
        "appdata must persist across renders"
    );

    // Panicking inside the callback must still restore all lines to the cache.
    struct Panicking;
    impl WithPaneLines for Panicking {
        fn with_lines_mut(&mut self, _first_row: StableRowIndex, _lines: &mut [&mut Line]) {
            panic!("simulated callback panic");
        }
    }
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        pane.with_lines_mut(0..3, &mut Panicking);
    }));
    assert!(result.is_err());

    let mut after_panic = AttachAndReentrantCheck {
        pane: &pane,
        retained: &mut retained,
        saw_existing: 0,
    };
    pane.with_lines_mut(0..3, &mut after_panic);
    assert_eq!(after_panic.saw_existing, 3);
}

#[test]
fn with_lines_mut_respects_concurrent_invalidation_and_keeps_lag_overlay_ephemeral() {
    let state = test_renderable(true);
    {
        let mut inner = state.inner.borrow_mut();
        let config = config::configuration();
        inner.put_line(0, line("hello", 1), &config, None);
        inner.put_line(1, line("world", 1), &config, None);
        // Make the pane tardy so row 0 (physical_top) gets the temporary lag overlay.
        inner.last_recv_time = Instant::now() - Duration::from_secs(10);
        inner.last_send_time = Instant::now();
    }

    let taken = state.take_lines_for_mut(0..2);
    assert!(
        taken.lines[0].as_str().contains("since last response"),
        "top row should show lag indicator while tardy"
    );
    assert_eq!(taken.lines[1].as_str(), "world");

    // Simulate make_all_stale running while lines are leased out.
    state.inner.borrow_mut().make_all_stale();
    state.restore_lines_after_mut(taken);

    let inner = state.inner.borrow();
    match inner.lines.peek(&0) {
        Some(LineEntry::Stale(l)) => {
            assert_eq!(l.as_str(), "hello", "lag overlay must not leak into cache");
        }
        other => panic!("expected Stale(hello) on row 0, got {:?}", other),
    }
    assert!(
        matches!(inner.lines.peek(&1), Some(LineEntry::Stale(_))),
        "row 1 must be restored as Stale after concurrent make_all_stale"
    );
}

#[test]
fn apply_hyperlinks_scans_unscanned_lines_in_place_without_disturbing_scanned_lines() {
    use std::sync::Arc;
    use termwiz::hyperlink::Rule;

    let state = test_renderable(false);
    let rule = Rule::new(r"https://\S+", "$0").unwrap();
    let retained = Arc::new(99u64);
    {
        let mut inner = state.inner.borrow_mut();
        let unscanned = line("visit https://example.com today", 1);
        inner.lines.put(0, LineEntry::Line(unscanned));

        let mut already_scanned = line("plain text", 1);
        already_scanned.scan_and_create_hyperlinks(&[rule.clone()]);
        already_scanned.set_appdata(Arc::clone(&retained));
        inner.lines.put(1, LineEntry::Line(already_scanned));
    }

    state.apply_hyperlinks(0..3, &[rule]);

    let inner = state.inner.borrow();
    match inner.lines.peek(&0) {
        Some(LineEntry::Line(l)) => {
            assert!(
                l.has_hyperlink(),
                "unscanned line should gain hyperlink in place"
            );
        }
        other => panic!("expected scanned Line on row 0, got {:?}", other),
    }
    match inner.lines.peek(&1) {
        Some(LineEntry::Line(l)) => {
            assert_eq!(
                l.get_appdata()
                    .and_then(|a| a.downcast_ref::<u64>().copied()),
                Some(99),
                "already-scanned line must remain untouched"
            );
        }
        other => panic!("expected untouched Line on row 1, got {:?}", other),
    }
    assert!(
        inner.lines.peek(&2).is_none(),
        "apply_hyperlinks must not synthesize or fetch missing rows"
    );
}

fn attach_cached_shape_hash(
    state: &super::RenderableState,
) -> std::sync::Arc<(SequenceNo, [u8; 16])> {
    state
        .inner
        .borrow_mut()
        .put_line(0, line("prompt", 1), &config::configuration(), None);
    let taken = state.take_lines_for_mut(0..1);
    let l = &taken.lines[0];
    let cached = std::sync::Arc::new((l.current_seqno(), l.compute_shape_hash()));
    l.set_appdata(cached.clone());
    state.restore_lines_after_mut(taken);
    cached
}

#[test]
fn lag_indicator_clears_appdata_on_overlaid_copy_without_disturbing_cache() {
    let state = test_renderable(true);
    let cached = attach_cached_shape_hash(&state);
    {
        let mut inner = state.inner.borrow_mut();
        inner.last_recv_time = Instant::now() - Duration::from_secs(10);
        inner.last_send_time = Instant::now();
    }

    let taken = state.take_lines_for_mut(0..1);
    assert_ne!(taken.lines[0].compute_shape_hash(), cached.1);
    assert!(
        taken.lines[0].get_appdata().is_none(),
        "lag overlay must invalidate cached shape hash on returned line"
    );
    state.restore_lines_after_mut(taken);

    // Same for get_lines path.
    let (_, fetched) = state.get_lines(0..1);
    assert!(fetched[0].get_appdata().is_none());

    // Once connection recovers, the underlying cached line still retains its appdata.
    state.inner.borrow_mut().last_recv_time = Instant::now();
    let recovered = state.take_lines_for_mut(0..1);
    assert_eq!(recovered.lines[0].as_str(), "prompt");
    assert!(recovered.lines[0].get_appdata().is_some());
    state.restore_lines_after_mut(recovered);
}

#[test]
fn local_echo_and_paste_predictions_clear_appdata() {
    let state = test_renderable(false);
    let cached = attach_cached_shape_hash(&state);
    {
        let mut inner = state.inner.borrow_mut();
        std::sync::Arc::get_mut(&mut inner.client)
            .unwrap()
            .local_echo_threshold_ms = Some(100);
        inner.last_input_rtt = 150;
        inner.predict_from_key_event(super::KeyCode::Char('X'), super::KeyModifiers::NONE);
    }
    let taken = state.take_lines_for_mut(0..1);
    assert_ne!(taken.lines[0].compute_shape_hash(), cached.1);
    assert!(
        taken.lines[0].get_appdata().is_none(),
        "predictive char echo must clear stale appdata"
    );
    // Re-attach appdata and test Backspace, Delete, and paste prediction.
    let next_cached = std::sync::Arc::new((
        taken.lines[0].current_seqno(),
        taken.lines[0].compute_shape_hash(),
    ));
    taken.lines[0].set_appdata(next_cached.clone());
    state.restore_lines_after_mut(taken);

    state
        .inner
        .borrow_mut()
        .predict_from_key_event(super::KeyCode::Backspace, super::KeyModifiers::NONE);
    let taken = state.take_lines_for_mut(0..1);
    assert!(
        taken.lines[0].get_appdata().is_none(),
        "predictive backspace must clear stale appdata"
    );
    let paste_cached = std::sync::Arc::new((
        taken.lines[0].current_seqno(),
        taken.lines[0].compute_shape_hash(),
    ));
    taken.lines[0].set_appdata(paste_cached.clone());
    state.restore_lines_after_mut(taken);

    state.inner.borrow_mut().predict_from_paste("abc");
    let taken = state.take_lines_for_mut(0..1);
    assert!(
        taken.lines[0].get_appdata().is_none(),
        "predictive paste must clear stale appdata"
    );
    state.restore_lines_after_mut(taken);
}

#[test]
fn taller_viewport_after_resize_grows_cache_capacity() {
    use mux::pane::Pane;
    use wezterm_term::TerminalSize;

    promise::spawn::set_schedulers(Box::new(drop), Box::new(drop));
    let pane = super::ClientPane::new(
        &test_client_inner(false),
        1,
        1,
        TerminalSize {
            rows: 24,
            cols: 80,
            ..Default::default()
        },
        "test",
    );
    let before = pane.renderable.lock().inner.borrow().lines.cap().get();
    let rows = before + 1;
    pane.resize(TerminalSize {
        rows,
        cols: 80,
        ..Default::default()
    })
    .unwrap();
    let state = pane.renderable.lock();
    assert!(state.inner.borrow().lines.cap().get() >= rows * 2);
    let config = config::configuration();
    for r in 0..(rows as isize) {
        state
            .inner
            .borrow_mut()
            .put_line(r, line("content", 1), &config, None);
    }
    let taken = state.take_lines_for_mut(0..(rows as isize));
    let present = taken
        .lines
        .iter()
        .filter(|l| l.as_str() == "content")
        .count();
    assert_eq!(present, rows);
    state.restore_lines_after_mut(taken);
}

#[test]
fn idle_evicted_rows_are_not_reported_dirty_until_invalidated() {
    promise::spawn::set_schedulers(Box::new(drop), Box::new(drop));
    let state = test_renderable(false);
    let config = config::configuration();
    {
        let mut inner = state.inner.borrow_mut();
        // Force LRU evictions with a small capacity.
        inner.lines = lru::LruCache::new(std::num::NonZeroUsize::new(64).unwrap());
        inner.dimensions.physical_top = 176;
        inner.dimensions.scrollback_rows = 200;
        for r in 0..200 {
            inner.put_line(r, line("content", 1), &config, None);
        }
        assert!(inner.lines.peek(&0).is_none());
        assert!(inner.lines.peek(&199).is_some());
    }
    let seq = state.get_current_seqno();
    assert!(
        state.get_changed_since(0..200, seq).is_empty(),
        "clean evicted rows must not be reported dirty at current seqno"
    );
    // An older seqno still reports evicted rows as dirty.
    assert!(!state.get_changed_since(0..200, 0).is_empty());

    // A remote dirty notification for an evicted row outside the viewport marks it dirty again.
    {
        let mut inner = state.inner.borrow_mut();
        inner.evicted_rows.remove(10);
    }
    let dirty = state.get_changed_since(0..200, seq);
    assert!(dirty.contains(10));
    assert_eq!(dirty.len(), 1);

    // make_all_stale clears evicted cleanliness tracking too.
    state.inner.borrow_mut().make_all_stale();
    assert!(!state.get_changed_since(0..200, seq).is_empty());
}

#[test]
fn reentrant_read_preserves_leased_row_while_allowing_server_updates() {
    promise::spawn::set_schedulers(Box::new(drop), Box::new(drop));
    let state = test_renderable(false);
    let _cached = attach_cached_shape_hash(&state);

    // Case 1: nested get_lines while row 0 is leased must not discard cached row 0.
    let taken = state.take_lines_for_mut(0..1);
    let _ = state.get_lines(0..1);
    assert!(
        matches!(
            state.inner.borrow().lines.peek(&0),
            Some(LineEntry::Leased { .. })
        ),
        "nested get_lines must keep leased marker intact instead of installing Fetching"
    );
    state.restore_lines_after_mut(taken);

    let after = state.take_lines_for_mut(0..1);
    assert_eq!(after.lines[0].as_str(), "prompt");
    assert!(after.lines[0].get_appdata().is_some());

    // Case 2: a genuine server push arriving while row 0 is leased must win over restoration.
    state
        .inner
        .borrow_mut()
        .put_line(0, line("server update", 10), &config::configuration(), None);
    state.restore_lines_after_mut(after);

    let latest = state.take_lines_for_mut(0..1);
    assert_eq!(latest.lines[0].as_str(), "server update");
    state.restore_lines_after_mut(latest);
}
