use super::*;

#[test]
fn dot_term_attaching_to_an_idle_pane_replays_existing_user_vars_once() {
    config::designate_this_as_the_main_thread();
    let pair = portable_pty::native_pty_system()
        .openpty(portable_pty::PtySize::default())
        .unwrap();
    let child = pair
        .slave
        .spawn_command(portable_pty::CommandBuilder::new("/usr/bin/true"))
        .unwrap();
    let writer = pair.master.take_writer().unwrap();
    let mut terminal = wezterm_term::Terminal::new(
        wezterm_term::TerminalSize::default(),
        Arc::new(TermConfig::new()),
        "test",
        "test",
        Box::new(std::io::sink()),
    );
    // This value was emitted before the client attached.
    terminal.advance_bytes(b"\x1b]1337;SetUserVar=dot_term_test=YmVmb3Jl\x07");
    let pane: Arc<dyn Pane> = Arc::new(mux::localpane::LocalPane::new(
        1,
        terminal,
        child,
        pair.master,
        writer,
        0,
        String::new(),
    ));
    let messages = Arc::new(Mutex::new(Vec::new()));
    let captured = Arc::clone(&messages);
    let sender = PduSender::new(move |message| {
        if let Pdu::NotifyAlert(NotifyAlert {
            pane_id,
            alert: Alert::SetUserVar { name, value },
        }) = message.pdu
        {
            captured.lock().unwrap().push((pane_id, name, value));
        }
        Ok(())
    });
    let connection = Arc::new(Mutex::new(PerPane::default()));
    maybe_push_pane_changes(&pane, sender.clone(), Arc::clone(&connection)).unwrap();
    assert_eq!(
        *messages.lock().unwrap(),
        vec![(1, "dot_term_test".into(), "before".into())]
    );
    messages.lock().unwrap().clear();
    maybe_push_pane_changes(&pane, sender.clone(), connection).unwrap();
    assert!(messages.lock().unwrap().is_empty());
    // A different connection receives its own snapshot, including idle panes.
    maybe_push_pane_changes(&pane, sender, Arc::new(Mutex::new(PerPane::default()))).unwrap();
    assert_eq!(
        *messages.lock().unwrap(),
        vec![(1, "dot_term_test".into(), "before".into())]
    );
}

#[test]
fn dot_term_compute_changes_fetches_only_dirty_viewport_rows_and_dedups_cursor() {
    config::designate_this_as_the_main_thread();

    let dims = RenderableDimensions {
        cols: 80,
        viewport_rows: 24,
        scrollback_rows: 34,
        physical_top: 10,
        scrollback_top: 0,
        dpi: 96,
        pixel_width: 0,
        pixel_height: 0,
        reverse_video: false,
    };
    let mut dirty = rangeset::RangeSet::new();
    dirty.add_range(2..4);
    dirty.add_range(8..12);
    dirty.add(15);
    dirty.add_range(32..40);
    assert_eq!(
        viewport_dirty_ranges(&dirty, dims),
        vec![10..12, 15..16, 32..34]
    );

    let pair = portable_pty::native_pty_system()
        .openpty(portable_pty::PtySize::default())
        .unwrap();
    let child = pair
        .slave
        .spawn_command(portable_pty::CommandBuilder::new("/usr/bin/true"))
        .unwrap();
    let writer = pair.master.take_writer().unwrap();
    let mut terminal = wezterm_term::Terminal::new(
        wezterm_term::TerminalSize {
            rows: 24,
            cols: 80,
            ..Default::default()
        },
        Arc::new(TermConfig::new()),
        "test",
        "test",
        Box::new(std::io::sink()),
    );
    // Push 30 lines so physical_top advances into scrollback.
    for i in 0..30 {
        terminal.advance_bytes(format!("line {i}\r\n").as_bytes());
    }
    let pane = Arc::new(mux::localpane::LocalPane::new(
        2,
        terminal,
        child,
        pair.master,
        writer,
        0,
        String::new(),
    ));
    let dyn_pane: Arc<dyn Pane> = pane.clone();

    // Baseline sync consumes initial screen state.
    let mut per_pane = PerPane::default();
    assert!(per_pane.compute_changes(&dyn_pane, None).is_some());
    assert!(per_pane.compute_changes(&dyn_pane, None).is_none());

    // Mutate only the cursor row: bonus_lines must contain just that row once (no duplicate).
    let mut parser = termwiz::escape::parser::Parser::new();
    let cursor_row = dyn_pane.get_cursor_position().y;
    dyn_pane.perform_actions(parser.parse_as_vec(b"hello"));
    let resp = per_pane.compute_changes(&dyn_pane, None).unwrap();
    let (bonus_rows, _) = resp.bonus_lines.extract_data();
    assert_eq!(
        bonus_rows.iter().map(|(row, _)| *row).collect::<Vec<_>>(),
        vec![cursor_row]
    );
    assert!(resp.dirty_lines.is_empty());

    // Mutate two disjoint rows (rows 2 and 10, 0-based) and park cursor on row 20 without writing there.
    let top = dyn_pane.get_dimensions().physical_top;
    dyn_pane.perform_actions(parser.parse_as_vec(b"\x1b[3;1Hrow-two\x1b[11;1Hrow-ten\x1b[21;1H"));
    let resp2 = per_pane.compute_changes(&dyn_pane, None).unwrap();
    let (bonus_rows2, _) = resp2.bonus_lines.extract_data();
    assert_eq!(
        bonus_rows2.iter().map(|(row, _)| *row).collect::<Vec<_>>(),
        vec![top + 2, top + 10, top + 20]
    );
    assert!(resp2.dirty_lines.is_empty());
}
