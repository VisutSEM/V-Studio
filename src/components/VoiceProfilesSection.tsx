import { useState, useEffect, useCallback, useRef } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import {
  api,
  onModelDownloadProgress,
  type VoicesStatus,
  type VoiceProfile,
  type ModelDownloadProgress,
} from "../api";
import { Icon } from "./icons";

interface Props {
  onDefaultChanged?: (id: string) => void;
}

export function VoiceProfilesSection({ onDefaultChanged }: Props) {
  const [status, setStatus] = useState<VoicesStatus | null>(null);
  const [downloadProgress, setDownloadProgress] = useState<ModelDownloadProgress | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [showNewModal, setShowNewModal] = useState(false);
  const [editingProfile, setEditingProfile] = useState<VoiceProfile | null>(null);
  const [playingId, setPlayingId] = useState<string | null>(null);
  const audioRef = useRef<HTMLAudioElement | null>(null);

  // New Voice Form State
  const [newMode, setNewMode] = useState<"design" | "clone">("design");
  const [newName, setNewName] = useState("");
  const [newLang, setNewLang] = useState<"km" | "en">("km");
  const [newDesc, setNewDesc] = useState("a warm, calm, engaging narrator");
  const [designSamplesCount, setDesignSamplesCount] = useState<number>(0);
  const [chosenSampleIndex, setChosenSampleIndex] = useState<number | null>(null);
  const [samplePlayingIndex, setSamplePlayingIndex] = useState<number | null>(null);
  const [importFilePath, setImportFilePath] = useState<string>("");
  const [importTranscript, setImportTranscript] = useState<string>("");
  const [importConsent, setImportConsent] = useState(false);
  const [modalMsg, setModalMsg] = useState<{ text: string; ok: boolean } | null>(null);

  const loadStatus = useCallback(async () => {
    try {
      const st = await api.voicesStatus();
      setStatus(st);
    } catch {
      // Ignored
    }
  }, []);

  useEffect(() => {
    loadStatus();
  }, [loadStatus]);

  useEffect(() => {
    const unlisten = onModelDownloadProgress((p) => {
      setDownloadProgress(p);
      if (p.is_done || p.error) {
        loadStatus();
      }
    });
    return () => {
      unlisten.then((fn) => fn()).catch(() => {});
    };
  }, [loadStatus]);

  const stopAudio = () => {
    if (audioRef.current) {
      audioRef.current.pause();
      audioRef.current = null;
    }
    setPlayingId(null);
    setSamplePlayingIndex(null);
  };

  const playDataUrl = (dataUrl: string, id: string) => {
    stopAudio();
    const a = new Audio(dataUrl);
    audioRef.current = a;
    setPlayingId(id);
    a.onended = () => {
      setPlayingId(null);
      audioRef.current = null;
    };
    a.onerror = () => {
      setPlayingId(null);
      audioRef.current = null;
    };
    a.play().catch(() => setPlayingId(null));
  };

  const handleInstallModel = async () => {
    setBusy("install");
    try {
      await api.voicesModelInstall();
    } catch (e) {
      alert(String(e));
    } finally {
      setBusy(null);
      loadStatus();
    }
  };

  const handleDeleteModel = async () => {
    if (!confirm("Are you sure you want to delete the VoxCPM2 model file (2.8 GB) to free disk space?")) return;
    setBusy("delete-model");
    try {
      await api.voicesModelDelete();
      await loadStatus();
    } catch (e) {
      alert(String(e));
    } finally {
      setBusy(null);
    }
  };

  const handleVerifyModel = async () => {
    setBusy("verify-model");
    try {
      const ok = await api.voicesModelVerify();
      alert(ok ? "VoxCPM2 model SHA-256 hash verified successfully!" : "Model verification failed or file damaged.");
    } catch (e) {
      alert(String(e));
    } finally {
      setBusy(null);
    }
  };

  const handlePlayPreview = async (p: VoiceProfile) => {
    if (playingId === p.id) {
      stopAudio();
      return;
    }
    setBusy(`preview-${p.id}`);
    try {
      const url = await api.voiceProfilePreview(p.id);
      playDataUrl(url, p.id);
    } catch (e) {
      alert(`Preview failed: ${e}`);
    } finally {
      setBusy(null);
    }
  };

  const handleSetDefault = async (p: VoiceProfile) => {
    try {
      await api.voiceProfileSetDefault(p.id);
      await loadStatus();
      onDefaultChanged?.(p.id);
    } catch (e) {
      alert(String(e));
    }
  };

  const handleDeleteProfile = async (p: VoiceProfile) => {
    if (!confirm(`Delete voice profile "${p.name}"?`)) return;
    try {
      await api.voiceProfileDelete(p.id);
      await loadStatus();
    } catch (e) {
      alert(String(e));
    }
  };

  const handleDuplicateProfile = async (p: VoiceProfile) => {
    try {
      await api.voiceProfileDuplicate(p.id);
      await loadStatus();
    } catch (e) {
      alert(String(e));
    }
  };

  const handleGenerateDesignSamples = async () => {
    if (!newDesc.trim()) {
      setModalMsg({ text: "Please enter a voice description.", ok: false });
      return;
    }
    setBusy("design-samples");
    setModalMsg(null);
    setDesignSamplesCount(0);
    setChosenSampleIndex(null);
    try {
      const count = await api.voiceDesignSamples(newLang, newDesc);
      setDesignSamplesCount(count);
      setChosenSampleIndex(0);
      setModalMsg({ text: "Generated 3 candidate samples! Listen and pick your favorite.", ok: true });
    } catch (e) {
      setModalMsg({ text: `Failed to generate samples: ${e}`, ok: false });
    } finally {
      setBusy(null);
    }
  };

  const handlePlaySample = async (idx: number) => {
    setChosenSampleIndex(idx);
    try {
      const url = await api.voiceDesignSampleAudio(idx);
      stopAudio();
      const a = new Audio(url);
      audioRef.current = a;
      setSamplePlayingIndex(idx);
      a.onended = () => setSamplePlayingIndex(null);
      a.onerror = () => setSamplePlayingIndex(null);
      a.play().catch(() => setSamplePlayingIndex(null));
    } catch (e) {
      alert(String(e));
    }
  };

  const handleBrowseAudio = async () => {
    try {
      const file = await open({
        multiple: false,
        directory: false,
        filters: [{ name: "Audio Files", extensions: ["wav", "mp3", "m4a", "flac", "ogg", "aac"] }],
      });
      if (typeof file === "string" && file) {
        setImportFilePath(file);
      }
    } catch (e) {
      alert(String(e));
    }
  };

  const handleCreateVoice = async () => {
    if (!newName.trim()) {
      setModalMsg({ text: "Please enter a voice name.", ok: false });
      return;
    }
    setBusy("create-voice");
    setModalMsg(null);
    try {
      if (newMode === "design") {
        if (chosenSampleIndex === null) {
          setModalMsg({ text: "Please generate and select a sample take.", ok: false });
          setBusy(null);
          return;
        }
        await api.voiceProfileCreateDesign(newName.trim(), newLang, newDesc.trim(), chosenSampleIndex);
      } else {
        if (!importFilePath) {
          setModalMsg({ text: "Please select an audio file.", ok: false });
          setBusy(null);
          return;
        }
        if (!importConsent) {
          setModalMsg({ text: "Please confirm the permission consent checkbox.", ok: false });
          setBusy(null);
          return;
        }
        await api.voiceProfileImport(
          importFilePath,
          newName.trim(),
          newLang,
          importTranscript.trim(),
          importConsent,
        );
      }
      await loadStatus();
      setShowNewModal(false);
      resetNewForm();
    } catch (e) {
      setModalMsg({ text: String(e), ok: false });
    } finally {
      setBusy(null);
    }
  };

  const resetNewForm = () => {
    setNewName("");
    setNewDesc("a warm, calm, engaging narrator");
    setDesignSamplesCount(0);
    setChosenSampleIndex(null);
    setImportFilePath("");
    setImportTranscript("");
    setImportConsent(false);
    setModalMsg(null);
    stopAudio();
  };

  const handleSaveEdit = async () => {
    if (!editingProfile) return;
    setBusy("edit-save");
    try {
      await api.voiceProfileUpdate(
        editingProfile.id,
        editingProfile.name,
        editingProfile.style_hint,
        editingProfile.cfg_value,
        editingProfile.inference_timesteps,
      );
      await loadStatus();
      setEditingProfile(null);
    } catch (e) {
      alert(String(e));
    } finally {
      setBusy(null);
    }
  };

  const isModelInstalled = status?.model?.installed ?? false;
  const isDownloading = status?.is_downloading || (downloadProgress && !downloadProgress.is_done && !downloadProgress.error);
  const dlPercent = downloadProgress?.percent ?? 0;
  const dlDoneMb = downloadProgress ? Math.round(downloadProgress.done_bytes / (1024 * 1024)) : 0;
  const dlTotalMb = downloadProgress ? Math.round(downloadProgress.total_bytes / (1024 * 1024)) : 2819;

  return (
    <div className="settings-card-dark">
      <div className="settings-card-left">
        <h3>Local Voices (VoxCPM 2)</h3>
        <p>
          High-fidelity local speech synthesis powered by <b>audio.cpp (Vulkan)</b>. Runs locally on NVIDIA, AMD, or Intel GPUs without requiring Python or CUDA.
        </p>
      </div>

      <div className="settings-card-right">
        {/* GPU Capability Badge */}
        <div style={{ display: "flex", flexWrap: "wrap", gap: 10 }}>
          <div className="gpu-badge-dark">
            <Icon name="cpu" size={16} />
            <span>{status?.gpu?.name || "Vulkan Graphics Device"}</span>
            <span className="vram-pill">
              {status?.gpu?.vram_mb ? `${(status.gpu.vram_mb / 1024).toFixed(1)} GB VRAM` : "Vulkan Ready"}
            </span>
          </div>
          <div className="gpu-badge-dark" style={{ borderColor: isModelInstalled ? "#10b981" : "#e05e46" }}>
            <Icon name="sparkles" size={15} />
            <span>VoxCPM2 Q8 Engine</span>
            <span
              className="vram-pill"
              style={{
                background: isModelInstalled ? "rgba(16, 185, 129, 0.2)" : "rgba(224, 94, 70, 0.2)",
                color: isModelInstalled ? "#34d399" : "#f87171",
              }}
            >
              {isModelInstalled ? "Installed" : "Model Required (2.8 GB)"}
            </span>
          </div>
        </div>

        {/* Model Download & Manage Box */}
        <div
          style={{
            background: "rgba(255, 255, 255, 0.03)",
            border: "1px solid rgba(255, 255, 255, 0.08)",
            borderRadius: 8,
            padding: 14,
            marginTop: 12,
            display: "flex",
            flexDirection: "column",
            gap: 10,
          }}
        >
          <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
            <div>
              <div style={{ fontWeight: 600, fontSize: 13.5, color: "#f8fafc" }}>
                VoxCPM 2 Model Weights (Q8 GGUF)
              </div>
              <div style={{ fontSize: 12, color: "#94a3b8", marginTop: 2 }}>
                {isModelInstalled
                  ? status?.model?.fits
                    ? "✓ Model verified on disk (2,819 MB). Ready for Vulkan GPU synthesis."
                    : "✓ Model verified on disk (2,819 MB). Running in CPU mode (Vulkan GPU requires 5.5 GB+ VRAM)."
                  : "Requires one-time download of 2,819 MB. No Python or external setup needed."}
              </div>
            </div>

            <div style={{ display: "flex", gap: 8 }}>
              {!isModelInstalled && !isDownloading && (
                <button
                  type="button"
                  className="settings-btn-dark"
                  style={{ background: "#e05e46", borderColor: "#e05e46", color: "#ffffff", fontWeight: 600 }}
                  disabled={busy !== null}
                  onClick={handleInstallModel}
                >
                  <Icon name="refresh" size={13} />
                  Download Model (2.8 GB)
                </button>
              )}
              {isModelInstalled && (
                <>
                  <button
                    type="button"
                    className="settings-btn-dark"
                    disabled={busy !== null}
                    onClick={handleVerifyModel}
                  >
                    Verify Hash
                  </button>
                  <button
                    type="button"
                    className="settings-btn-dark"
                    style={{ color: "#f87171" }}
                    disabled={busy !== null}
                    onClick={handleDeleteModel}
                  >
                    <Icon name="trash" size={13} />
                    Delete Model
                  </button>
                </>
              )}
            </div>
          </div>

          {/* Live Download Progress */}
          {isDownloading && (
            <div style={{ display: "flex", flexDirection: "column", gap: 6, marginTop: 4 }}>
              <div style={{ display: "flex", justifyContent: "space-between", fontSize: 12 }}>
                <span style={{ color: "#38bdf8", fontWeight: 500 }}>
                  Downloading VoxCPM2 GGUF ({dlDoneMb} / {dlTotalMb} MB)...
                </span>
                <span style={{ color: "#e05e46", fontWeight: 600 }}>{dlPercent}%</span>
              </div>
              <div style={{ width: "100%", height: 6, background: "rgba(255,255,255,0.1)", borderRadius: 999, overflow: "hidden" }}>
                <div
                  style={{
                    height: "100%",
                    width: `${dlPercent}%`,
                    background: "#e05e46",
                    transition: "width 0.2s ease",
                  }}
                />
              </div>
            </div>
          )}
        </div>

        {/* Voice Profiles List Section */}
        <div style={{ marginTop: 18 }}>
          <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", marginBottom: 10 }}>
            <div>
              <span style={{ fontWeight: 600, fontSize: 14, color: "#f8fafc" }}>Saved Voice Profiles</span>
              <span style={{ fontSize: 12, color: "#94a3b8", marginLeft: 8 }}>
                ({status?.profiles.length || 0} voices)
              </span>
            </div>

            <button
              type="button"
              className="settings-btn-dark"
              style={{ background: "#e05e46", borderColor: "#e05e46", color: "#ffffff" }}
              disabled={!isModelInstalled}
              onClick={() => {
                resetNewForm();
                setShowNewModal(true);
              }}
            >
              <Icon name="plus" size={13} />
              + Create New Voice
            </button>
          </div>

          {/* Profiles Grid / List */}
          {status && status.profiles.length > 0 ? (
            <div style={{ display: "grid", gap: 10 }}>
              {status.profiles.map((p) => {
                const isDefault = status.default_profile === p.id;
                const isPlaying = playingId === p.id;
                return (
                  <div
                    key={p.id}
                    style={{
                      background: "rgba(255, 255, 255, 0.02)",
                      border: isDefault ? "1px solid #e05e46" : "1px solid rgba(255, 255, 255, 0.08)",
                      borderRadius: 8,
                      padding: "10px 14px",
                      display: "flex",
                      justifyContent: "space-between",
                      alignItems: "center",
                    }}
                  >
                    <div style={{ display: "flex", alignItems: "center", gap: 12 }}>
                      <button
                        type="button"
                        className="settings-btn-dark"
                        style={{
                          width: 34,
                          height: 34,
                          padding: 0,
                          borderRadius: "50%",
                          background: isPlaying ? "#e05e46" : "rgba(255, 255, 255, 0.06)",
                          color: "#ffffff",
                          display: "flex",
                          alignItems: "center",
                          justifyContent: "center",
                        }}
                        onClick={() => handlePlayPreview(p)}
                        title="Audition Voice"
                      >
                        <Icon name={isPlaying ? "pause" : "play"} size={14} />
                      </button>

                      <div>
                        <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                          <span style={{ fontWeight: 600, fontSize: 14, color: "#f8fafc" }}>{p.name}</span>
                          <span
                            style={{
                              fontSize: 10.5,
                              padding: "2px 7px",
                              borderRadius: 4,
                              background: "rgba(255, 255, 255, 0.08)",
                              color: "#cbd5e1",
                              textTransform: "uppercase",
                              fontWeight: 600,
                            }}
                          >
                            {p.language}
                          </span>
                          <span
                            style={{
                              fontSize: 10.5,
                              padding: "2px 7px",
                              borderRadius: 4,
                              background: "rgba(224, 94, 70, 0.15)",
                              color: "#fca5a5",
                              fontWeight: 500,
                            }}
                          >
                            {p.mode === "design" ? "AI Design" : p.mode === "ultimate" ? "Ultimate Clone" : "Recording Clone"}
                          </span>
                          {isDefault && (
                            <span
                              style={{
                                fontSize: 10.5,
                                padding: "2px 7px",
                                borderRadius: 4,
                                background: "rgba(234, 179, 8, 0.15)",
                                color: "#facc15",
                                fontWeight: 600,
                              }}
                            >
                              ★ Default
                            </span>
                          )}
                        </div>
                        {p.style_hint && (
                          <div style={{ fontSize: 11.5, color: "#94a3b8", marginTop: 2 }}>
                            Style: {p.style_hint} • CFG: {p.cfg_value} • Steps: {p.inference_timesteps}
                          </div>
                        )}
                      </div>
                    </div>

                    <div style={{ display: "flex", alignItems: "center", gap: 6 }}>
                      {!isDefault && (
                        <button
                          type="button"
                          className="settings-btn-dark"
                          style={{ fontSize: 12, padding: "5px 10px" }}
                          onClick={() => handleSetDefault(p)}
                          title="Set as Default Voice"
                        >
                          <Icon name="star" size={12} />
                          Set Default
                        </button>
                      )}
                      <button
                        type="button"
                        className="settings-btn-dark"
                        style={{ padding: "6px 8px" }}
                        onClick={() => handleDuplicateProfile(p)}
                        title="Duplicate Profile"
                      >
                        <Icon name="copy" size={13} />
                      </button>
                      <button
                        type="button"
                        className="settings-btn-dark"
                        style={{ padding: "6px 8px" }}
                        onClick={() => setEditingProfile(p)}
                        title="Edit Settings"
                      >
                        <Icon name="pencil" size={13} />
                      </button>
                      <button
                        type="button"
                        className="settings-btn-dark"
                        style={{ padding: "6px 8px", color: "#f87171" }}
                        onClick={() => handleDeleteProfile(p)}
                        title="Delete Profile"
                      >
                        <Icon name="trash" size={13} />
                      </button>
                    </div>
                  </div>
                );
              })}
            </div>
          ) : (
            <div
              style={{
                border: "1px dashed rgba(255,255,255,0.1)",
                borderRadius: 8,
                padding: "24px 16px",
                textAlign: "center",
                color: "#94a3b8",
                fontSize: 13,
              }}
            >
              {isModelInstalled
                ? "No voice profiles created yet. Click '+ Create New Voice' to generate an AI voice or clone your own voice."
                : "Install the VoxCPM2 model above to unlock voice creation and cloning."}
            </div>
          )}
        </div>
      </div>

      {/* CREATE NEW VOICE MODAL */}
      {showNewModal && (
        <div
          style={{
            position: "fixed",
            inset: 0,
            background: "rgba(0, 0, 0, 0.75)",
            backdropFilter: "blur(4px)",
            display: "flex",
            alignItems: "center",
            justifyContent: "center",
            zIndex: 9999,
          }}
          onMouseDown={(e) => {
            if (e.target === e.currentTarget && busy === null) {
              setShowNewModal(false);
              stopAudio();
            }
          }}
        >
          <div
            style={{
              background: "#18131e",
              border: "1px solid rgba(255, 255, 255, 0.15)",
              borderRadius: 12,
              width: "100%",
              maxWidth: 560,
              padding: 22,
              display: "flex",
              flexDirection: "column",
              gap: 16,
              boxShadow: "0 20px 40px rgba(0,0,0,0.5)",
              color: "#f8fafc",
            }}
          >
            <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
              <div style={{ fontWeight: 600, fontSize: 16 }}>Create New Voice Profile</div>
              <button
                type="button"
                className="btn-text-dark"
                onClick={() => {
                  setShowNewModal(false);
                  stopAudio();
                }}
                style={{ cursor: "pointer", background: "none", border: "none", color: "#94a3b8" }}
              >
                <Icon name="x" size={18} />
              </button>
            </div>

            {/* Mode Selector Tabs */}
            <div style={{ display: "flex", gap: 8, borderBottom: "1px solid rgba(255,255,255,0.08)", paddingBottom: 10 }}>
              <button
                type="button"
                className={`settings-btn-dark ${newMode === "design" ? "active" : ""}`}
                style={newMode === "design" ? { borderColor: "#e05e46", color: "#fff", background: "rgba(224,94,70,0.15)" } : {}}
                onClick={() => setNewMode("design")}
              >
                <Icon name="sparkles" size={13} />
                AI Voice Design (From Description)
              </button>
              <button
                type="button"
                className={`settings-btn-dark ${newMode === "clone" ? "active" : ""}`}
                style={newMode === "clone" ? { borderColor: "#e05e46", color: "#fff", background: "rgba(224,94,70,0.15)" } : {}}
                onClick={() => setNewMode("clone")}
              >
                <Icon name="mic" size={13} />
                Voice Clone (From Recording)
              </button>
            </div>

            {/* Common Inputs */}
            <div style={{ display: "grid", gridTemplateColumns: "1fr 120px", gap: 12 }}>
              <div className="settings-field-dark">
                <label>Voice Name</label>
                <input
                  className="settings-input-dark"
                  placeholder="e.g. Master Piseth Narrator"
                  value={newName}
                  onChange={(e) => setNewName(e.target.value)}
                />
              </div>
              <div className="settings-field-dark">
                <label>Language</label>
                <select
                  className="settings-select-dark"
                  value={newLang}
                  onChange={(e) => setNewLang(e.target.value as "km" | "en")}
                >
                  <option value="km">Khmer</option>
                  <option value="en">English</option>
                </select>
              </div>
            </div>

            {/* TAB A: AI DESIGN */}
            {newMode === "design" && (
              <div style={{ display: "flex", flexDirection: "column", gap: 12 }}>
                <div className="settings-field-dark">
                  <label>Voice Description (Style & Age)</label>
                  <textarea
                    className="settings-input-dark"
                    rows={2}
                    placeholder="e.g. warm, deep male Cambodian storyteller in his forties with articulate phrasing"
                    value={newDesc}
                    onChange={(e) => setNewDesc(e.target.value)}
                    style={{ resize: "vertical" }}
                  />
                </div>

                <button
                  type="button"
                  className="settings-btn-dark"
                  style={{ alignSelf: "flex-start", background: "rgba(224,94,70,0.15)", borderColor: "#e05e46", color: "#fff" }}
                  disabled={busy !== null}
                  onClick={handleGenerateDesignSamples}
                >
                  <Icon name="sparkles" size={13} />
                  {busy === "design-samples" ? "Generating 3 Samples..." : "Generate 3 Samples"}
                </button>

                {designSamplesCount > 0 && (
                  <div style={{ display: "grid", gap: 8, marginTop: 4 }}>
                    <div style={{ fontSize: 12, color: "#94a3b8", fontWeight: 500 }}>
                      Listen to the samples and select the best one:
                    </div>
                    {[0, 1, 2].map((idx) => {
                      const isChosen = chosenSampleIndex === idx;
                      const isSamplePlaying = samplePlayingIndex === idx;
                      return (
                        <div
                          key={idx}
                          onClick={() => setChosenSampleIndex(idx)}
                          style={{
                            display: "flex",
                            alignItems: "center",
                            justifyContent: "space-between",
                            padding: "8px 12px",
                            borderRadius: 6,
                            background: isChosen ? "rgba(224,94,70,0.15)" : "rgba(255,255,255,0.03)",
                            border: isChosen ? "1px solid #e05e46" : "1px solid rgba(255,255,255,0.08)",
                            cursor: "pointer",
                          }}
                        >
                          <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
                            <input
                              type="radio"
                              name="sample_choice"
                              checked={isChosen}
                              onChange={() => setChosenSampleIndex(idx)}
                              style={{ accentColor: "#e05e46" }}
                            />
                            <span style={{ fontSize: 13, fontWeight: 500 }}>Take #{idx + 1}</span>
                          </div>

                          <button
                            type="button"
                            className="settings-btn-dark"
                            style={{ padding: "4px 10px", fontSize: 12 }}
                            onClick={(e) => {
                              e.stopPropagation();
                              handlePlaySample(idx);
                            }}
                          >
                            <Icon name={isSamplePlaying ? "pause" : "play"} size={12} />
                            {isSamplePlaying ? "Playing" : "Listen"}
                          </button>
                        </div>
                      );
                    })}
                  </div>
                )}
              </div>
            )}

            {/* TAB B: VOICE CLONE */}
            {newMode === "clone" && (
              <div style={{ display: "flex", flexDirection: "column", gap: 12 }}>
                <div className="settings-field-dark">
                  <label>Audio Recording (WAV, MP3, M4A, FLAC, 5–14 seconds)</label>
                  <div style={{ display: "flex", gap: 8 }}>
                    <input
                      className="settings-input-dark"
                      placeholder="Select audio file..."
                      value={importFilePath}
                      readOnly
                      style={{ flex: 1 }}
                    />
                    <button type="button" className="settings-btn-dark" onClick={handleBrowseAudio}>
                      Browse
                    </button>
                  </div>
                </div>

                <div className="settings-field-dark">
                  <label>Exact Transcript (Optional — unlocks "Ultimate" cloning accuracy)</label>
                  <textarea
                    className="settings-input-dark"
                    rows={2}
                    placeholder="Type the exact spoken words in the audio clip..."
                    value={importTranscript}
                    onChange={(e) => setImportTranscript(e.target.value)}
                  />
                </div>

                <label style={{ display: "flex", alignItems: "center", gap: 8, fontSize: 12.5, color: "#cbd5e1", cursor: "pointer" }}>
                  <input
                    type="checkbox"
                    checked={importConsent}
                    onChange={(e) => setImportConsent(e.target.checked)}
                    style={{ accentColor: "#e05e46", width: 16, height: 16 }}
                  />
                  I confirm that this is my voice or I have full permission to use it.
                </label>
              </div>
            )}

            {modalMsg && (
              <div
                style={{
                  padding: "8px 12px",
                  borderRadius: 6,
                  fontSize: 12.5,
                  background: modalMsg.ok ? "rgba(16,185,129,0.1)" : "rgba(239,68,68,0.1)",
                  color: modalMsg.ok ? "#34d399" : "#f87171",
                  border: modalMsg.ok ? "1px solid rgba(16,185,129,0.3)" : "1px solid rgba(239,68,68,0.3)",
                }}
              >
                {modalMsg.text}
              </div>
            )}

            <div style={{ display: "flex", justifyContent: "flex-end", gap: 8, marginTop: 10 }}>
              <button
                type="button"
                className="settings-btn-dark"
                onClick={() => {
                  setShowNewModal(false);
                  stopAudio();
                }}
              >
                Cancel
              </button>
              <button
                type="button"
                className="settings-btn-dark"
                style={{ background: "#e05e46", borderColor: "#e05e46", color: "#ffffff", fontWeight: 600 }}
                disabled={busy !== null || (newMode === "design" && chosenSampleIndex === null) || (newMode === "clone" && (!importFilePath || !importConsent))}
                onClick={handleCreateVoice}
              >
                {busy === "create-voice" ? "Creating Profile..." : "Create Voice Profile"}
              </button>
            </div>
          </div>
        </div>
      )}

      {/* EDIT VOICE MODAL */}
      {editingProfile && (
        <div
          style={{
            position: "fixed",
            inset: 0,
            background: "rgba(0, 0, 0, 0.75)",
            backdropFilter: "blur(4px)",
            display: "flex",
            alignItems: "center",
            justifyContent: "center",
            zIndex: 9999,
          }}
          onMouseDown={(e) => {
            if (e.target === e.currentTarget && busy === null) setEditingProfile(null);
          }}
        >
          <div
            style={{
              background: "#18131e",
              border: "1px solid rgba(255, 255, 255, 0.15)",
              borderRadius: 12,
              width: "100%",
              maxWidth: 480,
              padding: 22,
              display: "flex",
              flexDirection: "column",
              gap: 16,
              color: "#f8fafc",
            }}
          >
            <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
              <div style={{ fontWeight: 600, fontSize: 16 }}>Edit Voice Settings</div>
              <button
                type="button"
                className="btn-text-dark"
                onClick={() => setEditingProfile(null)}
                style={{ cursor: "pointer", background: "none", border: "none", color: "#94a3b8" }}
              >
                <Icon name="x" size={18} />
              </button>
            </div>

            <div className="settings-field-dark">
              <label>Voice Name</label>
              <input
                className="settings-input-dark"
                value={editingProfile.name}
                onChange={(e) => setEditingProfile({ ...editingProfile, name: e.target.value })}
              />
            </div>

            <div className="settings-field-dark">
              <label>Delivery / Style Hint</label>
              <input
                className="settings-input-dark"
                placeholder="e.g. lively storytelling, natural breathing pauses"
                value={editingProfile.style_hint}
                onChange={(e) => setEditingProfile({ ...editingProfile, style_hint: e.target.value })}
              />
            </div>

            <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 12 }}>
              <div className="settings-field-dark">
                <label>Guidance (CFG): {editingProfile.cfg_value}</label>
                <input
                  type="range"
                  min={1.0}
                  max={5.0}
                  step={0.1}
                  value={editingProfile.cfg_value}
                  onChange={(e) => setEditingProfile({ ...editingProfile, cfg_value: parseFloat(e.target.value) })}
                  style={{ accentColor: "#e05e46" }}
                />
              </div>

              <div className="settings-field-dark">
                <label>Flow Steps: {editingProfile.inference_timesteps}</label>
                <input
                  type="range"
                  min={4}
                  max={30}
                  step={1}
                  value={editingProfile.inference_timesteps}
                  onChange={(e) => setEditingProfile({ ...editingProfile, inference_timesteps: parseInt(e.target.value, 10) })}
                  style={{ accentColor: "#e05e46" }}
                />
              </div>
            </div>

            <div style={{ display: "flex", justifyContent: "flex-end", gap: 8, marginTop: 8 }}>
              <button type="button" className="settings-btn-dark" onClick={() => setEditingProfile(null)}>
                Cancel
              </button>
              <button
                type="button"
                className="settings-btn-dark"
                style={{ background: "#e05e46", borderColor: "#e05e46", color: "#ffffff", fontWeight: 600 }}
                disabled={busy !== null}
                onClick={handleSaveEdit}
              >
                {busy === "edit-save" ? "Saving..." : "Save Changes"}
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
