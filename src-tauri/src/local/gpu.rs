//! GPU / VRAM detection for local VoxCPM2 execution.
//! Uses DXGI to accurately detect dedicated VRAM for NVIDIA, AMD, and Intel GPUs.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq)]
pub struct Adapter {
    pub name: String,
    pub vendor_id: u32,
    pub dedicated_bytes: u64,
    pub software: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Vendor {
    Nvidia,
    Amd,
    Intel,
    Other,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GpuInfo {
    pub name: String,
    pub vendor: Vendor,
    pub vram_mb: u64,
}

pub const MIN_LOCAL_VRAM_MB: u64 = 5500;

impl GpuInfo {
    pub fn local_capable(&self) -> bool {
        self.vram_mb >= MIN_LOCAL_VRAM_MB
    }
}

fn vendor(id: u32) -> Vendor {
    match id {
        0x10DE => Vendor::Nvidia,
        0x1002 | 0x1022 => Vendor::Amd,
        0x8086 => Vendor::Intel,
        _ => Vendor::Other,
    }
}

pub fn pick(adapters: &[Adapter]) -> Option<GpuInfo> {
    adapters
        .iter()
        .filter(|a| !a.software && a.dedicated_bytes > 0)
        .max_by_key(|a| a.dedicated_bytes)
        .map(|a| GpuInfo {
            name: a.name.trim().to_owned(),
            vendor: vendor(a.vendor_id),
            vram_mb: a.dedicated_bytes / (1024 * 1024),
        })
}

#[cfg(windows)]
pub fn enumerate() -> Vec<Adapter> {
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIFactory1};

    let mut out = Vec::new();
    let Ok(factory) = (unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }) else {
        return out;
    };
    for i in 0.. {
        let Ok(adapter) = (unsafe { factory.EnumAdapters1(i) }) else {
            break;
        };
        let Ok(desc) = (unsafe { adapter.GetDesc1() }) else {
            continue;
        };
        let len = desc.Description.iter().position(|&c| c == 0).unwrap_or(desc.Description.len());
        out.push(Adapter {
            name: String::from_utf16_lossy(&desc.Description[..len]),
            vendor_id: desc.VendorId,
            dedicated_bytes: desc.DedicatedVideoMemory as u64,
            software: desc.Flags & (DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0,
        });
    }
    out
}

#[cfg(not(windows))]
pub fn enumerate() -> Vec<Adapter> {
    Vec::new()
}

pub fn detect() -> Option<GpuInfo> {
    pick(&enumerate())
}
