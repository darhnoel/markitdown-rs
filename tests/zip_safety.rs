//! Untrusted zip archives must not touch the filesystem outside the archive itself.

use markitdown::MarkItDown;
use std::fs;
use std::io::{Cursor, Write};
use zip::write::SimpleFileOptions;

fn make_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in entries {
        w.start_file(*name, SimpleFileOptions::default()).unwrap();
        w.write_all(data).unwrap();
    }
    w.finish().unwrap().into_inner()
}

#[test]
fn path_traversal_entry_does_not_touch_outside_file() {
    let dir = tempfile::tempdir().unwrap();
    let victim = dir.path().join("victim.csv");
    fs::write(&victim, "precious").unwrap();

    // Enough ../ to reach / from any temp dir, then back down to the victim.
    let evil_name = format!("{}{}", "../".repeat(32), victim.display());
    let zip_path = dir.path().join("evil.zip");
    fs::write(&zip_path, make_zip(&[(&evil_name, b"a,b\n1,2\n")])).unwrap();

    let out = MarkItDown::new()
        .convert(zip_path.to_str().unwrap(), None)
        .unwrap()
        .unwrap();

    assert_eq!(fs::read_to_string(&victim).unwrap(), "precious");
    assert!(out.text_content.contains("1,2"));
}

#[test]
fn entry_type_detection_does_not_read_filesystem() {
    // Entry names are attacker-controlled. Previously the type was sniffed by reading
    // the file at that name on disk (and an extensionless name like /dev/zero was read
    // in full). Here the disk file looks like a PDF; the entry itself is CSV.
    let dir = tempfile::tempdir().unwrap();
    let real = dir.path().join("decoy.csv");
    fs::write(&real, b"%PDF-1.4\n").unwrap();
    let data = make_zip(&[(real.to_str().unwrap(), b"a,b\n1,2\n")]);

    let out = MarkItDown::new().convert_bytes(&data, None).unwrap().unwrap();
    assert!(out.text_content.contains("1,2"), "entry typed from disk, not its content");
}

#[test]
fn oversized_entry_is_rejected() {
    let big = vec![b'a'; (markitdown::MAX_ZIP_ENTRY_SIZE + 1) as usize];
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .large_file(true);
    w.start_file("bomb.txt", opts).unwrap();
    w.write_all(&big).unwrap();
    let data = w.finish().unwrap().into_inner();
    drop(big);

    let err = MarkItDown::new().convert_bytes(&data, None).unwrap_err();
    assert!(err.to_string().contains("exceeds"));
}
