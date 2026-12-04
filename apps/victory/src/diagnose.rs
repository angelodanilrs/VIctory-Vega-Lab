//! Read-only host GPU and Direct3D 12 capability report.

use anyhow::{Context, Result};
use std::collections::HashSet;
use windows::Win32::Foundation::{E_INVALIDARG, E_NOINTERFACE};
use windows::Win32::Graphics::Direct3D::{
    D3D_FEATURE_LEVEL, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_12_0,
    D3D_FEATURE_LEVEL_12_1, D3D_FEATURE_LEVEL_12_2,
};
use windows::Win32::Graphics::Direct3D12::{
    D3D_SHADER_MODEL, D3D_SHADER_MODEL_5_1, D3D_SHADER_MODEL_6_0, D3D_SHADER_MODEL_6_1,
    D3D_SHADER_MODEL_6_2, D3D_SHADER_MODEL_6_3, D3D_SHADER_MODEL_6_4, D3D_SHADER_MODEL_6_5,
    D3D_SHADER_MODEL_6_6, D3D_SHADER_MODEL_6_7, D3D_SHADER_MODEL_6_8, D3D12_FEATURE_D3D12_OPTIONS1,
    D3D12_FEATURE_D3D12_OPTIONS2, D3D12_FEATURE_D3D12_OPTIONS7, D3D12_FEATURE_DATA_D3D12_OPTIONS1,
    D3D12_FEATURE_DATA_D3D12_OPTIONS2, D3D12_FEATURE_DATA_D3D12_OPTIONS7,
    D3D12_FEATURE_DATA_FEATURE_LEVELS, D3D12_FEATURE_DATA_FORMAT_SUPPORT,
    D3D12_FEATURE_DATA_SHADER_MODEL, D3D12_FEATURE_FEATURE_LEVELS, D3D12_FEATURE_FORMAT_SUPPORT,
    D3D12_FEATURE_SHADER_MODEL, D3D12_FORMAT_SUPPORT1, D3D12_FORMAT_SUPPORT1_RENDER_TARGET,
    D3D12_FORMAT_SUPPORT1_SHADER_LOAD, D3D12_FORMAT_SUPPORT1_SHADER_SAMPLE,
    D3D12_FORMAT_SUPPORT1_TEXTURE2D, D3D12_FORMAT_SUPPORT1_TYPED_UNORDERED_ACCESS_VIEW,
    D3D12_MESH_SHADER_TIER_NOT_SUPPORTED, D3D12CreateDevice, ID3D12Device,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT, DXGI_FORMAT_B4G4R4A4_UNORM, DXGI_FORMAT_B5G5R5A1_UNORM,
    DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_FORMAT_R9G9B9E5_SHAREDEXP, DXGI_FORMAT_R16G16B16A16_FLOAT,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory2, DXGI_ADAPTER_FLAG_SOFTWARE, DXGI_CREATE_FACTORY_FLAGS,
    DXGI_ERROR_NOT_FOUND, DXGI_ERROR_UNSUPPORTED, DXGI_MEMORY_SEGMENT_GROUP_LOCAL,
    DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL, IDXGIAdapter1, IDXGIAdapter3, IDXGIDevice, IDXGIFactory1,
};
use windows::core::Interface;

const AMD_VENDOR_ID: u32 = 0x1002;
const CEZANNE_VEGA_DEVICE_ID: u32 = 0x1638;

pub(crate) fn run() -> Result<()> {
    // Enumerating adapters and issuing D3D12 feature queries does not change
    // driver state, device settings, or system configuration.
    let factory: IDXGIFactory1 = unsafe {
        CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0))
            .context("could not create the DXGI factory")?
    };

    println!("D3D12 GPU capability diagnostic (read-only)");
    let mut index = 0;
    let mut hardware_adapters = 0usize;
    let mut seen_luids = HashSet::new();
    loop {
        let adapter = match unsafe { factory.EnumAdapters1(index) } {
            Ok(adapter) => adapter,
            Err(error) if error.code() == DXGI_ERROR_NOT_FOUND => break,
            Err(error) => {
                println!("Adapter enumeration: query failed ({error})");
                break;
            }
        };
        index += 1;

        let desc = match unsafe { adapter.GetDesc1() } {
            Ok(desc) => desc,
            Err(error) => {
                println!("Adapter {index}: description query failed ({error})");
                continue;
            }
        };
        if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
            continue;
        }
        let luid = desc.AdapterLuid;
        if !seen_luids.insert((luid.HighPart, luid.LowPart)) {
            println!(
                "Adapter {index}: duplicate LUID {:08X}:{:08X}; skipped",
                luid.HighPart as u32, luid.LowPart
            );
            continue;
        }
        hardware_adapters += 1;
        report_adapter(index, &adapter, &desc);
    }

    if hardware_adapters == 0 {
        println!("No hardware DXGI adapters were enumerated.");
    }
    Ok(())
}

fn report_adapter(
    index: u32,
    adapter: &IDXGIAdapter1,
    desc: &windows::Win32::Graphics::Dxgi::DXGI_ADAPTER_DESC1,
) {
    let name = String::from_utf16_lossy(&desc.Description)
        .trim_end_matches('\0')
        .to_owned();
    println!(
        "\nAdapter {index} (LUID {:08X}:{:08X}): {name}",
        desc.AdapterLuid.HighPart as u32, desc.AdapterLuid.LowPart
    );
    println!(
        "  Vendor/device ID: {:04X}:{:04X}",
        desc.VendorId, desc.DeviceId
    );
    println!(
        "  Subsystem/revision: {:08X}/{:02X}",
        desc.SubSysId, desc.Revision
    );
    println!(
        "  GPU identification: {}",
        gpu_identification(desc.VendorId, desc.DeviceId, &name)
    );
    println!(
        "  Architecture: {}",
        architecture(desc.VendorId, desc.DeviceId, &name)
    );

    match driver_version(adapter) {
        Ok(version) => println!("  Driver version: {version}"),
        Err(error) if error.code() == E_NOINTERFACE || error.code() == DXGI_ERROR_UNSUPPORTED => {
            println!("  Driver version: unsupported/unavailable from this DXGI driver ({error})")
        }
        Err(error) => println!("  Driver version: query failed ({error})"),
    }

    println!(
        "  Dedicated video memory: {}",
        bytes(desc.DedicatedVideoMemory as u64)
    );
    println!(
        "  Shared system memory: {}",
        bytes(desc.SharedSystemMemory as u64)
    );

    match adapter.cast::<IDXGIAdapter3>() {
        Ok(adapter3) => {
            report_memory(&adapter3, "Local", DXGI_MEMORY_SEGMENT_GROUP_LOCAL);
            report_memory(&adapter3, "Non-local", DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL);
        }
        Err(error) => {
            println!("  Current memory budget: query failed (IDXGIAdapter3 unavailable: {error})")
        }
    }

    let mut device = None;
    match unsafe { D3D12CreateDevice(adapter, D3D_FEATURE_LEVEL_11_0, &mut device) } {
        Ok(()) => {
            if let Some(device) = device {
                report_feature_levels(&device);
                report_shader_model(&device);
                report_mesh_shaders(&device);
                report_resource_tiers(&device);
                report_wave_operations(&device);
                report_depth_bounds(&device);
                report_runtime_formats(&device);
                report_uma(&device);
            } else {
                println!("  D3D12 device: query failed (creation returned no device)");
            }
        }
        Err(error) => {
            if error.code() == DXGI_ERROR_UNSUPPORTED {
                println!(
                    "  D3D12 device: unsupported (adapter does not accept the minimum D3D12 feature level 11_0)"
                );
            } else {
                println!("  D3D12 device: query failed ({error})");
            }
            println!("  Feature levels: not queried (D3D12 device unavailable)");
            println!("  Shader Model: not queried (D3D12 device unavailable)");
            println!("  Mesh Shaders: not queried (D3D12 device unavailable)");
            println!("  Resource binding tier: not queried (D3D12 device unavailable)");
            println!("  Tiled resources tier: not queried (D3D12 device unavailable)");
        }
    }
}

fn architecture(vendor: u32, device: u32, name: &str) -> &'static str {
    if vendor == AMD_VENDOR_ID && device == CEZANNE_VEGA_DEVICE_ID {
        "AMD Vega / Cezanne family (inferred from PCI ID; exact microarchitecture revision is not exposed by DXGI)"
    } else if vendor == AMD_VENDOR_ID && name.to_ascii_lowercase().contains("vega 7") {
        "AMD Radeon Vega 7 (adapter-name report; exact architecture is not exposed by D3D12)"
    } else {
        "not exposed by DXGI/D3D12; adapter identity shown above"
    }
}

fn gpu_identification(vendor: u32, device: u32, name: &str) -> &'static str {
    if vendor == AMD_VENDOR_ID && device == CEZANNE_VEGA_DEVICE_ID {
        "AMD Cezanne integrated Radeon Vega-family GPU detected (PCI ID 1002:1638); Vega 7 CU count cannot be confirmed from DXGI"
    } else if vendor == AMD_VENDOR_ID && name.to_ascii_lowercase().contains("vega 7") {
        "AMD Radeon Vega 7 reported by adapter name"
    } else {
        "not identified as the target Vega 7; see adapter name and PCI IDs"
    }
}

fn driver_version(adapter: &IDXGIAdapter1) -> windows::core::Result<String> {
    // This is the existing DXGI adapter path used by the runtime. DXGI can
    // return no version on some drivers; the caller reports that HRESULT.
    let raw = unsafe { adapter.CheckInterfaceSupport(&IDXGIDevice::IID)? } as u64;
    Ok(format!(
        "{}.{}.{}.{} (DXGI UMD version)",
        (raw >> 48) & 0xffff,
        (raw >> 32) & 0xffff,
        (raw >> 16) & 0xffff,
        raw & 0xffff
    ))
}

fn report_feature_levels(device: &ID3D12Device) {
    let levels: [D3D_FEATURE_LEVEL; 5] = [
        D3D_FEATURE_LEVEL_12_2,
        D3D_FEATURE_LEVEL_12_1,
        D3D_FEATURE_LEVEL_12_0,
        D3D_FEATURE_LEVEL_11_1,
        D3D_FEATURE_LEVEL_11_0,
    ];
    let mut query = D3D12_FEATURE_DATA_FEATURE_LEVELS {
        NumFeatureLevels: levels.len() as u32,
        pFeatureLevelsRequested: levels.as_ptr(),
        MaxSupportedFeatureLevel: D3D_FEATURE_LEVEL(0),
    };
    let result = unsafe {
        device.CheckFeatureSupport(
            D3D12_FEATURE_FEATURE_LEVELS,
            (&mut query as *mut D3D12_FEATURE_DATA_FEATURE_LEVELS).cast(),
            std::mem::size_of::<D3D12_FEATURE_DATA_FEATURE_LEVELS>() as u32,
        )
    };
    match result {
        Ok(()) => {
            let supported: Vec<_> = levels
                .iter()
                .copied()
                .filter(|level| {
                    level.0 >= D3D_FEATURE_LEVEL_11_0.0
                        && level.0 <= query.MaxSupportedFeatureLevel.0
                })
                .map(feature_level_name)
                .collect();
            println!("  Supported D3D12 feature levels: {}", supported.join(", "));
        }
        Err(error) => println!("  Supported D3D12 feature levels: query failed ({error})"),
    }
}

fn feature_level_name(level: D3D_FEATURE_LEVEL) -> &'static str {
    match level.0 {
        0xc200 => "12_2",
        0xc100 => "12_1",
        0xc000 => "12_0",
        0xb100 => "11_1",
        0xb000 => "11_0",
        _ => "unknown",
    }
}

fn report_shader_model(device: &ID3D12Device) {
    let requested = [
        D3D_SHADER_MODEL_6_8,
        D3D_SHADER_MODEL_6_7,
        D3D_SHADER_MODEL_6_6,
        D3D_SHADER_MODEL_6_5,
        D3D_SHADER_MODEL_6_4,
        D3D_SHADER_MODEL_6_3,
        D3D_SHADER_MODEL_6_2,
        D3D_SHADER_MODEL_6_1,
        D3D_SHADER_MODEL_6_0,
        D3D_SHADER_MODEL_5_1,
    ];
    let mut other_error = None;
    for model in requested {
        let mut query = D3D12_FEATURE_DATA_SHADER_MODEL {
            HighestShaderModel: model,
        };
        let result = unsafe {
            device.CheckFeatureSupport(
                D3D12_FEATURE_SHADER_MODEL,
                (&mut query as *mut D3D12_FEATURE_DATA_SHADER_MODEL).cast(),
                std::mem::size_of::<D3D12_FEATURE_DATA_SHADER_MODEL>() as u32,
            )
        };
        match result {
            Ok(()) => {
                println!(
                    "  Shader Model: supported up to {}",
                    shader_model_name(query.HighestShaderModel)
                );
                return;
            }
            Err(error) if error.code() == E_INVALIDARG => {}
            Err(error) => other_error = Some(error),
        }
    }
    if let Some(error) = other_error {
        println!("  Shader Model: query failed ({error})");
    } else {
        println!(
            "  Shader Model: unsupported (no queried model from 5.1 through 6.8 was accepted)"
        );
    }
}

fn shader_model_name(model: D3D_SHADER_MODEL) -> String {
    let value = model.0;
    format!("{}.{}", value >> 4, value & 0x0f)
}

fn report_mesh_shaders(device: &ID3D12Device) {
    let mut query = D3D12_FEATURE_DATA_D3D12_OPTIONS7::default();
    let result = unsafe {
        device.CheckFeatureSupport(
            D3D12_FEATURE_D3D12_OPTIONS7,
            (&mut query as *mut D3D12_FEATURE_DATA_D3D12_OPTIONS7).cast(),
            std::mem::size_of::<D3D12_FEATURE_DATA_D3D12_OPTIONS7>() as u32,
        )
    };
    match result {
        Ok(()) if query.MeshShaderTier == D3D12_MESH_SHADER_TIER_NOT_SUPPORTED => {
            println!("  Mesh Shaders: unsupported (driver reports tier NOT_SUPPORTED)");
        }
        Ok(()) => println!(
            "  Mesh Shaders: supported (tier {})",
            query.MeshShaderTier.0
        ),
        Err(error) if error.code() == E_INVALIDARG => {
            println!(
                "  Mesh Shaders: unsupported (runtime/driver does not accept the Options7 query)"
            );
        }
        Err(error) => println!("  Mesh Shaders: query failed ({error})"),
    }
}

fn report_resource_tiers(device: &ID3D12Device) {
    use windows::Win32::Graphics::Direct3D12::{
        D3D12_FEATURE_D3D12_OPTIONS, D3D12_FEATURE_DATA_D3D12_OPTIONS,
        D3D12_TILED_RESOURCES_TIER_NOT_SUPPORTED,
    };

    let mut query = D3D12_FEATURE_DATA_D3D12_OPTIONS::default();
    let result = unsafe {
        device.CheckFeatureSupport(
            D3D12_FEATURE_D3D12_OPTIONS,
            (&mut query as *mut D3D12_FEATURE_DATA_D3D12_OPTIONS).cast(),
            std::mem::size_of::<D3D12_FEATURE_DATA_D3D12_OPTIONS>() as u32,
        )
    };
    match result {
        Ok(()) => {
            if query.ResourceBindingTier.0 == 0 {
                println!("  Resource binding tier: unsupported (tier 0)");
            } else {
                println!(
                    "  Resource binding tier: supported (tier {})",
                    query.ResourceBindingTier.0
                );
            }
            if query.TiledResourcesTier == D3D12_TILED_RESOURCES_TIER_NOT_SUPPORTED {
                println!("  Tiled resources tier: unsupported");
            } else {
                println!(
                    "  Tiled resources tier: supported (tier {})",
                    query.TiledResourcesTier.0
                );
            }
        }
        Err(error) => {
            println!("  Resource binding tier: query failed ({error})");
            println!("  Tiled resources tier: query failed ({error})");
        }
    }
}

fn report_wave_operations(device: &ID3D12Device) {
    let mut query = D3D12_FEATURE_DATA_D3D12_OPTIONS1::default();
    let result = unsafe {
        device.CheckFeatureSupport(
            D3D12_FEATURE_D3D12_OPTIONS1,
            (&mut query as *mut D3D12_FEATURE_DATA_D3D12_OPTIONS1).cast(),
            std::mem::size_of::<D3D12_FEATURE_DATA_D3D12_OPTIONS1>() as u32,
        )
    };
    match result {
        Ok(()) if query.WaveOps.as_bool() => println!(
            "  Wave operations: supported (lane width {}..{}, total lanes {})",
            query.WaveLaneCountMin, query.WaveLaneCountMax, query.TotalLaneCount
        ),
        Ok(()) => println!("  Wave operations: unsupported"),
        Err(error) => println!("  Wave operations: query failed ({error})"),
    }
}

fn report_depth_bounds(device: &ID3D12Device) {
    let mut query = D3D12_FEATURE_DATA_D3D12_OPTIONS2::default();
    let result = unsafe {
        device.CheckFeatureSupport(
            D3D12_FEATURE_D3D12_OPTIONS2,
            (&mut query as *mut D3D12_FEATURE_DATA_D3D12_OPTIONS2).cast(),
            std::mem::size_of::<D3D12_FEATURE_DATA_D3D12_OPTIONS2>() as u32,
        )
    };
    match result {
        Ok(()) => println!(
            "  Depth bounds test: {}",
            if query.DepthBoundsTestSupported.as_bool() {
                "supported"
            } else {
                "unsupported"
            }
        ),
        Err(error) => println!("  Depth bounds test: query failed ({error})"),
    }
}

fn report_runtime_formats(device: &ID3D12Device) {
    // Include common formats and the exact formats covered by the runtime's
    // narrow render-target stand-in path.
    for (name, format) in [
        ("R8G8B8A8_UNORM", DXGI_FORMAT_R8G8B8A8_UNORM),
        ("R16G16B16A16_FLOAT", DXGI_FORMAT_R16G16B16A16_FLOAT),
        ("B5G5R5A1_UNORM", DXGI_FORMAT_B5G5R5A1_UNORM),
        ("B4G4R4A4_UNORM", DXGI_FORMAT_B4G4R4A4_UNORM),
        ("R9G9B9E5_SHAREDEXP", DXGI_FORMAT_R9G9B9E5_SHAREDEXP),
    ] {
        report_format_support(device, name, format);
    }
}

fn report_format_support(device: &ID3D12Device, name: &str, format: DXGI_FORMAT) {
    let mut query = D3D12_FEATURE_DATA_FORMAT_SUPPORT {
        Format: format,
        ..Default::default()
    };
    let result = unsafe {
        device.CheckFeatureSupport(
            D3D12_FEATURE_FORMAT_SUPPORT,
            (&mut query as *mut D3D12_FEATURE_DATA_FORMAT_SUPPORT).cast(),
            std::mem::size_of::<D3D12_FEATURE_DATA_FORMAT_SUPPORT>() as u32,
        )
    };
    match result {
        Ok(()) => {
            let support = query.Support1;
            let yes_no = |flag: D3D12_FORMAT_SUPPORT1| {
                if support.0 & flag.0 != 0 { "yes" } else { "no" }
            };
            println!(
                "  Format {name} ({}): texture2D={}, RTV={}, SRV-load={}, SRV-sample={}, typed-UAV={}",
                format.0,
                yes_no(D3D12_FORMAT_SUPPORT1_TEXTURE2D),
                yes_no(D3D12_FORMAT_SUPPORT1_RENDER_TARGET),
                yes_no(D3D12_FORMAT_SUPPORT1_SHADER_LOAD),
                yes_no(D3D12_FORMAT_SUPPORT1_SHADER_SAMPLE),
                yes_no(D3D12_FORMAT_SUPPORT1_TYPED_UNORDERED_ACCESS_VIEW),
            );
        }
        Err(error) => println!("  Format {name} ({}): query failed ({error})", format.0),
    }
}

fn report_uma(device: &ID3D12Device) {
    let mut query =
        windows::Win32::Graphics::Direct3D12::D3D12_FEATURE_DATA_ARCHITECTURE::default();
    let result = unsafe {
        device.CheckFeatureSupport(
            windows::Win32::Graphics::Direct3D12::D3D12_FEATURE_ARCHITECTURE,
            (&mut query
                as *mut windows::Win32::Graphics::Direct3D12::D3D12_FEATURE_DATA_ARCHITECTURE)
                .cast(),
            std::mem::size_of_val(&query) as u32,
        )
    };
    match result {
        Ok(()) => println!(
            "  Unified memory architecture (UMA): {}",
            query.UMA.as_bool()
        ),
        Err(error) => println!("  UMA: query failed ({error})"),
    }
}

fn report_memory(
    adapter: &IDXGIAdapter3,
    label: &str,
    segment: windows::Win32::Graphics::Dxgi::DXGI_MEMORY_SEGMENT_GROUP,
) {
    let mut info = windows::Win32::Graphics::Dxgi::DXGI_QUERY_VIDEO_MEMORY_INFO::default();
    match unsafe { adapter.QueryVideoMemoryInfo(0, segment, &mut info) } {
        Ok(()) => println!(
            "  {label} memory budget/usage: {}/{}",
            bytes(info.Budget),
            bytes(info.CurrentUsage)
        ),
        Err(error) => println!("  {label} memory budget: query failed ({error})"),
    }
}

fn bytes(value: u64) -> String {
    format!(
        "{:.2} GiB ({} bytes)",
        value as f64 / (1024.0 * 1024.0 * 1024.0),
        value
    )
}

#[cfg(test)]
mod tests {
    use super::{AMD_VENDOR_ID, architecture};

    #[test]
    fn identifies_cezanne_vega_family_from_pci_identity_without_claiming_cu_count() {
        let result = architecture(AMD_VENDOR_ID, 0x1638, "AMD Radeon(TM) Graphics");
        assert!(result.contains("Cezanne"));
        assert!(result.contains("inferred"));
        assert!(result.contains("not exposed"));
        assert!(
            super::gpu_identification(AMD_VENDOR_ID, 0x1638, "AMD Radeon(TM) Graphics")
                .contains("cannot be confirmed")
        );
    }

    #[test]
    fn does_not_infer_architecture_from_amd_vendor_alone() {
        assert!(architecture(AMD_VENDOR_ID, 0xffff, "AMD Graphics").contains("not exposed"));
    }
}
