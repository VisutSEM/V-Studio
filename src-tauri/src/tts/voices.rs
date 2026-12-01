//! Tauri IPC commands for VoxCPM2 Local Voice Profiles & audio.cpp Vulkan engine.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::SystemTime;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

use crate::error::{err, AppError, CmdResult};
use crate::local::gpu::{self, GpuInfo};
use crate::local::install::{self, ProfileStatus};
use crate::local::tts_manifest::{self, TtsModel};
use crate::tts::profiles::{
    DEFAULT_CFG, DEFAULT_STEPS, PREVIEW_FILE, ProfileMode, ProfileStore, REFERENCE_FILE, VoiceProfile,
};
use crate::tts::voxcpm::{ResolvedVoice, ServerSpeaker, Speaker, VoxCpmTts};
use crate::tts::voxcpm_server::{self, ServerSpec, SpeakRequest, VoxError, VoxServer};
use crate::tts::wav;
use crate::tts::Language;

pub const SEED: u64 = 1_016;
pub const DESIGN_SAMPLES: usize = 3;
pub const DESIGN_DIR: &str = "_design";
pub const IMPORT_DIR: &str = "_import";
pub const MIN_REF_MS: u64 = 4_500;
pub const MAX_REF_MS: u64 = 14_000;
pub const CUT_SEARCH_MS: u64 = 3_000;
pub const REF_MARGIN_MS: u64 = 150;
pub const IMPORT_CLEANUP: &str = "volume=0.7,highpass=f=80,afftdn=nr=12:nf=-35:tn=1";

pub const DESIGN_KM: &str = "សួស្តី! ថ្ងៃនេះ ខ្ញុំនឹងនិទានរឿងដ៏គួរឱ្យចាប់អារម្មណ៍មួយ អំពីប្រវត្តិសាស្ត្រ និងវិទ្យាសាស្ត្រ ជូនអ្នកទាំងអស់គ្នា។";
pub const DESIGN_EN: &str = "Hello! Today I will tell you a fascinating story about history and science, one step at a time.";
pub const PREVIEW_KM: &str = "តើអ្នកដឹងទេថា ប្រាសាទអង្គរវត្ត ត្រូវបានសាងសង់ឡើងក្នុងរយៈពេលតិចជាងសាមសិបឆ្នាំ? នេះជាសំឡេងនិទានរបស់អ្នក។";
pub const PREVIEW_EN: &str = "Did you know that Angkor Wat was built in less than thirty years? This is your narration voice.";
pub const KM_STYLE_HINT: &str = "lively Khmer storytelling, natural phrasing pauses, clear rising and falling pitch";

static DOWNLOADING: AtomicBool = AtomicBool::new(false);

fn to_app_err(e: impl std::fmt::Display) -> AppError {
    err(e.to_string())
}

fn design_text(language: Language) -> &'static str {
    match language {
        Language::Km => DESIGN_KM,
        Language::En => DESIGN_EN,
    }
}

pub fn models_dir(app: &AppHandle) -> PathBuf {
    app.path()
        .app_local_data_dir()
        .unwrap_or_else(|_| PathBuf::from("models"))
        .join("models")
}

pub fn voices_dir(app: &AppHandle) -> PathBuf {
    app.path()
        .app_data_dir()
        .unwrap_or_else(|_| PathBuf::from("voices"))
        .join("voices")
}

pub fn audiocpp_work_dir(app: &AppHandle) -> PathBuf {
    app.path()
        .app_local_data_dir()
        .unwrap_or_else(|_| PathBuf::from("audiocpp"))
        .join("audiocpp")
}

pub fn find_audiocpp_exe(app: &AppHandle) -> PathBuf {
    // 1. Check relative to current exe
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let candidates = [
                dir.join("resources").join("audiocpp").join("audiocpp_server.exe"),
                dir.join("audiocpp").join("audiocpp_server.exe"),
            ];
            for c in candidates {
                if c.is_file() {
                    return c;
                }
            }
        }
    }
    // 2. Check workspace resources
    let ws = PathBuf::from("src-tauri/resources/audiocpp/audiocpp_server.exe");
    if ws.is_file() {
        return ws;
    }
    // 3. Fallback to niteam-studio if present during dev
    let dev = PathBuf::from("d:/niteam-studio/src-tauri/resources/audiocpp/audiocpp_server.exe");
    if dev.is_file() {
        return dev;
    }
    // Default expected path
    app.path()
        .resource_dir()
        .map(|r| r.join("resources").join("audiocpp").join("audiocpp_server.exe"))
        .unwrap_or_else(|_| PathBuf::from("audiocpp_server.exe"))
}

pub fn store(app: &AppHandle) -> ProfileStore {
    ProfileStore::new(voices_dir(app))
}

pub fn voice_model() -> CmdResult<TtsModel> {
    tts_manifest::shipped()
        .default_model()
        .cloned()
        .ok_or_else(|| err("No voice model is configured."))
}

#[derive(Debug, Serialize)]
pub struct VoicesStatus {
    pub gpu: Option<GpuInfo>,
    pub capable: bool,
    pub engine_version: String,
    pub engine_present: bool,
    pub model: Option<ProfileStatus>,
    pub is_downloading: bool,
    pub profiles: Vec<VoiceProfile>,
    pub default_profile: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ModelDownloadProgress {
    pub done_bytes: u64,
    pub total_bytes: u64,
    pub percent: u32,
    pub is_done: bool,
    pub error: Option<String>,
}

#[tauri::command]
pub async fn voices_status(app: AppHandle) -> CmdResult<VoicesStatus> {
    let s = crate::settings::load(&app);
    let m = tts_manifest::shipped();
    let gpu_info = gpu::detect();
    let vram = gpu_info.as_ref().map(|g| g.vram_mb);
    let m_dir = models_dir(&app);
    let model = install::status(&m.models, &m_dir, vram).into_iter().next();
    let exe = find_audiocpp_exe(&app);

    Ok(VoicesStatus {
        gpu: gpu_info,
        capable: model.as_ref().map(|m| m.fits).unwrap_or(false),
        engine_version: m.engine_version,
        engine_present: exe.is_file(),
        model,
        is_downloading: DOWNLOADING.load(Ordering::SeqCst),
        profiles: store(&app).list(),
        default_profile: s.voxcpm_profile,
    })
}

#[tauri::command]
pub async fn voices_model_install(app: AppHandle) -> CmdResult<()> {
    if DOWNLOADING.swap(true, Ordering::SeqCst) {
        return Err(err("A model download is already running."));
    }

    let model = voice_model()?;
    let m_dir = models_dir(&app);
    let app_clone = app.clone();

    tauri::async_runtime::spawn(async move {
        let client = match crate::local::download::http_client() {
            Ok(c) => c,
            Err(e) => {
                DOWNLOADING.store(false, Ordering::SeqCst);
                let _ = app_clone.emit(
                    "model-download-progress",
                    ModelDownloadProgress {
                        done_bytes: 0,
                        total_bytes: 0,
                        percent: 0,
                        is_done: false,
                        error: Some(e.to_string()),
                    },
                );
                return;
            }
        };

        let cancel = CancellationToken::new();
        let app_handle = app_clone.clone();

        let res = install::install(&client, &m_dir, &model, &cancel, move |done, total| {
            let pct = if total > 0 { ((done as f64 / total as f64) * 100.0) as u32 } else { 0 };
            let _ = app_handle.emit(
                "model-download-progress",
                ModelDownloadProgress {
                    done_bytes: done,
                    total_bytes: total,
                    percent: pct.min(100),
                    is_done: false,
                    error: None,
                },
            );
        })
        .await;

        DOWNLOADING.store(false, Ordering::SeqCst);

        match res {
            Ok(()) => {
                let _ = app_clone.emit(
                    "model-download-progress",
                    ModelDownloadProgress {
                        done_bytes: 0,
                        total_bytes: 0,
                        percent: 100,
                        is_done: true,
                        error: None,
                    },
                );
            }
            Err(e) => {
                let _ = app_clone.emit(
                    "model-download-progress",
                    ModelDownloadProgress {
                        done_bytes: 0,
                        total_bytes: 0,
                        percent: 0,
                        is_done: false,
                        error: Some(e.to_string()),
                    },
                );
            }
        }
    });

    Ok(())
}

#[tauri::command]
pub async fn voices_model_verify(app: AppHandle) -> CmdResult<bool> {
    let m_dir = models_dir(&app);
    let model = voice_model()?;
    install::verify(&m_dir, &model).await.map_err(to_app_err)
}

#[tauri::command]
pub async fn voices_model_delete(
    app: AppHandle,
    server: State<'_, Arc<VoxServer>>,
) -> CmdResult<()> {
    if DOWNLOADING.load(Ordering::SeqCst) {
        return Err(err("Wait until the download finishes or stop it first."));
    }
    server.stop().await;
    let m_dir = models_dir(&app);
    let model = voice_model()?;
    install::delete(&m_dir, &model).map_err(to_app_err)
}

pub async fn server_spec(
    app: &AppHandle,
    device_cache: &Arc<Mutex<Option<u32>>>,
) -> CmdResult<ServerSpec> {
    let model = voice_model()?;
    let file = model.model_file().ok_or_else(|| err("No voice model file configured."))?;
    let m_dir = models_dir(app);
    if !install::installed(&m_dir, &model) {
        return Err(err(VoxError::ModelMissing.to_string()));
    }
    let exe = find_audiocpp_exe(app);
    if !exe.is_file() {
        return Err(err(VoxError::Missing(exe.display().to_string()).to_string()));
    }
    let gpu = gpu::detect();
    let prefer_cpu = gpu
        .as_ref()
        .map(|g| g.vram_mb < model.min_vram_mb)
        .unwrap_or(true);
    let mut cached = device_cache.lock().await;
    let device = if prefer_cpu {
        0
    } else {
        match *cached {
            Some(d) => d,
            None => {
                let devices = voxcpm_server::list_devices(&exe).await;
                let d = voxcpm_server::pick_device(&devices, gpu.as_ref().map(|g| g.name.as_str()));
                if !devices.is_empty() {
                    *cached = Some(d);
                }
                d
            }
        }
    };
    Ok(ServerSpec {
        exe,
        model: install::file_path(&m_dir, &model, &file.name),
        device,
        prefer_cpu,
        work_dir: audiocpp_work_dir(app),
    })
}

pub async fn get_speaker(
    app: &AppHandle,
    server: &Arc<VoxServer>,
    device_cache: &Arc<Mutex<Option<u32>>>,
    gpu_lock: &Arc<Mutex<()>>,
) -> CmdResult<Arc<ServerSpeaker>> {
    let spec = server_spec(app, device_cache).await?;
    Ok(Arc::new(ServerSpeaker {
        server: server.clone(),
        spec,
        gpu_lock: gpu_lock.clone(),
    }))
}

pub fn resolved(dir: &Path, p: &VoiceProfile) -> ResolvedVoice {
    ResolvedVoice {
        reference: dir.join(&p.reference_wav),
        transcript: p.reference_transcript.clone(),
        style: p.style_hint.clone(),
        cfg: p.cfg_value,
        steps: p.inference_timesteps,
    }
}

pub fn fit_reference(store: &ProfileStore, dir: &Path, p: &mut VoiceProfile) -> CmdResult<()> {
    let path = dir.join(&p.reference_wav);
    let bytes = std::fs::read(&path).map_err(to_app_err)?;
    let pcm = wav::parse(&bytes).map_err(to_app_err)?;
    let ms = wav::ms(&pcm);
    if ms <= MAX_REF_MS {
        return Ok(());
    }
    if !p.reference_transcript.trim().is_empty() {
        return Err(err(format!(
            "The voice \"{}\" uses a {:.1} s recording; the local voice engine takes at most 14 seconds. Import a shorter recording in Settings → Voices.",
            p.name,
            ms as f64 / 1000.0
        )));
    }
    let short = wav::shorten_at_pause(&pcm, MAX_REF_MS, CUT_SEARCH_MS, REF_MARGIN_MS);
    std::fs::write(&path, wav::to_wav(&short)).map_err(to_app_err)?;
    if let Some(prev) = p.preview_wav.take() {
        let _ = std::fs::remove_file(dir.join(prev));
        let _ = store.save(p);
    }
    Ok(())
}

fn clean_description(d: &str) -> String {
    d.replace(['(', ')'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(300)
        .collect()
}

#[tauri::command]
pub async fn voice_design_samples(
    app: AppHandle,
    server: State<'_, Arc<VoxServer>>,
    device_cache: State<'_, Arc<Mutex<Option<u32>>>>,
    gpu_lock: State<'_, Arc<Mutex<()>>>,
    language: String,
    description: String,
) -> CmdResult<usize> {
    let desc = clean_description(&description);
    if desc.is_empty() {
        return Err(err("Describe the voice first (for example: warm, calm female narrator)."));
    }
    let lang = Language::from_str_loose(&language);
    let speaker = get_speaker(&app, &server, &device_cache, &gpu_lock).await?;
    let dir = voices_dir(&app).join(DESIGN_DIR);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(to_app_err)?;

    let base = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as u64)
        .unwrap_or(7);
    let cancel = CancellationToken::new();

    for i in 0..DESIGN_SAMPLES {
        let req = SpeakRequest {
            text: format!("({desc}){}", design_text(lang)),
            seed: base + i as u64,
            steps: DEFAULT_STEPS,
            guidance: DEFAULT_CFG,
            voice_ref: None,
            reference_text: None,
        };
        let bytes = speaker.speak(&req, &cancel).await.map_err(to_app_err)?;
        let mut pcm = wav::trim(&wav::parse(&bytes).map_err(to_app_err)?, 120);
        wav::normalize(&mut pcm, -18.0, -1.0);
        std::fs::write(dir.join(format!("{i}.wav")), wav::to_wav(&pcm)).map_err(to_app_err)?;
    }
    Ok(DESIGN_SAMPLES)
}

#[tauri::command]
pub async fn voice_design_sample_audio(app: AppHandle, index: usize) -> CmdResult<String> {
    let p = voices_dir(&app).join(DESIGN_DIR).join(format!("{index}.wav"));
    if !p.is_file() {
        return Err(err("Sample audio file not found. Generate samples again."));
    }
    let bytes = tokio::fs::read(p).await.map_err(to_app_err)?;
    use base64::Engine;
    Ok(format!("data:audio/wav;base64,{}", base64::engine::general_purpose::STANDARD.encode(&bytes)))
}

fn now_iso() -> String {
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("{now}")
}

#[tauri::command]
pub async fn voice_profile_create_design(
    app: AppHandle,
    name: String,
    language: String,
    description: String,
    index: usize,
) -> CmdResult<VoiceProfile> {
    let p_path = voices_dir(&app).join(DESIGN_DIR).join(format!("{index}.wav"));
    let reference = std::fs::read(&p_path).map_err(to_app_err)?;
    let lang = Language::from_str_loose(&language);

    let p = VoiceProfile {
        id: String::new(),
        name,
        language: lang,
        mode: ProfileMode::Design,
        description: clean_description(&description),
        reference_wav: REFERENCE_FILE.to_string(),
        reference_transcript: design_text(lang).to_string(),
        style_hint: if lang == Language::Km { KM_STYLE_HINT.to_string() } else { String::new() },
        cfg_value: DEFAULT_CFG,
        inference_timesteps: DEFAULT_STEPS,
        created_at: now_iso(),
        preview_wav: None,
        consent_at: None,
    };

    let p = store(&app).create(p, &reference).map_err(to_app_err)?;
    let _ = std::fs::remove_dir_all(voices_dir(&app).join(DESIGN_DIR));

    // Save as default if empty
    let mut s = crate::settings::load(&app);
    if s.voxcpm_profile.is_empty() {
        s.voxcpm_profile = p.id.clone();
        let _ = crate::settings::persist(&app, &s);
    }

    Ok(p)
}

#[tauri::command]
pub async fn voice_profile_import(
    app: AppHandle,
    path: String,
    name: String,
    language: String,
    transcript: String,
    consent: bool,
) -> CmdResult<VoiceProfile> {
    if !consent {
        return Err(err("Please confirm that this is your own voice or you have permission to use it."));
    }
    let src = PathBuf::from(&path);
    if !src.is_file() {
        return Err(err("Audio file not found."));
    }

    let work = voices_dir(&app).join(IMPORT_DIR);
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).map_err(to_app_err)?;
    let out = work.join("clip.wav");

    // Run FFmpeg: mono 16kHz WAV with cleanup
    let mut cmd = crate::render::cmd("ffmpeg");
    cmd.args([
        "-y",
        "-i",
        &path,
        "-t",
        "60",
        "-vn",
        "-af",
        IMPORT_CLEANUP,
        "-ac",
        "1",
        "-ar",
        "16000",
        "-c:a",
        "pcm_s16le",
    ]);
    cmd.arg(&out);

    let status = cmd.status().await.map_err(|e| err(format!("FFmpeg failed: {e}")))?;
    if !status.success() {
        let _ = std::fs::remove_dir_all(&work);
        return Err(err("FFmpeg failed to convert recording."));
    }

    let bytes = std::fs::read(&out).map_err(to_app_err)?;
    let _ = std::fs::remove_dir_all(&work);

    let pcm = wav::trim(&wav::parse(&bytes).map_err(to_app_err)?, REF_MARGIN_MS);
    let ms = wav::ms(&pcm);
    let secs = ms as f64 / 1000.0;
    if ms < MIN_REF_MS {
        return Err(err(format!("The recording has only {secs:.1} s of speech; please use 5–14 seconds of clear speech.")));
    }

    let transcript = transcript.trim().to_string();
    if ms > MAX_REF_MS && !transcript.is_empty() {
        return Err(err(format!(
            "The recording has {secs:.1} s of speech. When a transcript is provided it must be 5–14 s. Leave transcript empty to automatically use the first 14 seconds."
        )));
    }

    let pcm = wav::shorten_at_pause(&pcm, MAX_REF_MS, CUT_SEARCH_MS, REF_MARGIN_MS);
    let mode = if transcript.is_empty() { ProfileMode::Clone } else { ProfileMode::Ultimate };
    let lang = Language::from_str_loose(&language);

    let p = VoiceProfile {
        id: String::new(),
        name,
        language: lang,
        mode,
        description: String::new(),
        reference_wav: REFERENCE_FILE.to_string(),
        reference_transcript: transcript,
        style_hint: if lang == Language::Km { KM_STYLE_HINT.to_string() } else { String::new() },
        cfg_value: DEFAULT_CFG,
        inference_timesteps: DEFAULT_STEPS,
        created_at: now_iso(),
        preview_wav: None,
        consent_at: Some(now_iso()),
    };

    let p = store(&app).create(p, &wav::to_wav(&pcm)).map_err(to_app_err)?;

    let mut s = crate::settings::load(&app);
    if s.voxcpm_profile.is_empty() {
        s.voxcpm_profile = p.id.clone();
        let _ = crate::settings::persist(&app, &s);
    }

    Ok(p)
}

#[tauri::command]
pub async fn voice_profile_update(
    app: AppHandle,
    id: String,
    name: String,
    style_hint: String,
    cfg_value: f32,
    inference_timesteps: u32,
) -> CmdResult<VoiceProfile> {
    let st = store(&app);
    let mut p = st.get(&id).map_err(to_app_err)?;
    p.name = name;
    p.style_hint = style_hint;
    p.cfg_value = cfg_value;
    p.inference_timesteps = inference_timesteps;
    let mut p = p.validated().map_err(to_app_err)?;
    if let Some(prev) = p.preview_wav.take() {
        let _ = std::fs::remove_file(st.dir(&id).map_err(to_app_err)?.join(prev));
    }
    st.save(&p).map_err(to_app_err)?;
    Ok(p)
}

#[tauri::command]
pub async fn voice_profile_duplicate(app: AppHandle, id: String) -> CmdResult<VoiceProfile> {
    store(&app).duplicate(&id, &now_iso()).map_err(to_app_err)
}

#[tauri::command]
pub async fn voice_profile_delete(app: AppHandle, id: String) -> CmdResult<()> {
    store(&app).delete(&id).map_err(to_app_err)?;
    let mut s = crate::settings::load(&app);
    if s.voxcpm_profile == id {
        s.voxcpm_profile.clear();
        let _ = crate::settings::persist(&app, &s);
    }
    Ok(())
}

#[tauri::command]
pub async fn voice_profile_preview(
    app: AppHandle,
    server: State<'_, Arc<VoxServer>>,
    device_cache: State<'_, Arc<Mutex<Option<u32>>>>,
    gpu_lock: State<'_, Arc<Mutex<()>>>,
    id: String,
) -> CmdResult<String> {
    let st = store(&app);
    let mut p = st.get(&id).map_err(to_app_err)?;
    let dir = st.dir(&id).map_err(to_app_err)?;

    if let Some(prev) = &p.preview_wav {
        let path = dir.join(prev);
        if path.is_file() {
            if let Ok(bytes) = std::fs::read(&path) {
                use base64::Engine;
                return Ok(format!("data:audio/wav;base64,{}", base64::engine::general_purpose::STANDARD.encode(&bytes)));
            }
        }
    }

    fit_reference(&st, &dir, &mut p)?;
    let text = match p.language {
        Language::Km => PREVIEW_KM,
        Language::En => PREVIEW_EN,
    };

    let speaker = get_speaker(&app, &server, &device_cache, &gpu_lock).await?;
    let tts = VoxCpmTts::new(speaker, resolved(&dir, &p), p.language, SEED);
    let (pcm, _) = tts.synth(text, &CancellationToken::new()).await.map_err(to_app_err)?;
    let bytes = wav::to_wav(&pcm);

    let _ = std::fs::write(dir.join(PREVIEW_FILE), &bytes);
    p.preview_wav = Some(PREVIEW_FILE.to_string());
    let _ = st.save(&p);

    use base64::Engine;
    Ok(format!("data:audio/wav;base64,{}", base64::engine::general_purpose::STANDARD.encode(&bytes)))
}

#[tauri::command]
pub async fn voice_profile_reference_audio(app: AppHandle, id: String) -> CmdResult<String> {
    let st = store(&app);
    let p = st.get(&id).map_err(to_app_err)?;
    let dir = st.dir(&id).map_err(to_app_err)?;
    let bytes = std::fs::read(dir.join(&p.reference_wav)).map_err(to_app_err)?;
    use base64::Engine;
    Ok(format!("data:audio/wav;base64,{}", base64::engine::general_purpose::STANDARD.encode(&bytes)))
}

#[tauri::command]
pub async fn voice_profile_set_default(app: AppHandle, id: String) -> CmdResult<()> {
    store(&app).get(&id).map_err(to_app_err)?;
    let mut s = crate::settings::load(&app);
    s.voxcpm_profile = id;
    crate::settings::persist(&app, &s).map_err(to_app_err)
}
