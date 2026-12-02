use crate::error::MarkitdownError;
use crate::model::{ConversionOptions, DocumentConverter, DocumentConverterResult};
use quick_xml::escape::resolve_predefined_entity;
use quick_xml::events::{BytesRef, Event};
use quick_xml::reader::Reader;
use std::fs;
use std::io::{Cursor, Read};
use zip::ZipArchive;

pub struct PptxConverter;

fn check_extension(args: &Option<ConversionOptions>) -> Result<(), MarkitdownError> {
    if let Some(ext) = args.as_ref().and_then(|o| o.file_extension.as_ref()) {
        if ext != ".pptx" {
            return Err(MarkitdownError::InvalidFile(format!(
                "Expected .pptx file, got {}",
                ext
            )));
        }
    }
    Ok(())
}

impl DocumentConverter for PptxConverter {
    fn convert(
        &self,
        local_path: &str,
        args: Option<ConversionOptions>,
    ) -> Result<DocumentConverterResult, MarkitdownError> {
        check_extension(&args)?;
        let data = fs::read(local_path)?;
        pptx_to_markdown(&data)
    }

    fn convert_bytes(
        &self,
        bytes: &[u8],
        args: Option<ConversionOptions>,
    ) -> Result<DocumentConverterResult, MarkitdownError> {
        check_extension(&args)?;
        pptx_to_markdown(bytes)
    }
}

fn pptx_to_markdown(bytes: &[u8]) -> Result<DocumentConverterResult, MarkitdownError> {
    let mut archive = ZipArchive::new(Cursor::new(bytes))?;
    let mut markdown = String::new();
    let mut slide = 1;

    for i in 0..archive.len() {
        let mut file = archive.by_index(i).map_err(|e| {
            MarkitdownError::Zip(format!("Failed to access file in ZIP archive: {}", e))
        })?;
        let is_slide = file
            .name()
            .map(|n| n.starts_with("ppt/slides/") && n.ends_with(".xml"))
            .unwrap_or(false);
        if !is_slide {
            continue;
        }
        markdown.push_str(&format!("<!-- Slide number: {} -->\n\n", slide));
        slide += 1;

        let mut content = String::new();
        file.read_to_string(&mut content).map_err(|e| {
            MarkitdownError::ParseError(format!("Failed to read slide content: {}", e))
        })?;
        slide_to_markdown(&content, &mut markdown)?;
    }

    Ok(DocumentConverterResult {
        title: None,
        text_content: markdown,
    })
}

fn xml_err(e: impl std::fmt::Display) -> MarkitdownError {
    MarkitdownError::ParseError(format!("Failed to read XML event: {}", e))
}

/// Text for an entity or character reference (`&amp;`, `&#8217;`, ...).
/// quick-xml >= 0.38 reports these as separate events instead of inside `Text`.
fn resolve_ref(r: &BytesRef<'_>) -> Result<String, MarkitdownError> {
    if let Some(ch) = r.resolve_char_ref().map_err(xml_err)? {
        return Ok(ch.to_string());
    }
    let name = r.decode().map_err(xml_err)?;
    Ok(resolve_predefined_entity(&name)
        .map(str::to_string)
        // Unknown entity: keep it literally rather than dropping text.
        .unwrap_or_else(|| format!("&{};", name)))
}

/// Append the Markdown for one slide's XML.
///
/// Single pass over the events, so truncated or malformed XML ends at `Eof`
/// instead of spinning forever inside a nested loop.
fn slide_to_markdown(xml: &str, markdown: &mut String) -> Result<(), MarkitdownError> {
    let mut reader = Reader::from_str(xml);

    let mut in_txbody = false; // inside <p:txBody>: text goes straight to output
    let mut in_text = false; // inside <a:t>
    let mut table: Option<Vec<Vec<String>>> = None; // inside <a:tbl>
    let mut cell: Option<String> = None; // inside <a:tc>

    loop {
        match reader.read_event().map_err(xml_err)? {
            Event::Start(e) => match e.name().as_ref() {
                b"p:txBody" => in_txbody = true,
                b"a:t" => in_text = true,
                b"a:tbl" => table = Some(Vec::new()),
                b"a:tr" => {
                    if let Some(rows) = table.as_mut() {
                        rows.push(Vec::new());
                    }
                }
                b"a:tc" if table.is_some() => cell = Some(String::new()),
                _ => {}
            },
            Event::End(e) => match e.name().as_ref() {
                b"p:txBody" => {
                    in_txbody = false;
                    markdown.push_str("\n\n");
                }
                b"a:t" => in_text = false,
                b"a:tc" => {
                    if let (Some(text), Some(row)) =
                        (cell.take(), table.as_mut().and_then(|t| t.last_mut()))
                    {
                        row.push(text);
                    }
                }
                b"a:tbl" => {
                    if let Some(rows) = table.take() {
                        push_table(&rows, markdown);
                    }
                }
                _ => {}
            },
            Event::Text(t) if in_text => {
                push_text(&t.decode().map_err(xml_err)?, in_txbody, &mut cell, markdown)
            }
            Event::CData(t) if in_text => {
                push_text(&t.decode().map_err(xml_err)?, in_txbody, &mut cell, markdown)
            }
            Event::GeneralRef(r) if in_text => {
                push_text(&resolve_ref(&r)?, in_txbody, &mut cell, markdown)
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(())
}

fn push_text(text: &str, in_txbody: bool, cell: &mut Option<String>, markdown: &mut String) {
    if let Some(c) = cell.as_mut() {
        c.push_str(text);
    } else if in_txbody {
        markdown.push_str(text);
    }
}

fn push_table(rows: &[Vec<String>], markdown: &mut String) {
    let Some(header) = rows.first() else { return };
    let esc = |s: &str| s.replace('|', "\\|");

    markdown.push('|');
    for c in header {
        markdown.push_str(&format!(" {} |", esc(c)));
    }
    markdown.push_str("\n|");
    for _ in header {
        markdown.push_str("---|");
    }
    markdown.push('\n');
    for row in &rows[1..] {
        markdown.push('|');
        for c in row {
            markdown.push_str(&format!(" {} |", esc(c)));
        }
        markdown.push('\n');
    }
    markdown.push('\n');
}

#[cfg(test)]
mod tests {
    use super::*;

    const NS: &str = r#"xmlns:a="a" xmlns:p="p""#;

    fn slide(body: &str) -> String {
        let mut md = String::new();
        slide_to_markdown(&format!("<p:sld {NS}>{body}</p:sld>"), &mut md).unwrap();
        md
    }

    #[test]
    fn entities_are_kept() {
        let md = slide("<p:txBody><a:p><a:r><a:t>Tom &amp; Jerry &lt;3 &#8217;s &#x41;</a:t></a:r></a:p></p:txBody>");
        assert_eq!(md, "Tom & Jerry <3 \u{2019}s A\n\n");
    }

    #[test]
    fn truncated_xml_terminates() {
        // Previously: infinite loop at Eof inside the nested txBody loop.
        let mut md = String::new();
        let _ = slide_to_markdown(&format!("<p:sld {NS}><p:txBody><a:p><a:r><a:t>hi"), &mut md);
        let _ = slide_to_markdown(&format!("<p:sld {NS}><a:tbl><a:tr><a:tc>"), &mut md);
    }

    #[test]
    fn table_cells_collect_all_runs_and_keep_empty_cells() {
        let tc = |s: &str| format!("<a:tc><a:txBody><a:p>{s}</a:p></a:txBody></a:tc>");
        let run = |t: &str| {
            format!("<a:r><a:rPr><a:solidFill><a:srgbClr val=\"FF0000\"/></a:solidFill></a:rPr><a:t>{t}</a:t></a:r>")
        };
        let md = slide(&format!(
            "<a:tbl><a:tr>{}{}</a:tr><a:tr>{}{}</a:tr></a:tbl>",
            tc(&run("H1")),
            tc(&run("H2")),
            tc(""),
            tc(&format!("{}{}", run("a|"), run("b"))),
        ));
        assert_eq!(md, "| H1 | H2 |\n|---|---|\n|  | a\\|b |\n\n");
    }

    #[test]
    fn empty_table_does_not_panic() {
        assert_eq!(slide("<a:tbl></a:tbl>"), "");
    }
}
