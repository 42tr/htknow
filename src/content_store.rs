//! 正文、切片和 PDF 元数据共用的同目录原子写入。
use std::{io::ErrorKind, path::PathBuf};

use anyhow::Context;
use tempfile::{NamedTempFile, TempDir, TempPath};
use tokio::{fs, io::AsyncWriteExt};

/// 清理不存在的正文文件也视为成功。
pub(crate) async fn delete(path: PathBuf, kind: &str) -> anyhow::Result<()> {
    match fs::remove_file(&path).await {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e).with_context(|| format!("failed to delete {kind} file {}", path.display())),
    }
}

pub(crate) struct StagedContent {
    destination: PathBuf,
    temporary: TempPath,
}

impl StagedContent {
    pub async fn new(destination: PathBuf, bytes: &[u8]) -> anyhow::Result<Self> {
        let dir = destination.parent().context("Missing content directory")?;
        fs::create_dir_all(dir).await?;
        // 各次写入使用独立的临时文件，避免并发保存时互相截断或覆盖。
        let (file, temporary) = NamedTempFile::new_in(dir)?.into_parts();
        let mut file = fs::File::from_std(file);
        file.write_all(bytes).await?;
        file.flush().await?;
        drop(file);
        Ok(Self { destination, temporary })
    }

    pub fn publish(self) -> anyhow::Result<()> {
        self.temporary
            .persist(&self.destination)
            .with_context(|| format!("failed to publish {}", self.destination.display()))
    }

    /// 只在编辑已有文件时保留旧版本。正常情况下，硬链接不需要复制整个正文。
    pub async fn replace(self) -> anyhow::Result<PendingChange> {
        let backup = TempDir::new_in(self.destination.parent().context("Missing content directory")?)?;
        let original = backup.path().join("original");
        let existed = match fs::hard_link(&self.destination, &original).await {
            Ok(()) => true,
            Err(e) if e.kind() == ErrorKind::NotFound => false,
            Err(_) => {
                // 某些挂载卷不支持硬链接。
                fs::copy(&self.destination, &original).await?;
                true
            }
        };
        let destination = self.destination.clone();
        self.publish()?;
        Ok(PendingChange { destination, backup: Some(backup), existed })
    }
}

/// 任一文件写入或 SQL 提交失败时还原已发布的文件。
pub(crate) struct PendingChange {
    destination: PathBuf,
    backup: Option<TempDir>,
    existed: bool,
}

impl PendingChange {
    pub fn commit(mut self) {
        self.backup.take();
    }
}

impl Drop for PendingChange {
    fn drop(&mut self) {
        let Some(backup) = self.backup.take() else { return };
        let result = if self.existed {
            std::fs::rename(backup.path().join("original"), &self.destination)
        } else {
            std::fs::remove_file(&self.destination)
        };
        if let Err(e) = result {
            log::error!(
                "Failed to restore {}: {e}, backup retained at {}",
                self.destination.display(),
                backup.keep().display()
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn failed_group_restores_existing_and_removes_new_files() -> anyhow::Result<()> {
        let dir = TempDir::new()?;
        let first = dir.path().join("slices.json");
        let second = dir.path().join("new.txt");
        let invalid = dir.path().join("directory");
        fs::write(&first, b"original").await?;
        fs::create_dir(&invalid).await?;
        {
            let _a = StagedContent::new(first.clone(), b"changed").await?.replace().await?;
            let _b = StagedContent::new(second.clone(), b"added").await?.replace().await?;
            assert_eq!(fs::read(&first).await?, b"changed");
            assert!(StagedContent::new(invalid.clone(), b"invalid").await?.replace().await.is_err());
        }
        assert_eq!(fs::read(&first).await?, b"original");
        assert!(!second.exists());
        assert!(invalid.is_dir());
        StagedContent::new(first.clone(), b"committed").await?.replace().await?.commit();
        assert_eq!(fs::read(&first).await?, b"committed");
        assert_eq!(std::fs::read_dir(dir.path())?.count(), 2);
        Ok(())
    }

    #[tokio::test]
    async fn staged_writes_have_independent_contents() -> anyhow::Result<()> {
        let dir = TempDir::new()?;
        let path = dir.path().join("text.txt");
        let first = StagedContent::new(path.clone(), b"first").await?;
        let second = StagedContent::new(path.clone(), b"second").await?;
        first.publish()?;
        assert_eq!(fs::read(&path).await?, b"first");
        second.publish()?;
        assert_eq!(fs::read(&path).await?, b"second");
        Ok(())
    }
}
