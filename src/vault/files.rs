//! Vault rewrites use a pinned parent, private same-directory inode and the
//! target installer's protection-metadata policy. Failure before rename leaves
//! the old file intact; no plaintext temporary is created by encrypt/rekey.
use crate::atomic::Target;
use anyhow::{bail, Context, Result};
use std::{
    io::{Read, Write},
    path::Path,
};
use zeroize::Zeroizing;
pub struct Input {
    pub bytes: Zeroizing<Vec<u8>>,
    original: Option<Target>,
}
impl Input {
    pub fn read(path: &Path) -> Result<Self> {
        let mut bytes = Zeroizing::new(Vec::new());
        let original = if path == Path::new("-") {
            std::io::stdin()
                .take(super::MAX_ENVELOPE as u64 + 1)
                .read_to_end(&mut bytes)?;
            None
        } else {
            let target = Target::open(path)?;
            target
                .original
                .as_ref()
                .context("Vault input file does not exist")?
                .take(super::MAX_ENVELOPE as u64 + 1)
                .read_to_end(&mut bytes)?;
            target.unchanged()?;
            Some(target)
        };
        if bytes.len() > super::MAX_ENVELOPE {
            bail!("Vault input exceeds 80 MiB");
        }
        Ok(Self { bytes, original })
    }
    pub fn write(&self, input: &Path, output: Option<&Path>, bytes: &[u8]) -> Result<()> {
        if let Some(original) = &self.original {
            original.unchanged()?;
        }
        let output = output.unwrap_or(input);
        if output == Path::new("-") {
            std::io::stdout().lock().write_all(bytes)?;
            return Ok(());
        }
        if output == input {
            if let Some(original) = &self.original {
                return original.write(bytes);
            }
        }
        let target = Target::open(output)?;
        target.write(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::DirBuilderExt;

    #[test]
    fn inplace_write_keeps_the_original_parent_after_an_ancestor_rename() {
        let root = tempfile::tempdir().unwrap();
        let parent = root.path().join("parent");
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&parent)
            .unwrap();
        let path = parent.join("secret");
        std::fs::write(&path, b"original").unwrap();
        let input = Input::read(&path).unwrap();
        let moved = root.path().join("moved");
        std::fs::rename(&parent, &moved).unwrap();
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&parent)
            .unwrap();
        std::fs::write(&path, b"replacement").unwrap();

        input.write(&path, None, b"rewritten").unwrap();
        assert_eq!(std::fs::read(moved.join("secret")).unwrap(), b"rewritten");
        assert_eq!(std::fs::read(path).unwrap(), b"replacement");
    }
}
