use crate::error::MarkitdownError;
use crate::model::{ConversionOptions, DocumentConverter, DocumentConverterResult};
use exif::Reader;
use std::fs;
use std::fs::File;
use std::io::{BufReader, Cursor};

pub struct ImageConverter;

impl DocumentConverter for ImageConverter {
    fn convert(
        &self,
        local_path: &str,
        args: Option<ConversionOptions>,
    ) -> Result<DocumentConverterResult, MarkitdownError> {
        if let Some(opts) = &args {
            if let Some(ext) = &opts.file_extension {
                if ext != ".jpg" {
                    return Err(MarkitdownError::InvalidFile(
                        format!("Expected .jpg file, got {}", ext)
                    ));
                }
            }
        }

        fs::metadata(local_path)?;

        let file = File::open(local_path)?;
        let exif = Reader::new().read_from_container(&mut BufReader::new(&file))
            .map_err(|e| MarkitdownError::ParseError(format!("Failed to read EXIF data: {}", e)))?;

        let mut markdown = String::new();

        for field in exif.fields() {
            markdown.push_str(&format!(
                "{}: {}\n",
                field.tag,
                field.display_value().with_unit(&exif)
            ));
        }

        if let Some(llm_description) = llm_caption(local_path, &args)? {
            markdown.push_str("\n# Description:\n");
            markdown.push_str(&llm_description);
        }


        Ok(DocumentConverterResult {
            title: None,
            text_content: markdown,
        })
    }

    fn convert_bytes(
        &self,
        bytes: &[u8],
        args: Option<ConversionOptions>,
    ) -> Result<DocumentConverterResult, MarkitdownError> {
        if let Some(opts) = &args {
            if let Some(ext) = &opts.file_extension {
                if ext != ".jpg" {
                    return Err(MarkitdownError::InvalidFile(
                        format!("Expected .jpg file, got {}", ext)
                    ));
                }
            }
        }

        let exif = Reader::new().read_from_container(&mut Cursor::new(bytes))
            .map_err(|e| MarkitdownError::ParseError(format!("Failed to read EXIF data: {}", e)))?;

        let mut markdown = String::new();

        for field in exif.fields() {
            markdown.push_str(&format!(
                "{}: {}\n",
                field.tag,
                field.display_value().with_unit(&exif)
            ));
        }

        if let Some(llm_description) = llm_caption("", &args)? {
            markdown.push_str("\n# Description:\n");
            markdown.push_str(&llm_description);
        }


        Ok(DocumentConverterResult {
            title: None,
            text_content: markdown,
        })
    }
}

/// Caption the image with an LLM when `llm_client` and `llm_model` are set.
#[cfg(feature = "llm")]
fn llm_caption(
    local_path: &str,
    args: &Option<ConversionOptions>,
) -> Result<Option<String>, MarkitdownError> {
    let Some(opts) = args else { return Ok(None) };
    let (Some(llm_client), Some(llm_model)) = (&opts.llm_client, &opts.llm_model) else {
        return Ok(None);
    };
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| MarkitdownError::Conversion(format!("Failed to create runtime: {}", e)))?;
    Ok(rt.block_on(crate::llm::get_llm_description(
        local_path, llm_client, llm_model,
    )))
}

/// Built without the `llm` feature: LLM options are ignored.
#[cfg(not(feature = "llm"))]
fn llm_caption(
    _local_path: &str,
    _args: &Option<ConversionOptions>,
) -> Result<Option<String>, MarkitdownError> {
    Ok(None)
}
