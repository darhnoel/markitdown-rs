//! Snapshot tests: compare each fixture's Markdown against tests/golden/<file>.md.
//! Regenerate with `UPDATE_GOLDEN=1 cargo test --test golden`.

use markitdown::MarkItDown;
use std::fs;
use std::path::Path;

const FIXTURES: &[&str] = &[
    "test.atom",
    "test.csv",
    "test.docx",
    "test.pdf",
    "test.pptx",
    "test.xlsx",
    "test.xml",
    "test.zip",
    "test_blog.html",
];

/// Outputs larger than this are stored as a SHA-256 digest to keep the repo small.
const MAX_INLINE: usize = 64 * 1024;

fn check(name: &str, kind: &str, actual: &str) {
    let digest;
    let actual = if actual.len() > MAX_INLINE {
        use sha2::{Digest, Sha256};
        let hex: String = Sha256::digest(actual.as_bytes())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        digest = format!("sha256:{hex}\n");
        digest.as_str()
    } else {
        actual
    };
    let golden = Path::new("tests/golden").join(format!("{name}.{kind}.md"));
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        fs::create_dir_all(golden.parent().unwrap()).unwrap();
        fs::write(&golden, actual).unwrap();
        return;
    }
    let expected = fs::read_to_string(&golden)
        .unwrap_or_else(|_| panic!("missing {}; run with UPDATE_GOLDEN=1", golden.display()));
    assert_eq!(actual, expected, "output for {name} ({kind}) changed");
}

#[test]
fn golden_path() {
    let md = MarkItDown::new();
    for name in FIXTURES {
        let path = format!("tests/test_files/{name}");
        let out = md.convert(&path, None).unwrap().unwrap();
        check(name, "path", &out.text_content);
    }
}

#[test]
fn golden_bytes() {
    let md = MarkItDown::new();
    for name in FIXTURES {
        let path = format!("tests/test_files/{name}");
        let bytes = fs::read(&path).unwrap();
        let ext = Path::new(name).extension().unwrap().to_str().unwrap();
        let opts = markitdown::model::ConversionOptions {
            file_extension: Some(format!(".{ext}")),
            url: None,
            llm_client: None,
            llm_model: None,
        };
        let out = md.convert_bytes(&bytes, Some(opts)).unwrap().unwrap();
        check(name, "bytes", &out.text_content);
    }
}
