use super::*;
use std::os::unix::net::UnixDatagram;

#[test]
fn encodes_journal_fields_and_sends_datagram() {
    let dir = tempfile::tempdir().unwrap();
    let sock_path = dir.path().join("journal.sock");
    let server = UnixDatagram::bind(&sock_path).unwrap();

    write_to(
        &sock_path,
        Level::Info,
        "backups/photos",
        "Snapshot abc12345",
        "Snapshot abc12345\n\nRepository: local",
    );

    let mut buf = [0u8; 4096];
    let n = server.recv(&mut buf).unwrap();
    let payload = String::from_utf8_lossy(&buf[..n]);
    assert!(payload.contains("PRIORITY=6\n"), "{payload}");
    assert!(payload.contains("SYSLOG_IDENTIFIER=bunker\n"), "{payload}");
    assert!(
        payload.contains("BUNKER_TOPIC=backups/photos\n"),
        "{payload}"
    );
    assert!(
        payload.contains("Snapshot abc12345\n\nRepository: local"),
        "{payload}"
    );
}

#[test]
fn encodes_multiline_messages_in_binary_format() {
    let bytes = encode_entry(Level::Error, "backups/db", "line1\nline2");
    let marker = b"MESSAGE\n";
    let pos = bytes
        .windows(marker.len())
        .position(|w| w == marker)
        .unwrap();
    let len_bytes: [u8; 8] = bytes[pos + marker.len()..pos + marker.len() + 8]
        .try_into()
        .unwrap();
    assert_eq!(u64::from_le_bytes(len_bytes), 11);
}

#[test]
fn formats_bytes_and_duration() {
    assert_eq!(format_bytes(512), "512 B");
    assert_eq!(format_bytes(2048), "2.0 KiB");
    assert_eq!(format_bytes(5 * 1024 * 1024), "5.0 MiB");
    assert_eq!(format_duration(Duration::from_millis(1250)), "1.2s");
    assert_eq!(format_duration(Duration::from_secs(75)), "1m15s");
}
