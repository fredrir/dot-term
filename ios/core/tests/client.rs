use codec::{ErrorResponse, GetCodecVersionResponse, PaneRemoved};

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
