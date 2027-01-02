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
fn line_cache_capacity_covers_scrollback_viewport_and_live_history() {
    assert_eq!(super::line_cache_capacity(30_000, 60, 60).get(), 30_061);
    assert_eq!(super::line_cache_capacity(3_500, 24, 3_524).get(), 3_548);
    assert_eq!(super::line_cache_capacity(3_500, 40, 3_540).get(), 3_580);
    assert_eq!(super::line_cache_capacity(500, 60, 60).get(), 561);
    assert_eq!(super::line_cache_capacity(50, 24, 24).get(), 128);
    assert_eq!(super::line_cache_capacity(1_000, 700, 700).get(), 1_701);
    assert_eq!(super::line_cache_capacity(1_000, 24, 5_000).get(), 5_024);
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

fn read_lines_via_with_lines_mut(
    state: &super::RenderableState,
    range: std::ops::Range<wezterm_term::StableRowIndex>,
) -> Vec<(String, [u8; 16], bool)> {
    struct Capture(Vec<(String, [u8; 16], bool)>);
    impl mux::pane::WithPaneLines for Capture {
        fn with_lines_mut(
            &mut self,
            _first_row: wezterm_term::StableRowIndex,
            lines: &mut [&mut Line],
        ) {
            for line in lines {
                self.0.push((
                    line.as_str().into_owned(),
                    line.compute_shape_hash(),
                    line.get_appdata().is_some(),
                ));
            }
        }
    }
    let mut capture = Capture(Vec::new());
    state.with_lines_mut(range, &mut capture);
    capture.0
}

#[test]
fn with_lines_mut_persists_appdata_allows_metadata_recovers_from_panic_and_serializes_readers() {
    use mux::pane::{Pane, WithPaneLines};
    use std::sync::{Arc, Barrier};
    use wezterm_term::{StableRowIndex, TerminalSize};

    promise::spawn::set_schedulers(Box::new(drop), Box::new(drop));
    let pane = Arc::new(super::ClientPane::new(
        &test_client_inner(false),
        1,
        1,
        TerminalSize {
            rows: 24,
            cols: 80,
            ..TerminalSize::default()
        },
        "test",
    ));
    {
        let renderable = pane.renderable.lock();
        let mut inner = renderable.inner.borrow_mut();
        let config = config::configuration();
        for row in 0..3 {
            inner.put_line(row, line(&format!("line {row}"), 1), &config, None);
        }
    }

    struct AttachAndMetadataCheck<'a> {
        pane: &'a super::ClientPane,
        retained: &'a mut Vec<Arc<u64>>,
        saw_existing: usize,
    }
    impl WithPaneLines for AttachAndMetadataCheck<'_> {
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
    let mut first = AttachAndMetadataCheck {
        pane: &pane,
        retained: &mut retained,
        saw_existing: 0,
    };
    pane.with_lines_mut(0..3, &mut first);
    assert_eq!(first.saw_existing, 0);

    let mut second = AttachAndMetadataCheck {
        pane: &pane,
        retained: &mut retained,
        saw_existing: 0,
    };
    pane.with_lines_mut(0..3, &mut second);
    assert_eq!(
        second.saw_existing, 3,
        "appdata must persist across renders"
    );

    // Concurrent get_lines from another thread synchronizes and never observes blank lines.
    let entered = Arc::new(Barrier::new(2));
    let reader_pane = Arc::clone(&pane);
    let reader_entered = Arc::clone(&entered);
    let reader = std::thread::spawn(move || {
        reader_entered.wait();
        let (_, lines) = reader_pane.get_lines(0..3);
        lines
            .into_iter()
            .map(|l| l.as_str().into_owned())
            .collect::<Vec<_>>()
    });
    struct SynchronizeWithReader {
        entered: Arc<Barrier>,
    }
    impl WithPaneLines for SynchronizeWithReader {
        fn with_lines_mut(&mut self, _first_row: StableRowIndex, lines: &mut [&mut Line]) {
            self.entered.wait();
            std::thread::sleep(Duration::from_millis(20));
            assert_eq!(lines[0].as_str(), "line 0");
        }
    }
    pane.with_lines_mut(0..3, &mut SynchronizeWithReader { entered });
    assert_eq!(
        reader.join().unwrap(),
        vec![
            "line 0".to_string(),
            "line 1".to_string(),
            "line 2".to_string(),
        ]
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

    let mut after_panic = AttachAndMetadataCheck {
        pane: &pane,
        retained: &mut retained,
        saw_existing: 0,
    };
    pane.with_lines_mut(0..3, &mut after_panic);
    assert_eq!(after_panic.saw_existing, 3);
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
    struct Attach(Option<std::sync::Arc<(SequenceNo, [u8; 16])>>);
    impl mux::pane::WithPaneLines for Attach {
        fn with_lines_mut(
            &mut self,
            _first_row: wezterm_term::StableRowIndex,
            lines: &mut [&mut Line],
        ) {
            let l = &lines[0];
            let cached = std::sync::Arc::new((l.current_seqno(), l.compute_shape_hash()));
            l.set_appdata(cached.clone());
            self.0 = Some(cached);
        }
    }
    let mut attach = Attach(None);
    state.with_lines_mut(0..1, &mut attach);
    attach.0.unwrap()
}

#[test]
fn lag_indicator_clears_appdata_on_overlaid_copy_without_disturbing_cache() {
    let state = test_renderable(true);
    let cached = attach_cached_shape_hash(&state);
    {
        let inner = state.inner.borrow();
        let mut liveness = inner.liveness.lock();
        liveness.last_recv_time = Instant::now() - Duration::from_secs(10);
        liveness.last_send_time = Instant::now();
    }

    let overlaid = read_lines_via_with_lines_mut(&state, 0..1);
    assert!(overlaid[0].0.contains("since last response"));
    assert_ne!(overlaid[0].1, cached.1);
    assert!(
        !overlaid[0].2,
        "lag overlay must invalidate cached shape hash on returned line"
    );

    // Same for get_lines path.
    let (_, fetched) = state.get_lines(0..1);
    assert!(fetched[0].get_appdata().is_none());

    // Once connection recovers, the underlying cached line still retains its text and appdata.
    state.inner.borrow().liveness.lock().last_recv_time = Instant::now();
    let recovered = read_lines_via_with_lines_mut(&state, 0..1);
    assert_eq!(recovered[0].0, "prompt");
    assert!(recovered[0].2);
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
    let after_char = read_lines_via_with_lines_mut(&state, 0..1);
    assert_ne!(after_char[0].1, cached.1);
    assert!(
        !after_char[0].2,
        "predictive char echo must clear stale appdata"
    );

    // Re-attach appdata and test Backspace and paste prediction.
    let next_cached = std::sync::Arc::new((1usize, after_char[0].1));
    struct Reattach(std::sync::Arc<(SequenceNo, [u8; 16])>);
    impl mux::pane::WithPaneLines for Reattach {
        fn with_lines_mut(
            &mut self,
            _first_row: wezterm_term::StableRowIndex,
            lines: &mut [&mut Line],
        ) {
            lines[0].set_appdata(self.0.clone());
        }
    }
    state.with_lines_mut(0..1, &mut Reattach(next_cached.clone()));
    state
        .inner
        .borrow_mut()
        .predict_from_key_event(super::KeyCode::Backspace, super::KeyModifiers::NONE);
    let after_bs = read_lines_via_with_lines_mut(&state, 0..1);
    assert!(
        !after_bs[0].2,
        "predictive backspace must clear stale appdata"
    );

    state.with_lines_mut(0..1, &mut Reattach(next_cached.clone()));
    state.inner.borrow_mut().predict_from_paste("abc");
    let after_paste = read_lines_via_with_lines_mut(&state, 0..1);
    assert!(
        !after_paste[0].2,
        "predictive paste must clear stale appdata"
    );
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
    let visible = read_lines_via_with_lines_mut(&state, 0..(rows as isize));
    let present = visible
        .iter()
        .filter(|(text, _, _)| text == "content")
        .count();
    assert_eq!(present, rows);
}

#[test]
fn idle_relay_after_palette_change_eviction_and_scrollback_trim_reports_no_phantom_dirty_rows() {
    promise::spawn::set_schedulers(Box::new(drop), Box::new(drop));
    let state = test_renderable(false);
    let config = config::configuration();
    let end = 4000;
    let live_start;
    {
        let mut inner = state.inner.borrow_mut();
        let rows = config.scrollback_lines + inner.dimensions.viewport_rows;
        live_start = end - rows as isize;
        inner.dimensions.scrollback_top = live_start;
        inner.dimensions.scrollback_rows = rows;
        inner.dimensions.physical_top = end - inner.dimensions.viewport_rows as isize;
        inner.ensure_cache_capacity();
        for row in 0..end {
            inner.put_line(row, line("content", 1), &config, None);
        }
    }
    let seq = state.get_current_seqno();
    assert!(state.get_changed_since(0..end, seq).is_empty());

    // Simulate a palette change (make_all_stale) followed by refreshing only the viewport.
    {
        let mut inner = state.inner.borrow_mut();
        inner.make_all_stale();
        let top = inner.dimensions.physical_top;
        for row in top..end {
            inner.put_line(row, line("content", 1), &config, None);
        }
    }
    let seq = state.get_current_seqno();
    assert!(state.get_changed_since(0..end, seq).is_empty());
    assert!(state.get_changed_since(0..end, seq).is_empty());

    // Even at seqno = 0, rows before scrollback_top are never reported dirty.
    let initial = state.get_changed_since(0..end, 0);
    assert!(initial.iter().all(|r| r.start >= live_start));

    // Also verify small-cache eviction + make_all_stale + remote !fetchable dirty notification.
    let small = test_renderable(false);
    {
        let mut inner = small.inner.borrow_mut();
        inner.lines = lru::LruCache::new(std::num::NonZeroUsize::new(64).unwrap());
        inner.dimensions.scrollback_top = 20;
        inner.dimensions.physical_top = 176;
        inner.dimensions.scrollback_rows = 180;
        for r in 0..200 {
            inner.put_line(r, line("content", 1), &config, None);
        }
        assert!(inner.lines.peek(&20).is_none());
        assert!(inner.lines.peek(&199).is_some());
    }
    let seq = small.get_current_seqno();
    assert!(small.get_changed_since(0..200, seq).is_empty());

    small.inner.borrow_mut().make_all_stale();
    assert!(
        small.get_changed_since(0..200, seq).is_empty(),
        "make_all_stale must not turn clean evicted rows into perpetual dirty rows"
    );

    // An older seqno still sees evicted live rows (clamped to scrollback_top) as dirty.
    let older = small.get_changed_since(0..200, 0);
    assert!(older.contains(20));
    assert!(!older.contains(19));

    // A remote dirty delta for an uncached scrollback row reports dirty once, then settles.
    {
        let mut inner = small.inner.borrow_mut();
        let next_seq = inner.seqno + 1;
        inner.seqno = next_seq;
        inner.uncached_seqno.insert_range(50, 51, next_seq);
    }
    let dirty_once = small.get_changed_since(0..200, seq);
    assert!(dirty_once.contains(50));
    assert_eq!(dirty_once.len(), 1);
    let after_seq = small.get_current_seqno();
    assert!(
        small.get_changed_since(0..200, after_seq).is_empty(),
        "uncached remote dirty row must not repeat on subsequent idle polls"
    );
}

#[test]
fn distinct_scrollback_invalidations_only_report_newly_dirtied_rows() {
    use mux::Mux;
    use std::sync::Arc;

    let _serial = crate::domain::dot_term_window_tests::MUX_TEST_LOCK
        .lock()
        .unwrap();
    promise::spawn::set_schedulers(Box::new(drop), Box::new(drop));
    let mux = Arc::new(Mux::new(None));
    Mux::set_mux(&mux);
    struct Cleanup;
    impl Drop for Cleanup {
        fn drop(&mut self) {
            Mux::shutdown();
        }
    }
    let _cleanup = Cleanup;

    let state = test_renderable(false);
    {
        let mut inner = state.inner.borrow_mut();
        inner.dimensions.physical_top = 176;
        inner.dimensions.scrollback_rows = 200;
        inner.put_line(176, line("cursor", 1), &config::configuration(), None);
        inner.cursor_position.y = 176;
    }
    let notify = |range: std::ops::Range<isize>| {
        let mut inner = state.inner.borrow_mut();
        let delta = codec::GetPaneRenderChangesResponse {
            pane_id: 1,
            mouse_grabbed: false,
            alt_screen_active: false,
            cursor_position: inner.cursor_position,
            dimensions: inner.dimensions,
            dirty_lines: vec![range],
            title: "test".to_string(),
            working_dir: None,
            bonus_lines: Vec::<(isize, Line)>::new().into(),
            input_serial: None,
            seqno: inner.seqno + 1,
        };
        inner.apply_changes_to_surface(delta, vec![(176, line("cursor", 1))]);
    };

    let before = state.get_current_seqno();
    notify(0..150);
    let seq1 = state.get_current_seqno();
    assert_eq!(state.get_changed_since(0..200, before).len(), 150);
    assert!(state.get_changed_since(0..200, seq1).is_empty());

    // Invalidating one additional uncached row must not re-dirty the prior 150 rows.
    notify(150..151);
    let seq2 = state.get_current_seqno();
    let again = state.get_changed_since(0..200, seq1);
    assert_eq!(again.len(), 1);
    assert!(again.contains(150));
    assert!(state.get_changed_since(0..200, seq2).is_empty());

    // Invalidating a middle sub-range splits cleanly without re-dirtying neighbors.
    notify(50..60);
    let mid = state.get_changed_since(0..200, seq2);
    assert_eq!(mid.len(), 10);
    assert!(mid.contains(50));
    assert!(mid.contains(59));
    assert!(!mid.contains(49));
    assert!(!mid.contains(60));
}

#[test]
fn row_seqno_map_splits_coalesces_and_prunes_ranges() {
    let mut map = super::RowSeqnoMap::default();
    map.insert_range(0, 100, 1);
    map.insert_range(100, 150, 1);
    assert_eq!(map.ranges.len(), 1, "adjacent equal seqnos should coalesce");

    map.insert_range(40, 60, 2);
    assert_eq!(map.ranges.len(), 3);
    assert_eq!(map.get(39), Some(1));
    assert_eq!(map.get(40), Some(2));
    assert_eq!(map.get(59), Some(2));
    assert_eq!(map.get(60), Some(1));

    // Re-inserting original seqno heals the split back into a single range.
    map.insert_range(40, 60, 1);
    assert_eq!(map.ranges.len(), 1);

    map.prune_before(25);
    assert_eq!(map.get(24), None);
    assert_eq!(map.get(25), Some(1));
    assert_eq!(map.get(149), Some(1));
}
