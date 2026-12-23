use crate::error::HostError;
use dot_code_core::images::{self, ImageSummary};
use serde::Serialize;
use std::fs::File;
use std::io::Read;
use std::path::Path;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageInfo {
    pub name: String,
    pub path: String,
    pub mime: String,
    pub bytes: u64,
    pub original_bytes: u64,
    pub width: u32,
    pub height: u32,
    pub resized: bool,
    pub data_url: String,
}

pub struct Attachment {
    pub data_url: String,
    pub summary: ImageSummary,
    pub info: ImageInfo,
}

pub fn prepare(path: &Path, max_bytes: usize) -> Result<Attachment, HostError> {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .unwrap_or("image")
        .to_string();
    let mut file = File::open(path).map_err(|error| {
        HostError::message(format!("could not read image {}: {error}", path.display()))
    })?;
    let metadata = file.metadata()?;
    if !metadata.is_file() {
        return Err(HostError::message(format!(
            "{} is not a regular file",
            path.display()
        )));
    }
    if metadata.len() > images::MAX_INPUT_BYTES as u64 {
        return Err(HostError::message(format!(
            "{name} is too large; limit {} MB",
            images::MAX_INPUT_BYTES / 1_000_000
        )));
    }
    let mut data = Vec::with_capacity(metadata.len() as usize);
    file.read_to_end(&mut data)?;
    if data.len() > images::MAX_INPUT_BYTES {
        return Err(HostError::message(format!(
            "{name} is too large; limit {} MB",
            images::MAX_INPUT_BYTES / 1_000_000
        )));
    }
    let prepared = images::prepare(&data, max_bytes)
        .map_err(|reason| HostError::message(format!("{name}: {reason}")))?;
    let summary = prepared.summary(&name);
    let info = ImageInfo {
        name,
        path: path.display().to_string(),
        mime: prepared.mime.to_string(),
        bytes: prepared.bytes.len() as u64,
        original_bytes: prepared.original_bytes as u64,
        width: prepared.width,
        height: prepared.height,
        resized: prepared.resized,
        data_url: prepared.data_url(),
    };
    Ok(Attachment {
        data_url: prepared.data_url(),
        summary,
        info,
    })
}
