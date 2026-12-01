//! Windows implementation of [`Platform`]. Uses only APIs whose behavior was
//! read on Microsoft Learn in P2 (docs/SYSTEM.md). Type-checked against the
//! Win32 metadata (`windows` 0.101.0); not yet built or run on Windows.
#![allow(unsafe_code)]

use crate::platform::{
    DisplayMode, Hive, Platform, PlatformError, ProcessEntry, RegKey, RegValue, ServiceState,
};
use windows::core::{GUID, HSTRING, PCWSTR};
use windows::Win32::Foundation::{
    CloseHandle, LocalFree, ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, HANDLE, HLOCAL,
};
use windows::Win32::Graphics::Gdi::{
    ChangeDisplaySettingsExW, EnumDisplaySettingsW, CDS_TEST, CDS_UPDATEREGISTRY, DEVMODEW,
    DISP_CHANGE_RESTART, DISP_CHANGE_SUCCESSFUL, DM_BITSPERPEL, DM_DISPLAYFREQUENCY, DM_PELSHEIGHT,
    DM_PELSWIDTH, ENUM_CURRENT_SETTINGS, ENUM_DISPLAY_SETTINGS_MODE,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Power::{PowerGetActiveScheme, PowerSetActiveScheme};
use windows::Win32::System::Registry::{
    RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE,
    REG_DWORD, REG_SZ, REG_VALUE_TYPE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
};
use windows::Win32::System::Services::{
    CloseServiceHandle, ControlService, OpenSCManagerW, OpenServiceW, QueryServiceStatusEx,
    StartServiceW, SC_HANDLE, SC_MANAGER_CONNECT, SC_STATUS_PROCESS_INFO, SERVICE_CONTROL_STOP,
    SERVICE_QUERY_STATUS, SERVICE_RUNNING, SERVICE_START, SERVICE_STATUS, SERVICE_STATUS_PROCESS,
    SERVICE_STOP,
};
use windows::Win32::System::Threading::{
    GetProcessDefaultCpuSets, OpenProcess, SetProcessDefaultCpuSets,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_LIMITED_INFORMATION,
};

#[derive(Debug, Default)]
pub struct WindowsPlatform;

fn fail(what: &str, e: impl std::fmt::Display) -> PlatformError {
    PlatformError::Failed(format!("{what}: {e}"))
}

fn root(h: Hive) -> HKEY {
    match h {
        Hive::CurrentUser => HKEY_CURRENT_USER,
        Hive::LocalMachine => HKEY_LOCAL_MACHINE,
    }
}

fn wide(s: &str) -> HSTRING {
    HSTRING::from(s)
}

fn guid_string(g: &GUID) -> String {
    format!(
        "{:08x}-{:04x}-{:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        g.data1,
        g.data2,
        g.data3,
        g.data4[0],
        g.data4[1],
        g.data4[2],
        g.data4[3],
        g.data4[4],
        g.data4[5],
        g.data4[6],
        g.data4[7]
    )
}

fn parse_guid(s: &str) -> Result<GUID, PlatformError> {
    let hex: String = s.chars().filter(|c| *c != '-').collect();
    if hex.len() != 32 {
        return Err(PlatformError::Failed(format!("bad GUID {s}")));
    }
    let v = u128::from_str_radix(&hex, 16).map_err(|e| fail("GUID", e))?;
    Ok(GUID::from_u128(v))
}

/// Closes a service handle on drop (RAII).
struct Sc(SC_HANDLE);

impl Drop for Sc {
    fn drop(&mut self) {
        // SAFETY: handle obtained from OpenSCManagerW/OpenServiceW and owned here.
        let _ = unsafe { CloseServiceHandle(self.0) };
    }
}

struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: handle owned here.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

fn open_service(name: &str, access: u32) -> Result<(Sc, Sc), PlatformError> {
    // SAFETY: plain Win32 calls with owned, NUL-terminated strings.
    let scm = Sc(
        unsafe { OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_CONNECT) }
            .map_err(|e| fail("OpenSCManagerW", e))?,
    );
    let svc =
        Sc(unsafe { OpenServiceW(scm.0, &wide(name), access) }
            .map_err(|e| fail("OpenServiceW", e))?);
    Ok((scm, svc))
}

fn devmode(device: &str, mode: ENUM_DISPLAY_SETTINGS_MODE) -> Result<DEVMODEW, PlatformError> {
    let mut dm = DEVMODEW {
        dmSize: u16::try_from(std::mem::size_of::<DEVMODEW>()).unwrap_or(0),
        ..Default::default()
    };
    // SAFETY: dmSize set as documented.
    if unsafe { EnumDisplaySettingsW(&wide(device), mode, &mut dm) }.as_bool() {
        Ok(dm)
    } else {
        Err(PlatformError::NotFound(format!(
            "display {device} mode {}",
            mode.0
        )))
    }
}

fn mode_devmode(device: &str, mode: &DisplayMode) -> Result<DEVMODEW, PlatformError> {
    let mut dm = devmode(device, ENUM_CURRENT_SETTINGS)?;
    dm.dmPelsWidth = mode.width;
    dm.dmPelsHeight = mode.height;
    dm.dmDisplayFrequency = mode.refresh_hz;
    dm.dmBitsPerPel = mode.bits_per_pixel;
    dm.dmFields = DM_PELSWIDTH | DM_PELSHEIGHT | DM_DISPLAYFREQUENCY | DM_BITSPERPEL;
    Ok(dm)
}

fn to_mode(dm: &DEVMODEW) -> DisplayMode {
    DisplayMode {
        width: dm.dmPelsWidth,
        height: dm.dmPelsHeight,
        refresh_hz: dm.dmDisplayFrequency,
        bits_per_pixel: dm.dmBitsPerPel,
    }
}

impl Platform for WindowsPlatform {
    fn registry_get(&self, key: &RegKey) -> Result<Option<RegValue>, PlatformError> {
        let (sub, name) = (wide(&key.path), wide(&key.value_name));
        let mut ty = REG_VALUE_TYPE::default();
        let mut buf = vec![0u8; 4096];
        let mut len = u32::try_from(buf.len()).unwrap_or(0);
        // SAFETY: buffer and length describe a valid writable region.
        let rc = unsafe {
            RegGetValueW(
                root(key.hive),
                &sub,
                &name,
                RRF_RT_REG_DWORD | RRF_RT_REG_SZ,
                Some(&mut ty),
                Some(buf.as_mut_ptr().cast()),
                Some(&mut len),
            )
        };
        if rc == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        if rc != ERROR_SUCCESS {
            return Err(fail("RegGetValueW", rc.0));
        }
        buf.truncate(len as usize);
        if ty == REG_DWORD && buf.len() == 4 {
            Ok(Some(RegValue::Dword(u32::from_le_bytes([
                buf[0], buf[1], buf[2], buf[3],
            ]))))
        } else if ty == REG_SZ {
            let w: Vec<u16> = buf
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .take_while(|c| *c != 0)
                .collect();
            Ok(Some(RegValue::String(String::from_utf16_lossy(&w))))
        } else {
            Err(PlatformError::Failed(format!(
                "unexpected registry type {}",
                ty.0
            )))
        }
    }

    fn registry_set(
        &mut self,
        key: &RegKey,
        value: Option<&RegValue>,
    ) -> Result<(), PlatformError> {
        let (sub, name) = (wide(&key.path), wide(&key.value_name));
        // SAFETY: data pointers reference live local buffers of the stated length.
        let rc = unsafe {
            match value {
                None => {
                    let rc = RegDeleteKeyValueW(root(key.hive), &sub, &name);
                    if rc == ERROR_FILE_NOT_FOUND {
                        ERROR_SUCCESS
                    } else {
                        rc
                    }
                }
                Some(RegValue::Dword(d)) => {
                    let b = d.to_le_bytes();
                    RegSetKeyValueW(
                        root(key.hive),
                        &sub,
                        &name,
                        REG_DWORD.0,
                        Some(b.as_ptr().cast()),
                        4,
                    )
                }
                Some(RegValue::String(s)) => {
                    let w: Vec<u16> = s.encode_utf16().chain(std::iter::once(0)).collect();
                    let bytes = u32::try_from(w.len() * 2).map_err(|e| fail("length", e))?;
                    RegSetKeyValueW(
                        root(key.hive),
                        &sub,
                        &name,
                        REG_SZ.0,
                        Some(w.as_ptr().cast()),
                        bytes,
                    )
                }
            }
        };
        if rc == ERROR_SUCCESS {
            Ok(())
        } else {
            Err(fail("registry write", rc.0))
        }
    }

    fn power_active_scheme(&self) -> Result<String, PlatformError> {
        let mut p: *mut GUID = std::ptr::null_mut();
        // SAFETY: on success the OS allocates the GUID; freed with LocalFree as documented.
        let rc = unsafe { PowerGetActiveScheme(None, &mut p) };
        if rc != ERROR_SUCCESS || p.is_null() {
            return Err(fail("PowerGetActiveScheme", rc.0));
        }
        let g = unsafe { *p };
        let _ = unsafe { LocalFree(Some(HLOCAL(p.cast()))) };
        Ok(guid_string(&g))
    }

    fn power_set_active_scheme(&mut self, guid: &str) -> Result<(), PlatformError> {
        let g = parse_guid(guid)?;
        // SAFETY: pointer to a live GUID.
        let rc = unsafe { PowerSetActiveScheme(None, Some(&g)) };
        if rc == ERROR_SUCCESS {
            Ok(())
        } else {
            Err(fail("PowerSetActiveScheme", rc.0))
        }
    }

    fn display_current(&self, device: &str) -> Result<DisplayMode, PlatformError> {
        Ok(to_mode(&devmode(device, ENUM_CURRENT_SETTINGS)?))
    }

    fn display_modes(&self, device: &str) -> Result<Vec<DisplayMode>, PlatformError> {
        let mut out = Vec::new();
        for i in 0u32..4096 {
            match devmode(device, ENUM_DISPLAY_SETTINGS_MODE(i)) {
                Ok(dm) => out.push(to_mode(&dm)),
                Err(_) => break,
            }
        }
        out.sort_by_key(|m| (m.width, m.height, m.refresh_hz, m.bits_per_pixel));
        out.dedup();
        Ok(out)
    }

    fn display_test(&self, device: &str, mode: &DisplayMode) -> Result<(), PlatformError> {
        let dm = mode_devmode(device, mode)?;
        // SAFETY: valid DEVMODEW; CDS_TEST changes nothing (documented).
        let rc =
            unsafe { ChangeDisplaySettingsExW(&wide(device), Some(&dm), None, CDS_TEST, None) };
        if rc == DISP_CHANGE_SUCCESSFUL {
            Ok(())
        } else if rc == DISP_CHANGE_RESTART {
            Err(PlatformError::RestartRequired)
        } else {
            Err(fail("ChangeDisplaySettingsExW(CDS_TEST)", rc.0))
        }
    }

    fn display_set(&mut self, device: &str, mode: &DisplayMode) -> Result<(), PlatformError> {
        let dm = mode_devmode(device, mode)?;
        // SAFETY: valid DEVMODEW for the named device.
        let rc = unsafe {
            ChangeDisplaySettingsExW(&wide(device), Some(&dm), None, CDS_UPDATEREGISTRY, None)
        };
        if rc == DISP_CHANGE_SUCCESSFUL {
            Ok(())
        } else if rc == DISP_CHANGE_RESTART {
            Err(PlatformError::RestartRequired)
        } else {
            Err(fail("ChangeDisplaySettingsExW", rc.0))
        }
    }

    fn service_state(&self, name: &str) -> Result<ServiceState, PlatformError> {
        let (_scm, svc) = open_service(name, SERVICE_QUERY_STATUS)?;
        let mut st = SERVICE_STATUS_PROCESS::default();
        let mut needed = 0u32;
        // SAFETY: buffer is a SERVICE_STATUS_PROCESS of the stated size.
        unsafe {
            QueryServiceStatusEx(
                svc.0,
                SC_STATUS_PROCESS_INFO,
                Some(std::slice::from_raw_parts_mut(
                    (&mut st as *mut SERVICE_STATUS_PROCESS).cast(),
                    std::mem::size_of::<SERVICE_STATUS_PROCESS>(),
                )),
                &mut needed,
            )
        }
        .map_err(|e| fail("QueryServiceStatusEx", e))?;
        Ok(ServiceState {
            running: st.dwCurrentState == SERVICE_RUNNING,
        })
    }

    fn service_stop(&mut self, name: &str) -> Result<(), PlatformError> {
        let (_scm, svc) = open_service(name, SERVICE_STOP | SERVICE_QUERY_STATUS)?;
        let mut st = SERVICE_STATUS::default();
        // SAFETY: valid handle with SERVICE_STOP (documented requirement).
        unsafe { ControlService(svc.0, SERVICE_CONTROL_STOP, &mut st) }
            .map_err(|e| fail("ControlService", e))
    }

    fn service_start(&mut self, name: &str) -> Result<(), PlatformError> {
        let (_scm, svc) = open_service(name, SERVICE_START)?;
        // SAFETY: valid handle with SERVICE_START; no arguments.
        unsafe { StartServiceW(svc.0, None) }.map_err(|e| fail("StartServiceW", e))
    }

    fn processes(&self) -> Result<Vec<ProcessEntry>, PlatformError> {
        // SAFETY: snapshot handle owned by `Handle`; entry struct sized as required.
        let snap = Handle(
            unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }
                .map_err(|e| fail("CreateToolhelp32Snapshot", e))?,
        );
        let mut e = PROCESSENTRY32W {
            dwSize: u32::try_from(std::mem::size_of::<PROCESSENTRY32W>()).unwrap_or(0),
            ..Default::default()
        };
        let mut out = Vec::new();
        let mut ok = unsafe { Process32FirstW(snap.0, &mut e) }.is_ok();
        while ok && out.len() < 65_536 {
            let len = e
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(e.szExeFile.len());
            out.push(ProcessEntry {
                pid: e.th32ProcessID,
                image_name: String::from_utf16_lossy(&e.szExeFile[..len]),
            });
            ok = unsafe { Process32NextW(snap.0, &mut e) }.is_ok();
        }
        Ok(out)
    }

    fn process_cpu_sets(&self, pid: u32) -> Result<Vec<u32>, PlatformError> {
        // SAFETY: limited-information handle, owned by `Handle`.
        let h = Handle(
            unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }
                .map_err(|e| fail("OpenProcess", e))?,
        );
        let mut buf = vec![0u32; 1024];
        let mut n = 0u32;
        unsafe { GetProcessDefaultCpuSets(h.0, Some(&mut buf), &mut n) }
            .ok()
            .map_err(|e| fail("GetProcessDefaultCpuSets", e))?;
        buf.truncate(n as usize);
        Ok(buf)
    }

    fn process_set_cpu_sets(&mut self, pid: u32, cpu_sets: &[u32]) -> Result<(), PlatformError> {
        // SAFETY: handle with PROCESS_SET_LIMITED_INFORMATION (documented requirement).
        let h = Handle(
            unsafe { OpenProcess(PROCESS_SET_LIMITED_INFORMATION, false, pid) }
                .map_err(|e| fail("OpenProcess", e))?,
        );
        let sets = if cpu_sets.is_empty() {
            None
        } else {
            Some(cpu_sets)
        };
        unsafe { SetProcessDefaultCpuSets(h.0, sets) }
            .ok()
            .map_err(|e| fail("SetProcessDefaultCpuSets", e))
    }
}
