//! Archive decoding validates every path/link and complete content before any
//! business installation. The caller supplies private scratch and installs the
//! returned entries using its own atomic transaction boundary.
use anyhow::{bail, Context, Result};
use std::{
    collections::BTreeMap,
    fs::{File, OpenOptions},
    io::{self, Read, Seek},
    os::unix::fs::OpenOptionsExt,
    path::{Component, Path, PathBuf},
};
pub const MAX_TOTAL: u64 = 8 * 1024 * 1024 * 1024;
const MAX_ENTRIES: usize = 100_000;
pub struct Entry {
    pub staged: Option<PathBuf>,
    pub mode: u32,
}

pub fn relative_path(path: &Path) -> Result<PathBuf> {
    let bytes = path.to_str().context("Archive paths must be UTF-8")?;
    if bytes.len() > 4096 || bytes.contains(['\\', ':', '\0']) {
        bail!("Unsafe or oversized archive path");
    }
    let mut output = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Normal(name) => output.push(name),
            Component::CurDir => {}
            _ => bail!("Archive path escapes destination"),
        }
    }
    Ok(output)
}
pub fn decode(mut input: File, scratch: &Path) -> Result<BTreeMap<PathBuf, Entry>> {
    let mut magic = [0u8; 4];
    let count = input.read(&mut magic)?;
    input.rewind()?;
    let mut entries = BTreeMap::new();
    let mut total = 0;
    if count >= 2 && magic[..2] == *b"PK" {
        let mut archive = zip::ZipArchive::new(input).context("Invalid ZIP archive")?;
        if archive.len() > MAX_ENTRIES {
            bail!("Too many archive entries");
        }
        for index in 0..archive.len() {
            let mut entry = archive.by_index(index).context("Cannot read ZIP entry")?;
            if entry.is_symlink()
                || entry.unix_mode().is_some_and(|mode| {
                    mode & libc::S_IFMT != 0
                        && !matches!(mode & libc::S_IFMT, libc::S_IFREG | libc::S_IFDIR)
                })
            {
                bail!("Archive links and special files are unsupported");
            }
            let path = relative_path(Path::new(entry.name()?.as_ref()))?;
            let directory = entry.is_dir();
            if directory && entry.size() != 0 {
                bail!("Archive directory contains file data");
            }
            let mode = entry
                .unix_mode()
                .unwrap_or(if directory { 0o755 } else { 0o644 })
                & 0o777;
            add(
                &mut entries,
                path,
                directory,
                mode,
                &mut entry,
                scratch,
                &mut total,
            )?;
        }
    } else {
        if count >= 2 && magic[..2] == [0x1f, 0x8b] {
            let mut source = flate2::read::MultiGzDecoder::new(input).take(MAX_TOTAL + 1);
            decode_tar(&mut source, scratch, &mut entries, &mut total, MAX_ENTRIES)?;
            // tar stops at its end marker; drain the decoder to enforce the
            // expanded size limit and validate the gzip footer and later members.
            io::copy(&mut source, &mut io::sink()).context("Invalid or truncated gzip archive")?;
            if source.limit() == 0 {
                bail!("Expanded archive exceeds 8 GiB");
            }
        } else {
            decode_tar(input, scratch, &mut entries, &mut total, MAX_ENTRIES)?;
        }
    }
    Ok(entries)
}

fn decode_tar(
    source: impl Read,
    scratch: &Path,
    entries: &mut BTreeMap<PathBuf, Entry>,
    total: &mut u64,
    max_entries: usize,
) -> Result<()> {
    let mut archive = tar::Archive::new(source);
    for (index, entry) in archive
        .entries()
        .context("Invalid tar archive")?
        .enumerate()
    {
        if index >= max_entries {
            bail!("Too many archive entries");
        }
        let mut entry = entry.context("Invalid or truncated tar entry")?;
        let kind = entry.header().entry_type();
        if !kind.is_file() && !kind.is_dir() {
            bail!("Archive links and special files are unsupported");
        }
        if kind.is_dir() && entry.size() != 0 {
            bail!("Archive directory contains file data");
        }
        let path = relative_path(&entry.path()?)?;
        let mode = entry.header().mode()? & 0o777;
        add(
            entries,
            path,
            kind.is_dir(),
            mode,
            &mut entry,
            scratch,
            total,
        )?;
    }
    Ok(())
}
fn add(
    entries: &mut BTreeMap<PathBuf, Entry>,
    path: PathBuf,
    is_dir: bool,
    mode: u32,
    input: &mut impl Read,
    scratch: &Path,
    total: &mut u64,
) -> Result<()> {
    if path.as_os_str().is_empty() {
        if is_dir {
            return Ok(());
        }
        bail!("Archive file needs a name");
    }
    if entries.len() >= MAX_ENTRIES {
        bail!("Too many archive entries");
    }
    if let Some(previous) = entries.get_mut(&path) {
        if is_dir && previous.staged.is_none() {
            previous.mode = mode;
            return Ok(());
        }
        bail!("Duplicate archive file path");
    }
    let mut parent = path.parent();
    while let Some(ancestor) = parent.filter(|path| !path.as_os_str().is_empty()) {
        if entries
            .get(ancestor)
            .is_some_and(|entry| entry.staged.is_some())
        {
            bail!("Archive file used as a parent directory");
        }
        entries.entry(ancestor.to_owned()).or_insert(Entry {
            staged: None,
            mode: 0o755,
        });
        if entries.len() >= MAX_ENTRIES {
            bail!("Too many archive entries");
        }
        parent = ancestor.parent();
    }
    if !is_dir
        && entries
            .range(path.clone()..)
            .next()
            .is_some_and(|(existing, _)| existing.starts_with(&path))
    {
        bail!("Archive file conflicts with a directory");
    }
    let staged = if is_dir {
        None
    } else {
        let file = scratch.join(format!("entry-{}", entries.len()));
        let mut output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&file)?;
        let copied = io::copy(
            &mut input.take(MAX_TOTAL.saturating_sub(*total) + 1),
            &mut output,
        )
        .context("Invalid, truncated or corrupt archive content")?;
        *total = total.checked_add(copied).context("Archive size overflow")?;
        if *total > MAX_TOTAL {
            bail!("Expanded archive exceeds 8 GiB");
        }
        Some(file)
    };
    entries.insert(path, Entry { staged, mode });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn tar_counts_duplicate_and_root_directory_entries() {
        let mut archive = tar::Builder::new(Vec::new());
        for name in [".", "same", "same"] {
            let mut header = tar::Header::new_gnu();
            header.set_entry_type(tar::EntryType::Directory);
            header.set_size(0);
            header.set_mode(0o755);
            header.set_cksum();
            archive.append_data(&mut header, name, &[][..]).unwrap();
        }
        let bytes = archive.into_inner().unwrap();
        let scratch = tempfile::tempdir().unwrap();
        let error =
            decode_tar(&bytes[..], scratch.path(), &mut BTreeMap::new(), &mut 0, 2).unwrap_err();
        assert!(error.to_string().contains("Too many archive entries"));
    }

    #[test]
    fn ordered_prefix_lookup_matches_path_component_semantics() {
        let names = [
            "a",
            "a-1",
            "a/child",
            "a/child/file",
            "ab",
            "b/a",
            "b/a/c",
            "中文/文",
        ];
        let entries = names
            .iter()
            .map(|name| {
                (
                    PathBuf::from(name),
                    Entry {
                        staged: None,
                        mode: 0o755,
                    },
                )
            })
            .collect::<BTreeMap<_, _>>();
        for candidate in ["a", "a-", "a/child", "a/child/x", "b", "b/a", "c", "中文"] {
            let path = PathBuf::from(candidate);
            let linear = entries.keys().any(|existing| existing.starts_with(&path));
            let ranged = entries
                .range(path.clone()..)
                .next()
                .is_some_and(|(existing, _)| existing.starts_with(&path));
            assert_eq!(linear, ranged, "{candidate}");
        }
    }

    #[test]
    fn gzip_stream_is_drained_and_no_decoded_tar_is_staged() {
        let mut tar = tar::Builder::new(Vec::new());
        let mut header = tar::Header::new_gnu();
        header.set_size(5);
        header.set_mode(0o644);
        header.set_cksum();
        tar.append_data(&mut header, "file", &b"hello"[..]).unwrap();
        let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        gzip.write_all(&tar.into_inner().unwrap()).unwrap();
        let bytes = gzip.finish().unwrap();
        let mut source = tempfile::tempfile().unwrap();
        source.write_all(&bytes).unwrap();
        source.rewind().unwrap();
        let scratch = tempfile::tempdir().unwrap();
        let entries = decode(source, scratch.path()).unwrap();
        assert_eq!(
            std::fs::read(entries[Path::new("file")].staged.as_ref().unwrap()).unwrap(),
            b"hello"
        );
        assert!(!scratch.path().join("decoded.tar").exists());

        let mut corrupt = bytes;
        let end = corrupt.len() - 1;
        corrupt[end] ^= 0xff;
        let mut source = tempfile::tempfile().unwrap();
        source.write_all(&corrupt).unwrap();
        source.rewind().unwrap();
        let scratch = tempfile::tempdir().unwrap();
        assert!(decode(source, scratch.path()).is_err());
    }
}
