//! Local model on disk: status, install, verify, delete.

use std::path::{Path, PathBuf};
use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

use super::download::{self, DownloadError, part_path};
use super::manifest::{FileRole, ModelFile, Package};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileInfo {
    pub name: String,
    pub role: FileRole,
    pub size_mb: u64,
    pub license: String,
    pub license_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfileStatus {
    pub id: String,
    pub label: String,
    pub min_vram_mb: u64,
    pub total_mb: u64,
    pub fits: bool,
    pub installed: bool,
    pub downloaded_mb: u64,
    pub files: Vec<FileInfo>,
}

pub fn profile_dir<P: Package + ?Sized>(models_dir: &Path, profile: &P) -> PathBuf {
    models_dir.join(profile.id())
}

pub fn file_path<P: Package + ?Sized>(models_dir: &Path, profile: &P, name: &str) -> PathBuf {
    profile_dir(models_dir, profile).join(name)
}

pub fn installed<P: Package + ?Sized>(models_dir: &Path, profile: &P) -> bool {
    profile.files().iter().all(|f| file_path(models_dir, profile, &f.name).is_file())
}

fn downloaded_bytes<P: Package + ?Sized>(models_dir: &Path, profile: &P) -> u64 {
    profile
        .files()
        .iter()
        .map(|f| {
            let p = file_path(models_dir, profile, &f.name);
            std::fs::metadata(&p)
                .or_else(|_| std::fs::metadata(part_path(&p)))
                .map(|m| m.len())
                .unwrap_or(0)
        })
        .sum()
}

pub fn status<'a, P: Package + 'a>(
    packages: impl IntoIterator<Item = &'a P>,
    models_dir: &Path,
    vram_mb: Option<u64>,
) -> Vec<ProfileStatus> {
    packages
        .into_iter()
        .map(|p| ProfileStatus {
            id: p.id().to_owned(),
            label: p.label().to_owned(),
            min_vram_mb: p.min_vram_mb(),
            total_mb: p.files().iter().map(|f| f.size_mb).sum(),
            fits: vram_mb.is_some_and(|v| v >= p.min_vram_mb()),
            installed: installed(models_dir, p),
            downloaded_mb: downloaded_bytes(models_dir, p) / (1024 * 1024),
            files: p
                .files()
                .iter()
                .map(|f: &ModelFile| FileInfo {
                    name: f.name.clone(),
                    role: f.role,
                    size_mb: f.size_mb,
                    license: f.license.clone(),
                    license_url: f.license_url.clone(),
                })
                .collect(),
        })
        .collect()
}

pub async fn install<P: Package + ?Sized>(
    client: &reqwest::Client,
    models_dir: &Path,
    profile: &P,
    cancel: &CancellationToken,
    mut on_progress: impl FnMut(u64, u64),
) -> Result<(), DownloadError> {
    let total: u64 = profile.files().iter().map(|f| f.size_mb * 1024 * 1024).sum();
    let mut finished: u64 = 0;
    for f in profile.files() {
        let dest = file_path(models_dir, profile, &f.name);
        if dest.is_file() {
            finished += std::fs::metadata(&dest).map(|m| m.len()).unwrap_or(0);
            on_progress(finished, total);
            continue;
        }
        let base = finished;
        download::download(client, &f.url, &dest, &f.sha256, cancel, |done, _| on_progress(base + done, total)).await?;
        finished += std::fs::metadata(&dest).map(|m| m.len()).unwrap_or(0);
    }
    on_progress(total.max(finished), total.max(finished));
    Ok(())
}

pub async fn verify<P: Package + ?Sized>(models_dir: &Path, profile: &P) -> Result<bool, DownloadError> {
    let mut ok = true;
    for f in profile.files() {
        let p = file_path(models_dir, profile, &f.name);
        if !p.is_file() {
            ok = false;
            continue;
        }
        if !download::file_sha256(&p).await?.eq_ignore_ascii_case(&f.sha256) {
            let _ = tokio::fs::remove_file(&p).await;
            ok = false;
        }
    }
    Ok(ok)
}

pub fn delete<P: Package + ?Sized>(models_dir: &Path, profile: &P) -> std::io::Result<()> {
    let dir = profile_dir(models_dir, profile);
    if dir.exists() {
        std::fs::remove_dir_all(dir)?;
    }
    Ok(())
}
