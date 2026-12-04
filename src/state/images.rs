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
        let image = DraftImage {
            generation: new_id(),
            draft_generation,
            source_path: std::path::absolute(path)?,
            digest: format!("{:x}", Sha256::digest(&bytes)),
            name: name.into(),
            mime_type: mime(&bytes)?.into(),
            size_bytes: bytes.len(),
            upload_operation: None,
            attachment_id: None,
            send_operation: None,
            needs_restore: false,
        };
        let blob = self.image_path(&image.generation)?;
        let directory = blob.parent().context("Missing private image directory")?;
        let mut temporary = tempfile::NamedTempFile::new_in(directory)?;
        temporary.write_all(&bytes)?;
        temporary.as_file().sync_all()?;
        self.update(|value| {
            let group = &mut value["draftImages"][source.key()];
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
            File::open(directory)?.sync_all()?;
            Ok(())
        })?;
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
        for (prefix, expected) in [
            (b"\x89PNG\r\n\x1a\n".as_slice(), "image/png"),
            (b"\xff\xd8\xff", "image/jpeg"),
            (b"GIF87a", "image/gif"),
            (b"GIF89a", "image/gif"),
            (b"RIFF1234WEBP", "image/webp"),
        ] {
            assert_eq!(mime(prefix).unwrap(), expected);
        }
        fs::write(&path, b"GIF89a").unwrap();
        File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_len(MAX_IMAGE as u64 + 1)
            .unwrap();
        assert!(state.stage_image(&source, 7, &path).is_err());
        File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_len(MAX_IMAGE as u64)
            .unwrap();
        let image = state.stage_image(&source, 7, &path).unwrap();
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
    fn rejected_image_only_send_needs_review_before_joining_next_draft() {
        let directory = tempfile::tempdir().unwrap();
        let state = State::open(&directory.path().join("state")).unwrap();
        let path = directory.path().join("image");
        fs::write(&path, b"GIF89a").unwrap();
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
