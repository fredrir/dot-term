use codec::{ErrorResponse, GetClipboard, GetCodecVersionResponse, PaneRemoved, SpawnResponse};

use super::*;

fn frame(pdu: Pdu, serial: u64) -> Vec<u8> {
    let mut bytes = Vec::new();
    pdu.encode(&mut bytes, serial).unwrap();
    bytes
}

fn version(codec_vers: usize) -> Pdu {
    Pdu::GetCodecVersionResponse(GetCodecVersionResponse {
        codec_vers,
        version_string: "test".into(),
        executable_path: "/bin/wezterm".into(),
        config_file_path: None,
    })
}

#[test]
fn frames_may_arrive_in_pieces_or_together() {
    let client = MuxClient::new("phone".into());
    let mut bytes = frame(Pdu::PaneRemoved(PaneRemoved { pane_id: 7 }), 0);
    bytes.extend(frame(Pdu::PaneRemoved(PaneRemoved { pane_id: 8 }), 0));
    let rest = bytes.split_off(2);
    assert_eq!(client.receive(bytes).unwrap(), []);
    assert_eq!(
        client.receive(rest).unwrap(),
        [
            MuxEvent::PaneClosed { pane_id: 7 },
            MuxEvent::PaneClosed { pane_id: 8 }
        ]
    );
}

#[test]
fn identifies_only_to_a_matching_server() {
    let client = MuxClient::new("phone".into());
    let events = client
        .receive(frame(version(CODEC_VERSION + 1), 1))
        .unwrap();
    assert!(matches!(events[..], [MuxEvent::Incompatible { .. }]));
    assert!(client.take_outbound().is_empty());

    let events = client.receive(frame(version(CODEC_VERSION), 1)).unwrap();
    assert!(matches!(events[..], [MuxEvent::Ready { .. }]));
    assert!(!client.take_outbound().is_empty());
}

#[test]
fn server_errors_are_reported() {
    let client = MuxClient::new("phone".into());
    let error = Pdu::ErrorResponse(ErrorResponse {
        reason: "no such pane".into(),
    });
    assert_eq!(
        client.receive(frame(error, 3)).unwrap(),
        [MuxEvent::Failed {
            reason: "no such pane".into()
        }]
    );
}

fn sent(client: &MuxClient) -> Vec<Pdu> {
    let mut bytes = client.take_outbound();
    std::iter::from_fn(|| decode_next(&mut bytes).unwrap())
        .map(|decoded| decoded.pdu)
        .collect()
}

#[test]
fn clipboard_queries_are_offered_and_answered_as_pane_input() {
    let client = MuxClient::new("phone".into());
    client.receive(frame(version(CODEC_VERSION), 1)).unwrap();
    assert!(sent(&client).contains(&Pdu::ServeClipboard(ServeClipboard {})));

    let query = Pdu::GetClipboard(GetClipboard {
        pane_id: 7,
        selection: ClipboardSelection::Clipboard,
    });
    let asked = MuxEvent::ClipboardQuery {
        pane_id: 7,
        primary: false,
    };
    assert_eq!(client.receive(frame(query, 0)).unwrap(), [asked]);

    let reply = |data: &str| {
        [Pdu::WriteToPane(WriteToPane {
            pane_id: 7,
            data: data.into(),
        })]
    };
    client
        .answer_clipboard(7, false, Some("text".into()))
        .unwrap();
    assert_eq!(sent(&client), reply("\x1b]52;c;dGV4dA==\x1b\\"));
    client.answer_clipboard(7, true, None).unwrap();
    assert_eq!(sent(&client), reply("\x1b]52;p;\x1b\\"));
}

#[test]
fn opened_tabs_and_failures_to_open_one_are_reported() {
    let client = MuxClient::new("phone".into());
    client.open_tab(Some(3)).unwrap();
    client.open_tab(None).unwrap();
    let windows: Vec<_> = sent(&client)
        .into_iter()
        .map(|pdu| match pdu {
            Pdu::SpawnV2(spawn) => (spawn.window_id, spawn.workspace),
            other => panic!("unexpected {other:?}"),
        })
        .collect();
    assert_eq!(
        windows,
        [
            (Some(3), DEFAULT_WORKSPACE.into()),
            (None, DEFAULT_WORKSPACE.into())
        ]
    );

    let opened = Pdu::SpawnResponse(SpawnResponse {
        tab_id: 5,
        pane_id: 7,
        window_id: 3,
        size: TerminalSize::default(),
    });
    assert_eq!(
        client.receive(frame(opened, 1)).unwrap(),
        [MuxEvent::TabOpened { pane_id: 7 }]
    );

    let error = || {
        Pdu::ErrorResponse(ErrorResponse {
            reason: "no shell".into(),
        })
    };
    let reason = || "no shell".into();
    assert_eq!(
        client.receive(frame(error(), 2)).unwrap(),
        [MuxEvent::OpenTabFailed { reason: reason() }]
    );
    assert_eq!(
        client.receive(frame(error(), 2)).unwrap(),
        [MuxEvent::Failed { reason: reason() }]
    );
}
