//! Windows probes. Type-checked against Microsoft's API metadata through
//! `windows` 0.101.0 (`cargo check --target x86_64-pc-windows-msvc`); not yet
//! built, linked or run on Windows (LAB-BUILD-1, LAB-TEL-1).
#![allow(unsafe_code)]

use crate::system::{ac_line_status, cpu_busy_percent, CpuTimes, SystemCounters, SystemSample};
use torque_capability::{Fact, FactSource, GpuInfo, GpuVendor};
use windows::Win32::Foundation::FILETIME;
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE,
};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;

fn ticks(f: FILETIME) -> u64 {
    (u64::from(f.dwHighDateTime) << 32) | u64::from(f.dwLowDateTime)
}

fn detected<T>(value: T, api: &str) -> Fact<T> {
    Fact::known(
        value,
        FactSource::Detected {
            api: api.to_owned(),
        },
    )
}

/// PCI vendor ids are public registry values; mapping is a convenience and
/// an unrecognized id is `Other`, never guessed.
fn vendor_from_pci_id(id: u32) -> GpuVendor {
    match id {
        0x1002 => GpuVendor::Amd,
        0x10DE => GpuVendor::Nvidia,
        0x8086 => GpuVendor::Intel,
        _ => GpuVendor::Other,
    }
}

/// Hardware adapters via DXGI (software adapters skipped). Integrated vs
/// discrete, driver version and ReBAR state are not available from this API
/// and stay Unknown.
pub fn enumerate_gpus() -> Result<Vec<GpuInfo>, String> {
    let api = "IDXGIFactory1::EnumAdapters1 + IDXGIAdapter1::GetDesc1";
    // SAFETY: plain COM calls; returned interfaces are reference-counted by `windows`.
    let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }.map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for i in 0u32..64 {
        let Ok(adapter) = (unsafe { factory.EnumAdapters1(i) }) else {
            break;
        };
        let desc = unsafe { adapter.GetDesc1() }.map_err(|e| e.to_string())?;
        if desc.Flags & (DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0 {
            continue;
        }
        let len = desc
            .Description
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(desc.Description.len());
        out.push(GpuInfo {
            vendor: vendor_from_pci_id(desc.VendorId),
            name: String::from_utf16_lossy(&desc.Description[..len]),
            integrated: Fact::unknown("not reported by DXGI_ADAPTER_DESC1"),
            dedicated_vram_bytes: detected(desc.DedicatedVideoMemory as u64, api),
            driver_version: Fact::unknown("driver version probe not implemented"),
            resizable_bar_enabled: Fact::unknown(
                "ReBAR probe not implemented (vendor SDK license gate)",
            ),
        });
    }
    Ok(out)
}

#[derive(Debug, Default)]
pub struct WindowsSystemCounters {
    prev: Option<CpuTimes>,
}

impl SystemCounters for WindowsSystemCounters {
    fn sample(&mut self, at_ms: u64) -> SystemSample {
        let (mut idle, mut kernel, mut user) = (
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
        );
        // SAFETY: out-pointers to stack FILETIMEs valid for the call.
        let times = unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }
            .ok()
            .map(|()| CpuTimes {
                idle: ticks(idle),
                kernel: ticks(kernel),
                user: ticks(user),
            });
        let cpu_busy_percent = match (self.prev, times) {
            (Some(p), Some(c)) => cpu_busy_percent(p, c),
            _ => None,
        };
        if times.is_some() {
            self.prev = times;
        }
        let mut mem = MEMORYSTATUSEX {
            dwLength: u32::try_from(std::mem::size_of::<MEMORYSTATUSEX>()).unwrap_or(0),
            ..Default::default()
        };
        // SAFETY: dwLength set as the documentation requires.
        let mem_ok = unsafe { GlobalMemoryStatusEx(&mut mem) }.is_ok();
        let mut power = SYSTEM_POWER_STATUS::default();
        // SAFETY: out-pointer to a stack struct.
        let power_ok = unsafe { GetSystemPowerStatus(&mut power) }.is_ok();
        SystemSample {
            at_ms,
            cpu_busy_percent,
            memory_available_bytes: mem_ok.then_some(mem.ullAvailPhys),
            memory_total_bytes: mem_ok.then_some(mem.ullTotalPhys),
            on_ac_power: if power_ok {
                ac_line_status(power.ACLineStatus)
            } else {
                None
            },
        }
    }
}
