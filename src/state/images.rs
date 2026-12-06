//! Private file-backed composer images. Each staging generation owns one immutable blob.
use super::*;
use serde::Serialize;

pub(crate) const MAX_IMAGE: usize = 10 * 1024 * 1024;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DraftImage {
    pub generation: String,
    pub draft_generation: u64,
    pub source_path: PathBuf,
    pub digest: String,
    pub name: String,
    pub mime_type: String,
    pub size_bytes: usize,
    pub upload_operation: Option<String>,
    pub attachment_id: Option<String>,
    pub send_operation: Option<String>,
    #[serde(default)]
    pub needs_restore: bool,
}

impl DraftImage {
    pub fn fields(&self, thread: &str) -> Value {
        json!({"threadId":thread,"imageGeneration":self.generation,"digest":self.digest,
               "name":self.name,"mimeType":self.mime_type,"sizeBytes":self.size_bytes})
    }
    pub fn attachment(&self) -> Result<Value> {
        ensure!(
            !self.needs_restore,
            "Use Restore image or Remove image to review the previous send before sending this draft"
        );
        ensure!(
            self.upload_operation.is_none(),
            "Image upload is pending. Check Recovery if the host reply was lost."
        );
        let id = self
            .attachment_id
            .as_deref()
            .context("Upload the staged image before sending")?;
        Ok(
            json!({"type":"image","id":id,"name":self.name,"mimeType":self.mime_type,"sizeBytes":self.size_bytes}),
        )
    }
    pub fn label(&self) -> String {
        let status = if self.needs_restore {
            "Previous send · Restore image"
        } else if self.upload_operation.is_some() {
            "Upload pending"
        } else if self.attachment_id.is_some() {
            "Uploaded"
        } else {
            "Staged"
        };
        format!(
            "{} · {} KiB · {status}",
            self.name,
            self.size_bytes.div_ceil(1024)
        )
    }
}

fn mime(bytes: &[u8]) -> Result<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Ok("image/png")
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        Ok("image/jpeg")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Ok("image/gif")
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Ok("image/webp")
    } else {
        bail!("Choose a PNG, JPEG, GIF, or WebP image")
    }
}

// Check container bounds and required image blocks without decoding pixels.
fn png_structure(bytes: &[u8]) -> Option<()> {
    let (header, mut chunks) = bytes.get(8..)?.split_at_checked(25)?;
    if &header[..8] != b"\0\0\0\x0dIHDR" || header[8..12] == [0; 4] || header[12..16] == [0; 4] {
        return None;
    }
    let mut has_data = false;
    loop {
        let (header, rest) = chunks.split_at_checked(8)?;
        let size = u32::from_be_bytes(header[..4].try_into().ok()?) as usize;
        let (_, rest) = rest.split_at_checked(size)?;
        chunks = rest.get(4..)?; // CRC
        match &header[4..] {
            b"IDAT" => has_data |= size != 0,
            b"IEND" => return (has_data && size == 0 && chunks.is_empty()).then_some(()),
            _ => {}
        }
    }
}

fn jpeg_scan_end(mut bytes: &[u8]) -> Option<&[u8]> {
    let mut has_data = false;
    loop {
        let offset = bytes.iter().position(|&byte| byte == 0xff)?;
        has_data |= offset != 0;
        let marker = &bytes[offset..];
        let mut code = &marker[1..];
        while let Some(rest) = code.strip_prefix(b"\xff") {
            code = rest;
        }
        let (&kind, rest) = code.split_first()?;
        match kind {
            0x00 => has_data = true, // A stuffed 0xff data byte.
            0xd0..=0xd7 => {}        // Restart markers stay inside the scan.
            _ => return has_data.then_some(marker),
        }
        bytes = rest;
    }
}

fn jpeg_structure(bytes: &[u8]) -> Option<()> {
    let mut segments = bytes.strip_prefix(b"\xff\xd8")?;
    let mut has_frame = false;
    let mut has_scan = false;
    loop {
        let mut marker = segments.strip_prefix(b"\xff")?;
        while let Some(rest) = marker.strip_prefix(b"\xff") {
            marker = rest;
        }
        let (&kind, rest) = marker.split_first()?;
        match kind {
            0xd9 => return (has_scan && rest.is_empty()).then_some(()),
            0x00 | 0xd0..=0xd8 => return None,
            0x01 => {
                segments = rest;
                continue;
            }
            _ => {}
        }
        let size = u16::from_be_bytes(rest.get(..2)?.try_into().ok()?) as usize;
        if size < 2 {
            return None;
        }
        let (segment, next) = rest.split_at_checked(size)?;
        match kind {
            // SOF markers, excluding table segments and reserved markers.
            0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf => {
                let components = *segment.get(7)? as usize;
                if components == 0 || size != 8 + 3 * components || segment[5..7] == [0; 2] {
                    return None;
                }
                has_frame = true;
            }
            0xda => {
                let components = *segment.get(2)? as usize;
                if !has_frame || components == 0 || size != 6 + 2 * components {
                    return None;
                }
                segments = jpeg_scan_end(next)?;
                has_scan = true;
                continue;
            }
            _ => {}
        }
        segments = next;
    }
}

fn gif_color_table(bytes: &[u8], flags: u8) -> Option<&[u8]> {
    let size = if flags & 0x80 == 0 {
        0
    } else {
        3 << ((flags & 7) + 1)
    };
    bytes.get(size..)
}

fn gif_sub_blocks(mut bytes: &[u8]) -> Option<&[u8]> {
    loop {
        let (&size, rest) = bytes.split_first()?;
        if size == 0 {
            return Some(rest);
        }
        bytes = rest.get(size as usize..)?;
    }
}

fn gif_structure(bytes: &[u8]) -> Option<()> {
    let (screen, rest) = bytes.get(6..)?.split_at_checked(7)?;
    if screen[..2] == [0; 2] || screen[2..4] == [0; 2] {
        return None;
    }
    let mut blocks = gif_color_table(rest, screen[4])?;
    let mut has_image = false;
    loop {
        let (&kind, rest) = blocks.split_first()?;
        blocks = match kind {
            0x21 => gif_sub_blocks(rest.get(1..)?)?, // Extension label, then sub-blocks.
            0x2c => {
                let (descriptor, rest) = rest.split_at_checked(9)?;
                let (&code_size, data) = gif_color_table(rest, descriptor[8])?.split_first()?;
                if descriptor[4..6] == [0; 2]
                    || descriptor[6..8] == [0; 2]
                    || !(2..=8).contains(&code_size)
                    || *data.first()? == 0
                {
                    return None;
                }
                has_image = true;
                gif_sub_blocks(data)?
            }
            0x3b => return (has_image && rest.is_empty()).then_some(()),
            _ => return None,
        };
    }
}

fn webp_chunks(mut chunks: &[u8], allow_animation: bool) -> Option<()> {
    let mut has_image = false;
    while !chunks.is_empty() {
        let (header, rest) = chunks.split_at_checked(8)?;
        let size = u32::from_le_bytes(header[4..].try_into().ok()?) as usize;
        let (body, rest) = rest.split_at_checked(size)?;
        chunks = rest.get(size % 2..)?;
        match &header[..4] {
            b"VP8 " => {
                if body.len() <= 10 || body[0] & 1 != 0 || body[3..6] != [0x9d, 0x01, 0x2a] {
                    return None;
                }
                has_image = true;
            }
            b"VP8L" => {
                if body.len() <= 5 || body[0] != 0x2f || body[4] >> 5 != 0 {
                    return None;
                }
                has_image = true;
            }
            b"VP8X" if size != 10 => return None,
            b"ANMF" if allow_animation => {
                webp_chunks(body.get(16..)?, false)?;
                has_image = true;
            }
            _ => {}
        }
    }
    has_image.then_some(())
}

fn validate_structure(bytes: &[u8], mime_type: &str) -> Result<()> {
    let valid = match mime_type {
        "image/png" => png_structure(bytes),
        "image/jpeg" => jpeg_structure(bytes),
        "image/gif" => gif_structure(bytes),
        "image/webp" => {
            let size = u32::from_le_bytes(bytes[4..8].try_into()?);
            if size as usize == bytes.len() - 8 {
                webp_chunks(&bytes[12..], true)
            } else {
                None
            }
        }
        _ => None,
    };
    valid.context("Selected image is truncated or malformed")
}

fn image_bytes(path: &Path) -> Result<Vec<u8>> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)
        .context("Open the selected image file")?;
    let stat = file.metadata()?;
    ensure!(stat.is_file(), "Choose a regular image file");
    ensure!(stat.len() <= MAX_IMAGE as u64, "Image exceeds 10 MiB");
    let mut bytes = Vec::new();
    file.take(MAX_IMAGE as u64 + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= MAX_IMAGE, "Image exceeds 10 MiB");
    Ok(bytes)
}

impl State {
    fn image_path(&self, generation: &str) -> Result<PathBuf> {
        ensure!(
            uuid::Uuid::try_parse(generation).is_ok(),
            "Invalid image generation"
        );
        let directory = lock::sibling(&self.path, ".images");
        match fs::DirBuilder::new().mode(0o700).create(&directory) {
            Ok(()) => File::open(prepare_parent(&self.path)?)?.sync_all()?,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => (),
            Err(e) => return Err(e.into()),
        }
        let stat = fs::symlink_metadata(&directory)?;
        ensure!(
            stat.is_dir()
                && stat.mode() & 0o077 == 0
                && stat.uid() == fs::metadata(&self.transaction_path)?.uid(),
            "Image storage must be a private directory"
        );
        Ok(directory.join(generation))
    }

    pub(crate) fn stage_image(
        &self,
        source: &ThreadIdentity,
        draft_generation: u64,
        path: &Path,
    ) -> Result<DraftImage> {
        let name = path
            .file_name()
            .and_then(|v| v.to_str())
            .context("Choose an image filename")?;
        ensure!(
            !name.trim().is_empty()
                && name.trim() == name
                && name.encode_utf16().count() <= 255
                && !name.chars().any(char::is_control),
            "Unsupported image filename"
        );
        let bytes = image_bytes(path)?;
        let original = (name, std::path::absolute(path)?);
        self.stage_image_bytes(source, draft_generation, Some(original), &bytes)
    }

    pub(crate) fn stage_clipboard_image(
        &self,
        source: &ThreadIdentity,
        draft_generation: u64,
        bytes: &[u8],
    ) -> Result<DraftImage> {
        self.stage_image_bytes(source, draft_generation, None, bytes)
    }

    fn stage_image_bytes(
        &self,
        source: &ThreadIdentity,
        draft_generation: u64,
        original: Option<(&str, PathBuf)>,
        bytes: &[u8],
    ) -> Result<DraftImage> {
        ensure!(bytes.len() <= MAX_IMAGE, "Image exceeds 10 MiB");
        let mime_type = mime(bytes)?;
        validate_structure(bytes, mime_type)?;
        let generation = new_id();
        let blob = self.image_path(&generation)?;
        let (name, source_path) = match original {
            Some((name, path)) => (name.to_owned(), path),
            None => (
                format!("clipboard.{}", mime_type.trim_start_matches("image/")),
                std::path::absolute(&blob)?,
            ),
        };
        let image = DraftImage {
            generation,
            draft_generation,
            source_path,
            digest: format!("{:x}", Sha256::digest(bytes)),
            name,
            mime_type: mime_type.into(),
            size_bytes: bytes.len(),
            upload_operation: None,
            attachment_id: None,
            send_operation: None,
            needs_restore: false,
        };
        let directory = blob.parent().context("Missing private image directory")?;
        let mut temporary = tempfile::NamedTempFile::new_in(directory)?;
        temporary.write_all(bytes)?;
        temporary.as_file().sync_all()?;
        let source_key = source.key();
        let mut published_blob = false;
        let staged = self.update(|value| {
            let group = &mut value["draftImages"][&source_key];
            if group.is_null() {
                *group = json!({});
            }
            let rows = group.as_object_mut().context("Invalid saved images")?;
            let active = rows.values().filter(|v| v["sendOperation"].is_null());
            ensure!(
                active.clone().count() < 100
                    && active
                        .map(|v| v["sizeBytes"].as_u64().unwrap_or(0))
                        .sum::<u64>()
                        + bytes.len() as u64
                        <= 80 * 1024 * 1024,
                "This draft exceeds the native image limits"
            );
            rows.insert(image.generation.clone(), serde_json::to_value(&image)?);
            temporary.persist_noclobber(&blob)?;
            published_blob = true;
            File::open(directory)?.sync_all()?;
            Ok(())
        });
        if staged.is_err() && published_blob {
            // The state rename can succeed even when a later sync reports an error.
            let mut saved = self.saved.lock().unwrap();
            if self.refresh(&mut saved).is_ok()
                && saved.value["draftImages"][&source_key]
                    .get(&image.generation)
                    .is_none()
            {
                let _ = fs::remove_file(blob);
            }
        }
        staged?;
        Ok(image)
    }

    pub(crate) fn images(&self, source: &ThreadIdentity) -> Vec<DraftImage> {
        self.inspect(|value| {
            value["draftImages"][source.key()]
                .as_object()
                .into_iter()
                .flat_map(|group| group.values())
                .filter(|row| row["sendOperation"].is_null())
                .map(|row| serde_json::from_value(row.clone()).expect("validated draft image"))
                .collect()
        })
    }

    pub(crate) fn staged_bytes(&self, record: &Value) -> Result<Vec<u8>> {
        let bytes = image_bytes(
            &self.image_path(
                record["imageGeneration"]
                    .as_str()
                    .context("Missing image generation")?,
            )?,
        )?;
        ensure!(
            record["sizeBytes"] == bytes.len()
                && record["digest"] == format!("{:x}", Sha256::digest(&bytes))
                && record["mimeType"] == mime(&bytes)?,
            "Staged image changed; preserve and inspect the draft"
        );
        Ok(bytes)
    }

    pub(crate) fn remove_image(&self, source: &ThreadIdentity, generation: &str) -> Result<()> {
        let blob = self.image_path(generation)?;
        self.update(|value| {
            let rows = value["draftImages"][source.key()]
                .as_object_mut()
                .context("Image draft changed")?;
            let image = rows.get(generation).context("Image draft changed")?;
            ensure!(
                image["sendOperation"].is_null() && image["uploadOperation"].is_null(),
                "Resolve the pending operation before removing its image"
            );
            rows.remove(generation);
            Ok(())
        })?;
        fs::remove_file(blob).context("Image removed from draft; could not remove private copy")
    }

    pub(crate) fn restore_image(&self, source: &ThreadIdentity, generation: &str) -> Result<()> {
        self.update(|value| {
            let image = value["draftImages"][source.key()]
                .get_mut(generation)
                .context("Image draft changed")?;
            ensure!(
                image["needsRestore"] == true && image["sendOperation"].is_null(),
                "Image is not awaiting restoration"
            );
            image["needsRestore"] = json!(false);
            Ok(())
        })
    }

    pub(crate) fn accept_upload(&self, record: &Value, id: &str) -> Result<()> {
        let environment = record["environmentId"]
            .as_str()
            .context("Missing environment")?;
        let source = key(
            environment,
            record["threadId"].as_str().context("Missing thread")?,
        );
        self.update(|v| {
            let (slot, old) = pending_slot(
                v,
                environment,
                PendingLane::Ordinary,
                record["id"].as_str().context("Missing operation")?,
            )?;
            ensure!(old == record, "Upload operation changed");
            let slot = slot.to_owned();
            let image = &mut v["draftImages"][source][record["imageGeneration"]
                .as_str()
                .context("Missing image generation")?];
            ensure!(
                image["uploadOperation"] == record["id"],
                "Upload generation changed"
            );
            image["attachmentId"] = json!(id);
            image["uploadOperation"] = Value::Null;
            object_mut(v, "pending")?.remove(&slot);
            Ok(())
        })
    }

    pub(super) fn remove_sent_blob(&self, generation: &str) -> Result<()> {
        fs::remove_file(self.image_path(generation)?)
            .context("Could not remove acknowledged image copy")
    }
}

pub(super) fn validate_images(value: &Value) -> Result<()> {
    for (source, rows) in object(value, "draftImages")? {
        ensure!(
            ThreadIdentity::from_key(source).is_some(),
            "Invalid image source"
        );
        for (generation, row) in rows.as_object().context("Invalid saved image group")? {
            let image: DraftImage = serde_json::from_value(row.clone())?;
            ensure!(
                generation == &image.generation
                    && uuid::Uuid::try_parse(generation).is_ok()
                    && is_batch_digest(&image.digest)
                    && (1..=MAX_IMAGE).contains(&image.size_bytes)
                    && matches!(
                        image.mime_type.as_str(),
                        "image/png" | "image/jpeg" | "image/gif" | "image/webp"
                    ),
                "Invalid saved draft image"
            );
        }
    }
    Ok(())
}

pub(super) fn bind_images(value: &mut Value, source: &str, record: &Value) -> Result<()> {
    let Some(group) = value["draftImages"]
        .get_mut(source)
        .and_then(Value::as_object_mut)
    else {
        ensure!(
            record.get("attachments").is_none() && record["op"] != "upload-image",
            "Image draft changed"
        );
        return Ok(());
    };
    if record["op"] == "upload-image" {
        let image = group
            .get_mut(
                record["imageGeneration"]
                    .as_str()
                    .context("Missing image generation")?,
            )
            .context("Image draft changed")?;
        ensure!(
            image["digest"] == record["digest"]
                && image["uploadOperation"].is_null()
                && image["sendOperation"].is_null()
                && image["needsRestore"] != true
                && image["sizeBytes"] == record["sizeBytes"]
                && image["mimeType"] == record["mimeType"]
                && image["name"] == record["name"],
            "Image already submitted or changed"
        );
        image["uploadOperation"] = record["id"].clone();
    } else {
        let mut attachments = Vec::new();
        for row in group
            .values_mut()
            .filter(|row| row["sendOperation"].is_null())
        {
            let image: DraftImage = serde_json::from_value(row.clone())?;
            attachments.push(image.attachment()?);
            row["sendOperation"] = record["id"].clone();
        }
        ensure!(
            attachments.is_empty() && record.get("attachments").is_none()
                || record["attachments"] == json!(attachments),
            "Image draft changed before sending"
        );
    }
    Ok(())
}

pub(super) fn release_images(value: &mut Value, record: &Value) {
    let source = key(
        record["environmentId"].as_str().unwrap_or(""),
        record["threadId"].as_str().unwrap_or(""),
    );
    if let Some(rows) = value["draftImages"]
        .get_mut(source)
        .and_then(Value::as_object_mut)
    {
        for row in rows.values_mut() {
            if row["sendOperation"] == record["id"] {
                row["sendOperation"] = Value::Null;
                row["needsRestore"] = json!(true);
            }
            if row["uploadOperation"] == record["id"] {
                row["uploadOperation"] = Value::Null;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GIF: &[u8] =
        b"GIF89a\x01\0\x01\0\x80\0\0\0\0\0\xff\xff\xff,\0\0\0\0\x01\0\x01\0\0\x02\x02\x44\x01\0;";

    #[test]
    fn staging_rejects_truncated_and_malformed_images() {
        use base64::{Engine as _, engine::general_purpose::STANDARD};

        let directory = tempfile::tempdir().unwrap();
        let state = State::open(&directory.path().join("client.json")).unwrap();
        let source = ThreadIdentity::new("one", "thread");
        let path = directory.path().join("photo");
        let png = STANDARD
            .decode(concat!(
                "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR42mNg",
                "YGAAAAAEAAHI6uv5AAAAAElFTkSuQmCC",
            ))
            .unwrap();
        let jpeg = STANDARD.decode(concat!(
            "/9j/4AAQSkZJRgABAQAAAQABAAD/2wBDAAgGBgcGBQgHBwcJCQgKDBQNDAsLDBkSEw8UHRofHh0aHBwgJC4n",
            "ICIsIxwcKDcpLDAxNDQ0Hyc5PTgyPC4zNDL/2wBDAQkJCQwLDBgNDRgyIRwhMjIyMjIyMjIyMjIyMjIyMjIy",
            "MjIyMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjL/wAARCAABAAEDASIAAhEBAxEB/8QAFQABAQAAAAAA",
            "AAAAAAAAAAAAAAj/xAAUEAEAAAAAAAAAAAAAAAAAAAAA/8QAFAEBAAAAAAAAAAAAAAAAAAAAAP/EABQRAQAA",
            "AAAAAAAAAAAAAAAAAAD/2gAMAwEAAhEDEQA/AJ/AB//Z",
        )).unwrap();
        let webp = STANDARD
            .decode("UklGRhoAAABXRUJQVlA4TA4AAAAvAAAAAAcQEf0PRET/Aw==")
            .unwrap();
        for (bytes, mime_type, signature_len, invalid_offset, invalid_byte) in [
            (png.as_slice(), "image/png", 8, 11, 12),
            (&jpeg, "image/jpeg", 3, 5, 1),
            (GIF, "image/gif", 6, 6, 0),
            (&webp, "image/webp", 12, 16, 255),
        ] {
            let mut malformed = bytes.to_vec();
            malformed[invalid_offset] = invalid_byte;
            for invalid in [
                &bytes[..signature_len],
                &bytes[..bytes.len() - 1],
                &malformed,
            ] {
                fs::write(&path, invalid).unwrap();
                assert!(state.stage_image(&source, 7, &path).is_err(), "{mime_type}");
            }
            fs::write(&path, bytes).unwrap();
            let image = state
                .stage_image(&source, 7, &path)
                .unwrap_or_else(|error| panic!("{mime_type}: {error:#}"));
            assert_eq!(image.mime_type, mime_type);
            state.remove_image(&source, &image.generation).unwrap();
        }
    }

    #[test]
    fn jpeg_rejects_truncated_app1_after_scan() {
        let scan = b"\xff\xd8\xff\xc0\0\x0b\x08\0\x01\0\x01\x01\x01\x11\0\
                     \xff\xda\0\x08\x01\x01\0\0\x3f\0\xff\0\xff\xd0\x01";
        let complete = [scan.as_slice(), b"\xff\xe1\0\x04ab\xff\xd9"].concat();
        let truncated = [scan.as_slice(), b"\xff\xe1\0\x10ab\xff\xd9"].concat();
        assert!(validate_structure(&complete, "image/jpeg").is_ok());
        assert!(validate_structure(&truncated, "image/jpeg").is_err());
    }

    #[test]
    fn failed_image_state_commit_removes_private_copy() {
        let directory = tempfile::tempdir().unwrap();
        let state = State::open(&directory.path().join("client.json")).unwrap();
        let source = ThreadIdentity::new("one", "thread");
        let path = directory.path().join("photo");
        fs::write(&path, GIF).unwrap();
        state
            .update(|value| {
                value["padding"] = json!("");
                let size = serde_json::to_vec(value)?.len();
                value["padding"] = json!("x".repeat(MAX_STATE_BYTES - size - 1));
                Ok(())
            })
            .unwrap();
        let error = state.stage_image(&source, 7, &path).unwrap_err();
        assert!(error.to_string().contains("exceed 2 MiB"), "{error:#}");
        assert!(state.images(&source).is_empty());
        assert_eq!(
            fs::read_dir(lock::sibling(state.path(), ".images"))
                .unwrap()
                .count(),
            0
        );
    }

    #[test]
    fn staging_checks_file_signature_limit_and_private_copy() {
        let directory = tempfile::tempdir().unwrap();
        let state = State::open(&directory.path().join("client.json")).unwrap();
        let source = ThreadIdentity::new("one", "thread");
        let path = directory.path().join("photo");
        assert!(state.stage_image(&source, 7, &path).is_err());
        assert!(state.stage_image(&source, 7, directory.path()).is_err());
        fs::write(&path, b"text").unwrap();
        assert!(state.stage_image(&source, 7, &path).is_err());
        // A valid GIF comment uses 255-byte blocks. Fill the exact input limit.
        let mut bytes = GIF[..GIF.len() - 1].to_vec();
        bytes.extend_from_slice(b"\x21\xfe");
        while MAX_IMAGE - bytes.len() > 258 {
            bytes.push(255);
            bytes.extend_from_slice(&[0; 255]);
        }
        let remainder = MAX_IMAGE - bytes.len() - 3;
        bytes.push(u8::try_from(remainder).unwrap());
        bytes.resize(MAX_IMAGE - 2, 0);
        bytes.extend_from_slice(b"\0;");
        fs::write(&path, &bytes).unwrap();
        let image = state.stage_image(&source, 7, &path).unwrap();
        bytes.push(0);
        fs::write(&path, &bytes).unwrap();
        assert!(state.stage_image(&source, 7, &path).is_err());
        let blob = state.image_path(&image.generation).unwrap();
        assert_eq!(fs::metadata(&blob).unwrap().mode() & 0o777, 0o600);
        assert_eq!(
            fs::metadata(blob.parent().unwrap()).unwrap().mode() & 0o777,
            0o700
        );
        assert_eq!(image.size_bytes, MAX_IMAGE);
        assert_eq!(image.draft_generation, 7);
        fs::write(&blob, b"GIF89a changed").unwrap();
        assert!(state.staged_bytes(&image.fields("thread")).is_err());
        state.remove_image(&source, &image.generation).unwrap();
        assert!(!blob.exists());
    }

    #[test]
    fn staged_image_survives_source_removal_and_detects_same_size_changes() {
        let directory = tempfile::tempdir().unwrap();
        let state_path = directory.path().join("state");
        let state = State::open(&state_path).unwrap();
        let original = directory.path().join("photo.gif");
        fs::write(&original, GIF).unwrap();
        let source = ThreadIdentity::new("one", "same-thread");
        let other = ThreadIdentity::new("two", "same-thread");
        let image = state.stage_image(&source, 7, &original).unwrap();
        fs::remove_file(original).unwrap();
        drop(state);

        let state = State::open(&state_path).unwrap();
        assert!(state.images(&other).is_empty());
        assert!(state.remove_image(&other, &image.generation).is_err());
        let [staged]: [DraftImage; 1] = state.images(&source).try_into().expect("one staged image");
        assert_eq!(staged.draft_generation, 7);
        let record = staged.fields(&source.thread);
        assert_eq!(state.staged_bytes(&record).unwrap(), GIF);

        let mut changed = GIF.to_vec();
        changed[13] ^= 1; // Change a palette byte. The format and size stay valid.
        validate_structure(&changed, "image/gif").unwrap();
        let blob = state.image_path(&image.generation).unwrap();
        fs::write(&blob, changed).unwrap();
        assert!(
            state
                .staged_bytes(&record)
                .unwrap_err()
                .to_string()
                .contains("Staged image changed")
        );
        assert!(blob.exists());
        assert_eq!(state.images(&source)[0].generation, image.generation);
    }

    #[test]
    fn rejected_image_only_send_needs_review_before_joining_next_draft() {
        let directory = tempfile::tempdir().unwrap();
        let state = State::open(&directory.path().join("state")).unwrap();
        let path = directory.path().join("image");
        fs::write(&path, GIF).unwrap();
        let source = ThreadIdentity::new("env", "thread");
        let image = state.stage_image(&source, 1, &path).unwrap();
        let mut upload = image.fields("thread");
        upload["id"] = json!("upload");
        upload["op"] = json!("upload-image");
        upload["environmentId"] = json!("env");
        state
            .save_pending("env", PendingLane::Ordinary, upload.clone())
            .unwrap();
        assert!(state.remove_image(&source, &image.generation).is_err());
        state.accept_upload(&upload, "pending-1").unwrap();
        let attachment = state.images(&source)[0].attachment().unwrap();
        let send = json!({"id":"send","op":"send","environmentId":"env","threadId":"thread","message":"","attachments":[attachment]});
        state.save_send_detaching_draft("env", send).unwrap();
        assert!(state.images(&source).is_empty());
        state.set_draft("env", "thread", "next draft").unwrap();
        state
            .reject_pending("env", PendingLane::Ordinary, "send")
            .unwrap();
        assert!(state.images(&source)[0].attachment().is_err());
        state.restore_image(&source, &image.generation).unwrap();
        assert_eq!(state.images(&source)[0].attachment().unwrap(), attachment);
        assert_eq!(state.draft("env", "thread"), "next draft");
    }
}
