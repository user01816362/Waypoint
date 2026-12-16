use super::*;

/// Bound central-directory metadata before constructing ZipArchive, which keeps
/// the library's in-memory entry index bounded for hostile local archives.
pub(super) fn preflight_archive(path: &Path) -> Result<(), PackageError> {
    let mut file = fs_atomic::open_regular_file_nofollow(path)?;
    preflight_archive_file(&mut file)
}

pub(super) fn preflight_archive_file(file: &mut File) -> Result<(), PackageError> {
    const EOCD_SIGNATURE: u32 = 0x0605_4b50;
    const ZIP64_LOCATOR_SIGNATURE: u32 = 0x0706_4b50;
    const ZIP64_EOCD_SIGNATURE: u32 = 0x0606_4b50;
    const CENTRAL_FILE_SIGNATURE: u32 = 0x0201_4b50;
    const CENTRAL_DIRECTORY_SIGNATURE: u32 = 0x0505_4b50;
    const EOCD_FIXED_BYTES: usize = 22;
    const ZIP64_LOCATOR_BYTES: u64 = 20;
    const ZIP64_EOCD_FIXED_BYTES: u64 = 56;
    const MAX_COMMENT_BYTES: u64 = u16::MAX as u64;

    let file_len = file.metadata()?.len();
    if file_len < EOCD_FIXED_BYTES as u64 {
        return Err(PackageError::InvalidArchive("end record is missing"));
    }
    let tail_len = file_len.min(EOCD_FIXED_BYTES as u64 + MAX_COMMENT_BYTES) as usize;
    let tail_start = file_len - tail_len as u64;
    file.seek(SeekFrom::Start(tail_start))?;
    let mut tail = vec![0; tail_len];
    file.read_exact(&mut tail)?;

    let candidates: Vec<usize> = (0..=tail.len() - EOCD_FIXED_BYTES)
        .rev()
        .filter(|offset| {
            read_u32(&tail[*offset..*offset + 4]) == Some(EOCD_SIGNATURE)
                && read_u16(&tail[*offset + 20..*offset + 22]).is_some_and(|comment| {
                    *offset + EOCD_FIXED_BYTES + usize::from(comment) == tail.len()
                })
        })
        .collect();
    if candidates.len() != 1 {
        return Err(PackageError::InvalidArchive(
            "end record is missing or ambiguous",
        ));
    }
    let eocd_offset = candidates[0];
    let eocd_absolute = tail_start + eocd_offset as u64;
    let eocd = &tail[eocd_offset..eocd_offset + EOCD_FIXED_BYTES];
    let disk_number =
        read_u16(&eocd[4..6]).ok_or(PackageError::InvalidArchive("bad end record"))?;
    let directory_disk =
        read_u16(&eocd[6..8]).ok_or(PackageError::InvalidArchive("bad end record"))?;
    let entries_on_disk =
        read_u16(&eocd[8..10]).ok_or(PackageError::InvalidArchive("bad end record"))?;
    let legacy_entry_count =
        read_u16(&eocd[10..12]).ok_or(PackageError::InvalidArchive("bad end record"))?;
    let legacy_directory_size =
        read_u32(&eocd[12..16]).ok_or(PackageError::InvalidArchive("bad end record"))?;
    let legacy_directory_offset =
        read_u32(&eocd[16..20]).ok_or(PackageError::InvalidArchive("bad end record"))?;
    if disk_number != 0 || directory_disk != 0 || entries_on_disk != legacy_entry_count {
        return Err(PackageError::InvalidArchive(
            "multi-volume archives are unsupported",
        ));
    }

    let locator_offset = eocd_absolute.checked_sub(ZIP64_LOCATOR_BYTES);
    let mut locator = [0_u8; ZIP64_LOCATOR_BYTES as usize];
    let has_zip64_locator = if let Some(offset) = locator_offset {
        file.seek(SeekFrom::Start(offset))?;
        file.read_exact(&mut locator)?;
        read_u32(&locator[..4]) == Some(ZIP64_LOCATOR_SIGNATURE)
    } else {
        false
    };

    let (entry_count, directory_size, directory_start, directory_end) = if has_zip64_locator {
        let locator_absolute = locator_offset.ok_or(PackageError::InvalidArchive(
            "ZIP64 locator position is invalid",
        ))?;
        if read_u32(&locator[4..8]) != Some(0) || read_u32(&locator[16..20]) != Some(1) {
            return Err(PackageError::InvalidArchive(
                "multi-volume ZIP64 is unsupported",
            ));
        }
        let zip64_offset =
            read_u64(&locator[8..16]).ok_or(PackageError::InvalidArchive("bad ZIP64 locator"))?;
        let mut zip64_end = [0_u8; ZIP64_EOCD_FIXED_BYTES as usize];
        file.seek(SeekFrom::Start(zip64_offset))?;
        file.read_exact(&mut zip64_end)?;
        if read_u32(&zip64_end[..4]) != Some(ZIP64_EOCD_SIGNATURE) {
            return Err(PackageError::InvalidArchive("ZIP64 end record is invalid"));
        }
        let record_size = read_u64(&zip64_end[4..12])
            .ok_or(PackageError::InvalidArchive("bad ZIP64 end record"))?;
        let record_end = zip64_offset
            .checked_add(12)
            .and_then(|start| start.checked_add(record_size))
            .ok_or(PackageError::InvalidArchive("ZIP64 record size overflows"))?;
        if record_size < 44 || record_end != locator_absolute {
            return Err(PackageError::InvalidArchive(
                "ZIP64 end record size is invalid",
            ));
        }
        let disk_number = read_u32(&zip64_end[16..20])
            .ok_or(PackageError::InvalidArchive("bad ZIP64 end record"))?;
        let directory_disk = read_u32(&zip64_end[20..24])
            .ok_or(PackageError::InvalidArchive("bad ZIP64 end record"))?;
        let entries_on_disk = read_u64(&zip64_end[24..32])
            .ok_or(PackageError::InvalidArchive("bad ZIP64 end record"))?;
        let entry_count = read_u64(&zip64_end[32..40])
            .ok_or(PackageError::InvalidArchive("bad ZIP64 end record"))?;
        let directory_size = read_u64(&zip64_end[40..48])
            .ok_or(PackageError::InvalidArchive("bad ZIP64 end record"))?;
        let directory_offset = read_u64(&zip64_end[48..56])
            .ok_or(PackageError::InvalidArchive("bad ZIP64 end record"))?;
        if disk_number != 0 || directory_disk != 0 || entries_on_disk != entry_count {
            return Err(PackageError::InvalidArchive(
                "multi-volume ZIP64 is unsupported",
            ));
        }
        if (legacy_entry_count != u16::MAX && u64::from(legacy_entry_count) != entry_count)
            || (legacy_directory_size != u32::MAX
                && u64::from(legacy_directory_size) != directory_size)
            || (legacy_directory_offset != u32::MAX
                && u64::from(legacy_directory_offset) != directory_offset)
        {
            return Err(PackageError::InvalidArchive(
                "ZIP64 and legacy end records disagree",
            ));
        }
        (entry_count, directory_size, directory_offset, zip64_offset)
    } else {
        if legacy_entry_count == u16::MAX
            || legacy_directory_size == u32::MAX
            || legacy_directory_offset == u32::MAX
        {
            return Err(PackageError::InvalidArchive("ZIP64 locator is missing"));
        }
        (
            u64::from(legacy_entry_count),
            u64::from(legacy_directory_size),
            u64::from(legacy_directory_offset),
            eocd_absolute,
        )
    };

    if entry_count == 0 {
        return Err(PackageError::InvalidArchive("archive has no entries"));
    }
    if entry_count > MAX_ARCHIVE_ENTRIES as u64 {
        return Err(PackageError::TooManyEntries);
    }
    if directory_size > MAX_CENTRAL_DIRECTORY_BYTES {
        return Err(PackageError::InvalidArchive(
            "central directory exceeds the metadata limit",
        ));
    }
    let directory_limit =
        directory_start
            .checked_add(directory_size)
            .ok_or(PackageError::InvalidArchive(
                "central directory bounds overflow",
            ))?;
    if directory_limit != directory_end || directory_limit > file_len {
        return Err(PackageError::InvalidArchive(
            "central directory bounds are invalid",
        ));
    }

    file.seek(SeekFrom::Start(directory_start))?;
    let mut offset = directory_start;
    for _ in 0..entry_count {
        if offset
            .checked_add(46)
            .is_none_or(|end| end > directory_limit)
        {
            return Err(PackageError::InvalidArchive(
                "central directory entry is truncated",
            ));
        }
        let mut header = [0_u8; 46];
        file.read_exact(&mut header)?;
        if read_u32(&header[..4]) != Some(CENTRAL_FILE_SIGNATURE)
            || read_u16(&header[34..36]).is_none_or(|disk| disk != 0)
        {
            return Err(PackageError::InvalidArchive(
                "central directory entry is invalid",
            ));
        }
        let local_header_offset = read_u32(&header[42..46]).ok_or(PackageError::InvalidArchive(
            "central directory entry is invalid",
        ))?;
        if local_header_offset != u32::MAX && u64::from(local_header_offset) >= directory_start {
            return Err(PackageError::InvalidArchive(
                "central directory entry points outside archive payload",
            ));
        }
        let name_bytes = u64::from(read_u16(&header[28..30]).unwrap_or_default());
        let extra_bytes = u64::from(read_u16(&header[30..32]).unwrap_or_default());
        let comment_bytes = u64::from(read_u16(&header[32..34]).unwrap_or_default());
        let record_bytes = 46_u64 + name_bytes + extra_bytes + comment_bytes;
        offset = offset
            .checked_add(record_bytes)
            .ok_or(PackageError::InvalidArchive(
                "central directory entry size overflows",
            ))?;
        if offset > directory_limit {
            return Err(PackageError::InvalidArchive(
                "central directory entry is truncated",
            ));
        }
        file.seek(SeekFrom::Start(offset))?;
    }
    if offset < directory_limit {
        let mut signature = [0_u8; 6];
        file.read_exact(&mut signature)?;
        let signed_data_bytes = read_u16(&signature[4..6]).ok_or(PackageError::InvalidArchive(
            "bad central directory signature",
        ))?;
        let signature_end = offset.checked_add(6 + u64::from(signed_data_bytes)).ok_or(
            PackageError::InvalidArchive("central directory signature overflows"),
        )?;
        if read_u32(&signature[..4]) != Some(CENTRAL_DIRECTORY_SIGNATURE)
            || signature_end != directory_limit
        {
            return Err(PackageError::InvalidArchive(
                "central directory contains unsupported trailing data",
            ));
        }
        offset = signature_end;
    }
    if offset != directory_limit {
        return Err(PackageError::InvalidArchive(
            "central directory length is inconsistent",
        ));
    }
    Ok(())
}

fn read_u16(bytes: &[u8]) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.try_into().ok()?))
}

fn read_u32(bytes: &[u8]) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.try_into().ok()?))
}

fn read_u64(bytes: &[u8]) -> Option<u64> {
    Some(u64::from_le_bytes(bytes.try_into().ok()?))
}

pub(super) fn inspect_open_archive<R: Read + Seek>(
    mut archive: ZipArchive<R>,
) -> Result<Vec<ArchiveEntryPreview>, PackageError> {
    if archive.is_empty() {
        return Err(PackageError::InvalidArchive("archive has no entries"));
    }
    if archive.len() > MAX_ARCHIVE_ENTRIES {
        return Err(PackageError::TooManyEntries);
    }
    if archive.has_duplicate_names() {
        return Err(PackageError::InvalidArchive(
            "archive has duplicate entry names",
        ));
    }
    if archive.has_overlapping_entries()? {
        return Err(PackageError::InvalidArchive(
            "archive has overlapping entries",
        ));
    }

    let mut entries = Vec::with_capacity(archive.len());
    let mut paths = BTreeMap::<String, bool>::new();
    let mut total_bytes = 0_u64;
    for index in 0..archive.len() {
        let entry = archive.by_index(index)?;
        if entry.encrypted() || entry.is_symlink() || (!entry.is_dir() && !entry.is_file()) {
            return Err(PackageError::UnsupportedEntry);
        }
        if let Some(mode) = entry.unix_mode() {
            let file_type = mode & 0o170000;
            if !matches!(file_type, 0 | 0o100000 | 0o040000)
                || (file_type == 0o040000 && !entry.is_dir())
                || (file_type == 0o100000 && !entry.is_file())
            {
                return Err(PackageError::UnsupportedEntry);
            }
        }
        let name = entry.name()?.clone();
        let path = validate_archive_path(&name, entry.is_dir())?;
        let folded_path = path.to_lowercase();
        if folded_path == OWNERSHIP_FILE.to_lowercase() {
            return Err(PackageError::InvalidArchive(
                "archive uses a reserved Waypoint ownership filename",
            ));
        }
        if paths.insert(folded_path.clone(), entry.is_dir()).is_some() {
            return Err(PackageError::InvalidArchive(
                "archive contains paths that collide on supported platforms",
            ));
        }
        if !entry.is_dir() {
            let size = entry.size();
            if size > MAX_FILE_BYTES {
                return Err(PackageError::UncompressedLimitExceeded);
            }
            total_bytes = total_bytes
                .checked_add(size)
                .ok_or(PackageError::UncompressedLimitExceeded)?;
            if total_bytes > MAX_TOTAL_UNCOMPRESSED_BYTES {
                return Err(PackageError::UncompressedLimitExceeded);
            }
        } else if entry.size() != 0 {
            return Err(PackageError::InvalidArchive(
                "directory entries must not contain file data",
            ));
        }
        entries.push(ArchiveEntryPreview {
            relative_path: path,
            uncompressed_bytes: entry.size(),
            is_directory: entry.is_dir(),
        });
    }

    for path in paths.keys() {
        let mut parent_path = Path::new(path.as_str()).parent();
        while let Some(ancestor_path) = parent_path {
            let ancestor_key = ancestor_path.to_string_lossy().to_lowercase();
            if paths
                .get(&ancestor_key)
                .is_some_and(|parent_is_directory| !parent_is_directory)
            {
                return Err(PackageError::InvalidArchive(
                    "a file path is also used as a directory",
                ));
            }
            parent_path = ancestor_path.parent();
        }
    }
    Ok(entries)
}

pub(super) fn validate_archive_path(
    name: &str,
    is_directory: bool,
) -> Result<String, PackageError> {
    if name.is_empty()
        || name.len() > 1024
        || name.starts_with('/')
        || name.starts_with("\\\\")
        || name.contains('\\')
        || name.contains(':')
        || name.chars().any(char::is_control)
    {
        return Err(PackageError::InvalidArchive("entry path is not portable"));
    }
    let trimmed = if is_directory {
        name.strip_suffix('/').unwrap_or(name)
    } else {
        name
    };
    let components: Vec<_> = trimmed.split('/').collect();
    if components.is_empty()
        || components.len() > 32
        || components.iter().any(|component| {
            component.is_empty()
                || *component == "."
                || *component == ".."
                || component.len() > 255
                || component.ends_with('.')
                || component.ends_with(' ')
                || component
                    .chars()
                    .any(|character| matches!(character, '<' | '>' | '"' | '|' | '?' | '*'))
                || is_windows_reserved_name(component)
        })
    {
        return Err(PackageError::InvalidArchive(
            "entry path contains an unsafe component",
        ));
    }
    let path = components.join("/");
    validate_relative_path(&path)?;
    let enclosed = Path::new(&path);
    if enclosed.is_absolute()
        || !enclosed
            .components()
            .all(|component| matches!(component, Component::Normal(_)))
    {
        return Err(PackageError::InvalidArchive(
            "entry path escapes its package",
        ));
    }
    Ok(path)
}

pub(super) fn is_windows_reserved_name(component: &str) -> bool {
    let base = component
        .split('.')
        .next()
        .unwrap_or(component)
        .to_ascii_uppercase();
    matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (base.len() == 4
            && (base.starts_with("COM") || base.starts_with("LPT"))
            && matches!(base.as_bytes()[3], b'1'..=b'9'))
}
