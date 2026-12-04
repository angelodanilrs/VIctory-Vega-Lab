//! Standalone HLSL/DXIL reproductions compiled by DXC and run without the
//! VIctory shader translator. The HLSL fixture lives under tests/fixtures.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use super::HostShader;
use super::host::{Dispatch, Host, Root, Stride, View};
use crate::native::HwStage;

const FIXTURE: &str = include_str!("../../tests/fixtures/phase86_nested_buffer_load.hlsl");
static NEXT_DIRECTORY: AtomicU64 = AtomicU64::new(0);

fn find_dxc() -> Option<PathBuf> {
    let program_files = std::env::var_os("ProgramFiles(x86)")?;
    let bins = PathBuf::from(program_files).join("Windows Kits/10/bin");
    let mut versions: Vec<_> = fs::read_dir(&bins)
        .ok()?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    versions.sort();
    for version in versions.into_iter().rev() {
        let path = version.join("x64/dxc.exe");
        if path.is_file() {
            return Some(path);
        }
    }
    None
}

fn compile(dxc: &Path, dir: &Path, variant: u32, model: &str, opt: u32) -> Vec<u8> {
    let stem = format!("nested-v{variant}-{model}-O{opt}");
    let source = dir.join(format!("{stem}.hlsl"));
    let dxil = dir.join(format!("{stem}.dxil"));
    let assembly = dir.join(format!("{stem}.asm"));
    fs::write(&source, FIXTURE).expect("write direct HLSL fixture");
    let output = Command::new(dxc)
        .arg("-T")
        .arg(model)
        .arg("-E")
        .arg("main")
        .arg(format!("-DVARIANT={variant}"))
        .arg(format!("-O{opt}"))
        .arg("-Fo")
        .arg(&dxil)
        .arg("-Fc")
        .arg(&assembly)
        .arg(&source)
        .output()
        .expect("run installed Windows SDK DXC");
    assert!(
        output.status.success(),
        "DXC failed for {stem}: {}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(assembly.is_file(), "DXC did not emit {stem} assembly");
    fs::read(dxil).expect("read DXC-generated DXIL")
}

fn as_host_shader(dxil: Vec<u8>) -> HostShader {
    HostShader {
        stage: HwStage::Cs,
        dxil,
        user_data: Vec::new(),
        samplers: Vec::new(),
        static_samplers: Vec::new(),
        root_cbvs: Vec::new(),
        root_srvs: Vec::new(),
        root_uavs: Vec::new(),
        root_indexed_views: Vec::new(),
    }
}

fn expected(variant: u32) -> Vec<u32> {
    (0..32)
        .map(|lane| match variant {
            0..=3 | 5..=8 => match lane {
                0..16 => 100 + lane,
                16..24 => 200 + lane,
                _ => 0,
            },
            4 => 100 + lane,
            _ => unreachable!(),
        })
        .collect()
}

fn execute(
    host: &Host,
    shader: &HostShader,
    variant: u32,
    first: &[u32],
    second: &[u32],
) -> Vec<u32> {
    let (root, pso) = host
        .compute_pipeline(shader)
        .expect("create pipeline from direct DXC DXIL");
    let input_stride = if variant >= 5 {
        Stride::Raw
    } else {
        Stride::Structured(4)
    };
    let views = [
        View::Buffer {
            data: first,
            stride: input_stride,
        },
        View::Buffer {
            data: second,
            stride: input_stride,
        },
        View::RawUav(32),
    ];
    let samplers = [];
    let output = host
        .dispatch(
            &root,
            &pso,
            &Dispatch {
                roots: vec![(0, Root::Constants(vec![0]))],
                views: &views,
                samplers: &samplers,
                groups: [1, 1, 1],
            },
        )
        .expect("dispatch direct DXC DXIL");
    output.into_iter().next().expect("raw UAV readback")
}

#[test]
fn dxc_direct_hlsl_structured_buffer_matrix() {
    let Some(dxc) = find_dxc() else {
        eprintln!("DXC is unavailable; standalone HLSL matrix skipped");
        return;
    };
    let dir = std::env::temp_dir().join(format!(
        "victory-phase86-dxc-{}-{}",
        std::process::id(),
        NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(&dir).expect("create DXC diagnostics directory");

    let translated =
        super::waterfall_tests::build(crate::resource::tests::WATERFALL_JOINED_BUFFER_WAVE32, true);
    let translated_dxil = dir.join("translated-fixture.dxil");
    let translated_assembly = dir.join("translated-fixture.asm");
    fs::write(&translated_dxil, &translated.dxil).expect("write translated fixture DXIL");
    let dump = Command::new(&dxc)
        .arg("-dumpbin")
        .arg("-Fc")
        .arg(&translated_assembly)
        .arg(&translated_dxil)
        .output()
        .expect("disassemble translated fixture DXIL with DXC");
    assert!(
        dump.status.success(),
        "DXC failed to disassemble translated fixture: {}",
        String::from_utf8_lossy(&dump.stderr)
    );
    let translated_ir =
        fs::read_to_string(&translated_assembly).expect("read translated DXIL disassembly");
    assert!(
        translated_ir.contains("resource: ByteAddressBuffer"),
        "translated fixture must keep its byte-address resource contract"
    );
    assert!(
        translated_ir.contains("rawBufferLoad.f32"),
        "translated fixture must keep its raw dword-load operation"
    );
    eprintln!(
        "translated fixture DXIL and dump written under the system temporary directory: {}",
        dir.display()
    );

    let mut matrix = Vec::new();
    for model in ["cs_6_6", "cs_6_7"] {
        for opt in 0..=3 {
            matrix.push((0, model, opt));
        }
        for variant in 1..=8 {
            matrix.push((variant, model, 2));
        }
    }

    let hardware = Host::new(false).ok().filter(|host| {
        let ids = host.adapter_pci_ids();
        eprintln!(
            "direct DXIL hardware adapter: {} PCI {:?}",
            host.adapter_name().unwrap_or_else(|| "unknown".into()),
            ids
        );
        ids == Some((0x1002, 0x1638))
    });
    assert!(
        hardware.is_some(),
        "required physical Vega 7 adapter not selected"
    );
    let hardware = hardware.unwrap();
    let warp = Host::new(true).expect("create explicit WARP reference");
    eprintln!(
        "direct DXIL WARP adapter: {} PCI {:?}",
        warp.adapter_name().unwrap_or_else(|| "unknown".into()),
        warp.adapter_pci_ids()
    );

    let first: Vec<_> = (0..32).map(|lane| 100 + lane).collect();
    let second: Vec<_> = (0..32).map(|lane| 200 + lane).collect();
    let mut mismatches = Vec::new();
    for (variant, model, opt) in matrix {
        let shader = as_host_shader(compile(&dxc, &dir, variant, model, opt));
        let want = expected(variant);
        for (device, host) in [("Vega", &hardware), ("WARP", &warp)] {
            let got = execute(host, &shader, variant, &first, &second);
            let equal = got == want;
            eprintln!(
                "direct DXIL v{variant} {model} -O{opt} {device}: {}",
                if equal { "PASS" } else { "FAIL" }
            );
            if !equal {
                mismatches.push((variant, model, opt, device, got, want.clone()));
            }
        }
    }
    assert!(
        mismatches.is_empty(),
        "direct HLSL mismatches: {mismatches:#?}"
    );
}
