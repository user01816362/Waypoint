use std::io::Cursor;

use zip::{CompressionMethod, DateTime, ZipArchive, ZipWriter, write::SimpleFileOptions};

use super::*;

pub const SHARE_CODE_PREFIX: &str = "waypoint-profile:v1:";
pub const MAX_SHARE_CODE_BYTES: usize = 128 * 1024;
pub const MAX_SHARE_CODE_DECOMPRESSED_BYTES: usize = 512 * 1024;

const SHARE_CODE_ENTRY_NAME: &str = "profile.json";
const BASE64URL_ALPHABET: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

impl FileProfileStore {
    /// Export a profile as a deterministic, deflated, URL-safe base64 share code.
    pub fn export_share_code(&self, profile_id: &ProfileId) -> Result<String, ProfileStoreError> {
        let (mut profile, _) = self.get(profile_id)?;
        profile.schema_version = PROFILE_SCHEMA_VERSION;
        let json_bytes = serde_json::to_vec(&ProfileArchive {
            format_version: ARCHIVE_FORMAT_VERSION,
            profile,
        })?;
        if json_bytes.len() > MAX_SHARE_CODE_DECOMPRESSED_BYTES {
            return Err(ProfileStoreError::TooLarge {
                actual: json_bytes.len() as u64,
                limit: MAX_SHARE_CODE_DECOMPRESSED_BYTES as u64,
            });
        }

        let cursor = Cursor::new(Vec::new());
        let mut writer = ZipWriter::new(cursor);
        let options = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .last_modified_time(DateTime::default())
            .unix_permissions(0o644);
        writer
            .start_file(SHARE_CODE_ENTRY_NAME, options)
            .map_err(|_| ProfileStoreError::CorruptStore("could not encode share code".into()))?;
        writer.write_all(&json_bytes)?;
        let zip_bytes = writer
            .finish()
            .map_err(|_| ProfileStoreError::CorruptStore("could not finalize share code".into()))?
            .into_inner();

        let encoded = encode_base64url(&zip_bytes);
        let mut code = String::with_capacity(SHARE_CODE_PREFIX.len() + encoded.len());
        code.push_str(SHARE_CODE_PREFIX);
        code.push_str(&encoded);
        if code.len() > MAX_SHARE_CODE_BYTES {
            return Err(ProfileStoreError::TooLarge {
                actual: code.len() as u64,
                limit: MAX_SHARE_CODE_BYTES as u64,
            });
        }
        Ok(code)
    }

    /// Decode and validate a share code without mutating the store.
    pub fn preview_share_code(&self, code: &str) -> Result<ImportPreview, ProfileStoreError> {
        let json_bytes = decode_share_code_json(code)?;
        self.preview_import(&json_bytes)
    }

    /// Decode and validate a share code targeting an explicit local profile scope.
    pub fn preview_share_code_for_target(
        &self,
        code: &str,
        target: ProfileTarget,
    ) -> Result<ImportPreview, ProfileStoreError> {
        let json_bytes = decode_share_code_json(code)?;
        self.preview_import_for_target(&json_bytes, target)
    }

    /// Decode, validate, and commit a share code using an explicit conflict resolution.
    pub fn commit_share_code(
        &self,
        code: &str,
        resolution: ImportResolution,
    ) -> Result<(Profile, u64), ProfileStoreError> {
        let preview = self.preview_share_code(code)?;
        let (profile_id, revision) = self.commit_import(preview, resolution)?;
        let (profile, _) = self.get(&profile_id)?;
        Ok((profile, revision))
    }
}

fn decode_share_code_json(code: &str) -> Result<Vec<u8>, ProfileStoreError> {
    let trimmed = code.trim();
    if trimmed.len() > MAX_SHARE_CODE_BYTES {
        return Err(ProfileStoreError::TooLarge {
            actual: trimmed.len() as u64,
            limit: MAX_SHARE_CODE_BYTES as u64,
        });
    }
    let encoded = trimmed.strip_prefix(SHARE_CODE_PREFIX).ok_or_else(|| {
        ProfileStoreError::CorruptStore("share code does not have the expected prefix".into())
    })?;
    let zip_bytes = decode_base64url(encoded)?;

    let mut archive = ZipArchive::new(Cursor::new(zip_bytes))
        .map_err(|_| ProfileStoreError::CorruptStore("share code archive is invalid".into()))?;
    if archive.len() != 1 {
        return Err(ProfileStoreError::CorruptStore(
            "share code must contain exactly one profile entry".into(),
        ));
    }
    let entry = archive
        .by_index(0)
        .map_err(|_| ProfileStoreError::CorruptStore("share code entry is unreadable".into()))?;
    if entry.encrypted() || entry.is_symlink() || !entry.is_file() {
        return Err(ProfileStoreError::CorruptStore(
            "share code entry type is unsupported".into(),
        ));
    }
    {
        let name = entry.name().map_err(|_| {
            ProfileStoreError::CorruptStore("share code entry name is invalid".into())
        })?;
        let name: &str = name.as_ref();
        if name != SHARE_CODE_ENTRY_NAME {
            return Err(ProfileStoreError::CorruptStore(
                "share code entry name is invalid".into(),
            ));
        }
    }
    if entry.size() > MAX_SHARE_CODE_DECOMPRESSED_BYTES as u64 {
        return Err(ProfileStoreError::TooLarge {
            actual: entry.size(),
            limit: MAX_SHARE_CODE_DECOMPRESSED_BYTES as u64,
        });
    }

    let mut json_bytes = Vec::new();
    entry
        .take(MAX_SHARE_CODE_DECOMPRESSED_BYTES as u64 + 1)
        .read_to_end(&mut json_bytes)?;
    if json_bytes.len() > MAX_SHARE_CODE_DECOMPRESSED_BYTES {
        return Err(ProfileStoreError::TooLarge {
            actual: json_bytes.len() as u64,
            limit: MAX_SHARE_CODE_DECOMPRESSED_BYTES as u64,
        });
    }
    Ok(json_bytes)
}

pub(super) fn encode_base64url(bytes: &[u8]) -> String {
    let mut output = String::with_capacity(bytes.len().div_ceil(3) * 4);
    let mut chunks = bytes.chunks_exact(3);
    for chunk in &mut chunks {
        let a = chunk[0];
        let b = chunk[1];
        let c = chunk[2];
        output.push(char::from(BASE64URL_ALPHABET[usize::from(a >> 2)]));
        output.push(char::from(
            BASE64URL_ALPHABET[usize::from(((a & 0x03) << 4) | (b >> 4))],
        ));
        output.push(char::from(
            BASE64URL_ALPHABET[usize::from(((b & 0x0f) << 2) | (c >> 6))],
        ));
        output.push(char::from(BASE64URL_ALPHABET[usize::from(c & 0x3f)]));
    }
    match chunks.remainder() {
        [a] => {
            output.push(char::from(BASE64URL_ALPHABET[usize::from(a >> 2)]));
            output.push(char::from(BASE64URL_ALPHABET[usize::from((a & 0x03) << 4)]));
        }
        [a, b] => {
            output.push(char::from(BASE64URL_ALPHABET[usize::from(a >> 2)]));
            output.push(char::from(
                BASE64URL_ALPHABET[usize::from(((a & 0x03) << 4) | (b >> 4))],
            ));
            output.push(char::from(BASE64URL_ALPHABET[usize::from((b & 0x0f) << 2)]));
        }
        _ => {}
    }
    output
}

fn decode_base64url(input: &str) -> Result<Vec<u8>, ProfileStoreError> {
    let bytes = input.as_bytes();
    if bytes.is_empty() || bytes.len() % 4 == 1 {
        return Err(ProfileStoreError::CorruptStore(
            "share code base64 payload length is invalid".into(),
        ));
    }
    let mut output = Vec::with_capacity((bytes.len() / 4) * 3 + 2);
    let mut chunks = bytes.chunks_exact(4);
    for chunk in &mut chunks {
        let v0 = decode_sextet(chunk[0])?;
        let v1 = decode_sextet(chunk[1])?;
        let v2 = decode_sextet(chunk[2])?;
        let v3 = decode_sextet(chunk[3])?;
        output.push((v0 << 2) | (v1 >> 4));
        output.push(((v1 & 0x0f) << 4) | (v2 >> 2));
        output.push(((v2 & 0x03) << 6) | v3);
    }
    match chunks.remainder() {
        [] => {}
        [c0, c1] => {
            let v0 = decode_sextet(*c0)?;
            let v1 = decode_sextet(*c1)?;
            if v1 & 0x0f != 0 {
                return Err(ProfileStoreError::CorruptStore(
                    "share code base64 payload has non-canonical trailing bits".into(),
                ));
            }
            output.push((v0 << 2) | (v1 >> 4));
        }
        [c0, c1, c2] => {
            let v0 = decode_sextet(*c0)?;
            let v1 = decode_sextet(*c1)?;
            let v2 = decode_sextet(*c2)?;
            if v2 & 0x03 != 0 {
                return Err(ProfileStoreError::CorruptStore(
                    "share code base64 payload has non-canonical trailing bits".into(),
                ));
            }
            output.push((v0 << 2) | (v1 >> 4));
            output.push(((v1 & 0x0f) << 4) | (v2 >> 2));
        }
        _ => unreachable!(),
    }
    Ok(output)
}

fn decode_sextet(byte: u8) -> Result<u8, ProfileStoreError> {
    match byte {
        b'A'..=b'Z' => Ok(byte - b'A'),
        b'a'..=b'z' => Ok(byte - b'a' + 26),
        b'0'..=b'9' => Ok(byte - b'0' + 52),
        b'-' => Ok(62),
        b'_' => Ok(63),
        _ => Err(ProfileStoreError::CorruptStore(
            "share code contains an invalid base64 character".into(),
        )),
    }
}
