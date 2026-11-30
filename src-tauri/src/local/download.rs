//! Resumable model download with HTTP Range, sha256 verification, and progress.

use std::path::{Path, PathBuf};
use std::time::Duration;

use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;
use tokio_util::sync::CancellationToken;

#[derive(Debug, thiserror::Error)]
pub enum DownloadError {
    #[error("Download failed: {0}")]
    Network(String),
    #[error("The server answered HTTP {0}.")]
    Http(u16),
    #[error("The downloaded file is damaged (checksum mismatch). It was deleted; try again.")]
    Corrupt,
    #[error("Not enough free disk space: {need_mb} MB needed, {free_mb} MB free.")]
    NoSpace { need_mb: u64, free_mb: u64 },
    #[error("Download cancelled.")]
    Cancelled,
    #[error("Could not write the file: {0}")]
    Io(String),
}

impl From<std::io::Error> for DownloadError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e.to_string())
    }
}

pub fn part_path(dest: &Path) -> PathBuf {
    let mut s = dest.as_os_str().to_owned();
    s.push(".part");
    PathBuf::from(s)
}

pub async fn file_sha256(path: &Path) -> Result<String, DownloadError> {
    let path = path.to_owned();
    tokio::task::spawn_blocking(move || -> Result<String, DownloadError> {
        let mut f = std::fs::File::open(&path)?;
        let mut h = Sha256::new();
        std::io::copy(&mut f, &mut h)?;
        Ok(hex::encode(h.finalize()))
    })
    .await
    .map_err(|e| DownloadError::Io(e.to_string()))?
}

pub fn http_client() -> Result<reqwest::Client, DownloadError> {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(20))
        .user_agent(concat!("VideoGen/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| DownloadError::Network(e.to_string()))
}

const CHUNK_TIMEOUT: Duration = Duration::from_secs(60);

pub async fn download(
    client: &reqwest::Client,
    url: &str,
    dest: &Path,
    sha256: &str,
    cancel: &CancellationToken,
    mut on_progress: impl FnMut(u64, Option<u64>),
) -> Result<(), DownloadError> {
    if let Some(parent) = dest.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let part = part_path(dest);
    let have = tokio::fs::metadata(&part).await.map(|m| m.len()).unwrap_or(0);

    let mut req = client.get(url);
    if have > 0 {
        req = req.header(reqwest::header::RANGE, format!("bytes={have}-"));
    }
    let mut resp = tokio::select! {
        () = cancel.cancelled() => return Err(DownloadError::Cancelled),
        r = req.send() => r.map_err(|e| DownloadError::Network(e.to_string()))?,
    };
    let status = resp.status().as_u16();
    let (mut file, mut done) = match status {
        206 => (tokio::fs::OpenOptions::new().append(true).open(&part).await?, have),
        200 => (tokio::fs::File::create(&part).await?, 0),
        416 if have > 0 => {
            return finish(&part, dest, sha256).await;
        }
        s => return Err(DownloadError::Http(s)),
    };
    let total = resp.content_length().map(|len| len + done);
    on_progress(done, total);

    loop {
        let chunk = tokio::select! {
            () = cancel.cancelled() => {
                file.flush().await?;
                return Err(DownloadError::Cancelled);
            }
            c = tokio::time::timeout(CHUNK_TIMEOUT, resp.chunk()) => match c {
                Err(_) => return Err(DownloadError::Network("no data for 60 s".into())),
                Ok(r) => r.map_err(|e| DownloadError::Network(e.to_string()))?,
            },
        };
        let Some(bytes) = chunk else { break };
        file.write_all(&bytes).await?;
        done += bytes.len() as u64;
        on_progress(done, total);
    }
    file.flush().await?;
    drop(file);
    finish(&part, dest, sha256).await
}

async fn finish(part: &Path, dest: &Path, sha256: &str) -> Result<(), DownloadError> {
    if !file_sha256(part).await?.eq_ignore_ascii_case(sha256) {
        let _ = tokio::fs::remove_file(part).await;
        return Err(DownloadError::Corrupt);
    }
    if tokio::fs::metadata(dest).await.is_ok() {
        let _ = tokio::fs::remove_file(dest).await;
    }
    tokio::fs::rename(part, dest).await?;
    Ok(())
}
