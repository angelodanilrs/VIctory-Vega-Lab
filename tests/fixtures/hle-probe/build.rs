use std::fs;
use std::path::PathBuf;

// The container and FSSM field layouts below follow the parser documentation
// in crates/victory-shader/src/{dxbc.rs,native.rs}. This repository-authored
// GFX10 compute fixture copies a root constant and stores it to a raw UAV; it
// is not a game shader.
fn put_u32(bytes: &mut [u8], at: usize, value: u32) {
    bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

fn put_u64(bytes: &mut [u8], at: usize, value: u64) {
    bytes[at..at + 8].copy_from_slice(&value.to_le_bytes());
}

fn signature(name: &[u8], system_value: u32) -> Vec<u8> {
    // DXBC ISG1/OSG1 signature: header, one 32-byte row, then the semantic
    // name. These field values match the documented SV_Position/SV_Target
    // signature elements used by the Phase 9.7 translator fixture.
    let mut bytes = vec![0u8; 8 + 32];
    put_u32(&mut bytes, 0, 1);
    put_u32(&mut bytes, 4, 8);
    put_u32(&mut bytes, 12, 40); // Name offset.
    put_u32(&mut bytes, 20, system_value);
    put_u32(&mut bytes, 24, 3); // Float32 component type.
    put_u32(&mut bytes, 28, 0); // Register row.
    bytes[32] = 0x0f; // Four components.
    bytes[33] = 0; // Output signature: all components are written.
    bytes.extend_from_slice(name);
    bytes.push(0);
    bytes
}

fn console_graphics_container(stage: u32, code_words: &[u32]) -> Vec<u8> {
    console_graphics_container_with_layout(stage, code_words, &[], &[])
}

fn console_graphics_container_with_layout(
    stage: u32,
    code_words: &[u32],
    roots: &[(u32, u32, u8, u8, u8)],
    resources: &[(u8, u8, u32, u32, u32, u8, u8, u8)],
) -> Vec<u8> {
    console_graphics_container_with_layout_limits(stage, code_words, roots, resources, 3, 1)
}

fn console_graphics_container_with_layout_limits(
    stage: u32,
    code_words: &[u32],
    roots: &[(u32, u32, u8, u8, u8)],
    resources: &[(u8, u8, u32, u32, u32, u8, u8, u8)],
    max_vertices: u8,
    max_primitives: u8,
) -> Vec<u8> {
    const SLOT_BYTES: usize = 0x68;
    const RECORD_BYTES: usize = 0x54;
    const ABSENT: u64 = 0xdead_beef_dead_beef;
    // Reuse the exact GFX10 mesh instruction words and MS_INFO values from
    // the validated Phase 9.7 fixed triangle fixture. The pixel program is
    // a repository-authored constant SV_Target export using documented ISA.
    let code: Vec<u8> = code_words.iter().flat_map(|w| w.to_le_bytes()).collect();
    let stage_bytes = if stage == 0x48 { 0x45c } else { 0xdec };
    let record_at = SLOT_BYTES;
    let code_at = record_at + RECORD_BYTES + stage_bytes;
    let mut payload = vec![0u8; SLOT_BYTES];
    put_u64(&mut payload, 0, 6);
    for at in [8, 16, 24, 32, 40, 48, 72, 96] {
        put_u64(&mut payload, at, ABSENT);
    }
    put_u64(&mut payload, stage as usize, record_at as u64);
    let mut record = vec![0u8; RECORD_BYTES];
    put_u64(&mut record, 0, code_at as u64);
    put_u64(&mut record, 8, code.len() as u64);
    put_u32(&mut record, 0x14, 1 << 5); // Wave32, matching Phase 9.7.
    put_u32(
        &mut record,
        0x50,
        if stage == 0x48 {
            10 | 31 << 20
        } else {
            4 | 31 << 20
        },
    );
    let layout_at = code_at + code.len();
    let used_at = layout_at + roots.len() * 20;
    if !roots.is_empty() {
        put_u64(&mut record, 0x28, layout_at as u64);
        put_u32(&mut record, 0x38, roots.len() as u32);
    }
    if !resources.is_empty() {
        put_u64(&mut record, 0x30, used_at as u64);
        put_u32(&mut record, 0x3c, resources.len() as u32);
    }
    payload.extend_from_slice(&record);
    let mut stage_data = vec![0u8; stage_bytes];
    if stage == 0x48 {
        // threads=32, caller-provided geometry bounds, user SGPRs=0,
        // triangle topology=2.
        stage_data[0x448..0x450].copy_from_slice(&[
            32,
            0,
            max_vertices,
            0,
            max_primitives,
            0,
            0,
            2,
        ]);
    } else {
        // No pixel inputs or resources. Mark all eight optional export
        // patches absent; the program's documented EXP MRT0 writes SV_Target.
        for mrt in 0..8 {
            put_u32(&mut stage_data, 0x14c + mrt * 404, u32::MAX);
        }
    }
    payload.extend_from_slice(&stage_data);
    payload.extend_from_slice(&code);

    // Each tuple is the FSSM root-layout record fields (root, dword offset,
    // SGPR count, first user-data dword, parameter slot). The resource-driven
    // fixture uses the same direct resource-heap layout exercised by the
    // translator's HwStage::Ms resource-indexing test.
    for &(root, offset, sgprs, user_data, slot) in roots {
        let mut entry = vec![0u8; 20];
        put_u32(&mut entry, 0, root);
        put_u32(&mut entry, 4, offset);
        put_u32(&mut entry, 8, u32::from(sgprs));
        entry[16] = user_data;
        entry[17] = slot;
        payload.extend_from_slice(&entry);
    }
    for &(kind, root, table_offset, lower_bound, stride, dwords, user_data, slot) in resources {
        let mut entry = vec![0u8; 20];
        entry[0] = kind;
        entry[1] = root;
        put_u32(&mut entry, 4, table_offset);
        put_u32(&mut entry, 8, lower_bound);
        put_u32(&mut entry, 12, stride);
        entry[16] = dwords;
        entry[17] = user_data;
        entry[18] = slot;
        payload.extend_from_slice(&entry);
    }

    let mut fssm = b"FSSM".to_vec();
    fssm.extend_from_slice(&0x101u32.to_le_bytes());
    fssm.extend_from_slice(&(payload.len() as u64).to_le_bytes());
    fssm.extend_from_slice(&payload);
    let mut dxil = vec![0u8; 0x18];
    dxil.extend_from_slice(b"XDAT");
    dxil.extend_from_slice(&1u32.to_le_bytes());
    dxil.extend_from_slice(&0x24u32.to_le_bytes());
    let fssm_at = dxil.len() + 12;
    dxil.extend_from_slice(&0x0cu32.to_le_bytes()); // Unpacked FSSM entry.
    dxil.extend_from_slice(&(fssm_at as u32).to_le_bytes());
    dxil.extend_from_slice(&(fssm.len() as u32).to_le_bytes());
    dxil.extend_from_slice(&fssm);

    let (fourcc, name, system_value) = if stage == 0x48 {
        (*b"OSG1", b"SV_Position".as_slice(), 1)
    } else {
        (*b"OSG1", b"SV_Target".as_slice(), 64)
    };
    let sig = signature(name, system_value);
    let parts = [(*b"DXIL", dxil), (fourcc, sig)];
    let table_bytes = 0x20 + 4 * parts.len();
    let total = table_bytes + parts.iter().map(|(_, p)| 8 + p.len()).sum::<usize>();
    let mut out = b"DXBC".to_vec();
    out.extend_from_slice(&[0; 16]); // Container parser does not use this digest.
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(parts.len() as u32).to_le_bytes());
    let mut at = table_bytes;
    for (_, part) in &parts {
        out.extend_from_slice(&(at as u32).to_le_bytes());
        at += 8 + part.len();
    }
    for (fourcc, part) in parts {
        out.extend_from_slice(&fourcc);
        out.extend_from_slice(&(part.len() as u32).to_le_bytes());
        out.extend_from_slice(&part);
    }
    out
}

fn phase97_mesh_triangle() -> Vec<u8> {
    let words = [
        0xD765_0001u32,
        0x0001_00C1,
        0x3604_0281,
        0x3606_0282,
        0x7E04_0D02,
        0x7E06_0D03,
        0x1008_04FF,
        4.0f32.to_bits(),
        0x0608_08F3,
        0x100A_06FF,
        2.0f32.to_bits(),
        0x060A_0AF3,
        0x7E0C_02F0,
        0x7E0E_02F2,
        0x7E12_02FF,
        1 << 10 | 2 << 20,
        0xF800_0941,
        0x0000_0009,
        0xF800_08CF,
        0x0706_0504,
        0xBF81_0000,
    ];
    console_graphics_container(0x48, &words)
}

fn phase102_resource_mesh_triangle() -> Vec<u8> {
    // One 32-lane GFX10 mesh group exports positions from typed descriptor
    // heap entry 0. Descriptor indexing and BUFFER_LOAD_FORMAT_XYZ use the
    // encodings already covered by victory-shader's mesh resource tests.
    // Primitive (0,1,2), allocation limits, and pixel output remain the
    // documented Phase 9.7 fixture semantics.
    let words = [
        0x8F08_850E, // s_lshl_b32 s8, s14, 5: descriptor index * 32 bytes
        0xBE93_0380, // s_mov_b32 s19, 0: direct-index heap address high word
        0xF408_0209,
        0x1000_0000, // s_load_dwordx4 s[8:11], s[18:19], s8
        0xBF8C_C07F, // s_waitcnt lgkmcnt(0)
        0xD765_0001,
        0x0001_00C1, // v_mbcnt_lo_u32_b32 v1, -1, 0
        0xE008_2000,
        0x8002_0401, // buffer_load_format_xyz v4, v1, s[8:11], 0 idxen
        0xBF8C_3F70, // s_waitcnt vmcnt(0)
        0x7E0E_02F2, // v_mov_b32 v7, 1.0
        0x7E12_02FF,
        1 << 10 | 2 << 20, // v_mov_b32 v9, packed primitive (0,1,2)
        0xF800_0941,
        0x0000_0009, // exp prim v9, off, off, off done
        0xF800_08CF,
        0x0706_0504, // exp pos0 v4, v5, v6, v7 done
        0xBF81_0000, // s_endpgm
    ];
    console_graphics_container_with_layout(
        0x48,
        &words,
        &[
            (0, 0, 1, 6, 0),  // RootType::Constants: descriptor index in s14.
            (5, 0, 1, 10, 1), // RootType::ResourceHeap: direct-index heap in s18.
        ],
        &[(0, 5, 0, 0, 0, 4, 10, 1)], // SRV t0, direct resource heap, 4-dword descriptor.
    )
}

fn phase1025_indexed_mesh() -> Vec<u8> {
    // Repository-authored GFX10 mesh fixture. It reads a typed RGBA32F
    // position buffer through s14 and packed EXP_PRIM words through s16.
    // Lanes 0..3 export positions; lanes 0..1 load three typed components
    // from each primitive descriptor, while EXP_PRIM consumes component X.
    let words = [
        0x8F08_850E, // s_lshl_b32 s8, s14, 5: position descriptor offset
        0x8F10_850F, // s_lshl_b32 s16, s15, 5: primitive descriptor offset
        0xBE93_0380, // s_mov_b32 s19, 0: direct-index heap base high word
        0xF408_0209,
        0x1000_0000, // s_load_dwordx4 s[8:11], s[18:19], s8
        0xF408_0309,
        0x2000_0000, // s_load_dwordx4 s[12:15], s[18:19], s16
        0xBF8C_C07F, // s_waitcnt lgkmcnt(0)
        0xD765_0001,
        0x0001_00C1, // v_mbcnt_lo_u32_b32 v1, -1, 0: lane index
        0xE008_2000,
        0x8002_0401, // buffer_load_format_xyz v4, v1, s[8:11]
        0xE008_2000,
        0x8003_0901, // buffer_load_format_xyz v[9:11], v1, s[12:15], idxen
        0xBF8C_3F70, // s_waitcnt vmcnt(0)
        0x7E0E_02F2, // v_mov_b32 v7, 1.0
        0xF800_0941,
        0x0000_0009, // exp prim v9, off, off, off done
        0xF800_08CF,
        0x0706_0504, // exp pos0 v4, v5, v6, v7 done
        0xBF81_0000,
    ];
    console_graphics_container_with_layout_limits(
        0x48,
        &words,
        &[
            (0, 0, 2, 6, 0),  // RootType::Constants: indexes in s14:s15.
            (5, 0, 1, 10, 1), // RootType::ResourceHeap: direct-index heap in s18.
        ],
        &[
            (0, 5, 0, 0, 0, 4, 10, 1), // SRV t0: position buffer.
            (0, 5, 0, 1, 0, 4, 10, 1), // SRV t1: packed primitive buffer.
        ],
        4,
        2,
    )
}

fn phase103_variable_mesh() -> Vec<u8> {
    // Repository-authored GFX10 mesh shader with the documented GS_ALLOC_REQ
    // count contract. It loads vertex positions (t0), packed primitive words
    // (t1), and [vertex_count, primitive_count] metadata (t2) from the
    // application's directly indexed resource heap. Counts are moved into
    // M0 as vertex_count | (primitive_count << 12), then sent with
    // s_sendmsg GS_ALLOC_REQ before either mesh export.
    let words = [
        0x8F08_850E, // s_lshl_b32 s8, s14, 5: position descriptor offset
        0x8F10_850F, // s_lshl_b32 s16, s15, 5: primitive descriptor offset
        0xBE93_0380, // s_mov_b32 s19, 0: direct-index heap address high word
        0xF408_0209,
        0x1000_0000, // s_load_dwordx4 s[8:11], s[18:19], s8
        0xF408_0309,
        0x2000_0000, // s_load_dwordx4 s[12:15], s[18:19], s16
        0xBF8C_C07F, // s_waitcnt lgkmcnt(0)
        0xD765_0001,
        0x0001_00C1, // v_mbcnt_lo_u32_b32 v1, -1, 0: lane index
        0xE008_2000,
        0x8002_0401, // buffer_load_format_xyz v4, v1, positions
        0xE008_2000,
        0x8003_0901, // buffer_load_format_xyz v9, v1, packed primitive SRV
        0x7E04_029E, // v_mov_b32 v2, 30: count metadata element index
        0x7E06_029F, // v_mov_b32 v3, 31: count metadata element index
        0xE008_2000,
        0x8003_0D02, // buffer_load_format_x v13, v2, primitive SRV metadata
        0xE000_2000,
        0x8003_0E03, // buffer_load_format_x v14, v3, primitive SRV metadata
        0xBF8C_3F70, // s_waitcnt vmcnt(0)
        0x7E10_050D, // v_readfirstlane_b32 s8, v13
        0x7E12_050E, // v_readfirstlane_b32 s9, v14
        0x8F09_8C09, // s_lshl_b32 s9, s9, 12
        0x887C_0908, // s_or_b32 m0, s8, s9
        0xBF90_0009, // s_sendmsg GS_ALLOC_REQ
        0x7E0E_02F2, // v_mov_b32 v7, 1.0
        0xF800_0941,
        0x0000_0009, // exp prim v9, off, off, off done
        0xF800_08CF,
        0x0706_0504, // exp pos0 v4, v5, v6, v7 done
        0xBF81_0000,
    ];
    console_graphics_container_with_layout_limits(
        0x48,
        &words,
        &[
            (0, 0, 2, 6, 0),  // RootType::Constants: indexes in s14:s15.
            (5, 0, 1, 10, 1), // RootType::ResourceHeap: direct-index heap in s18.
        ],
        &[
            (0, 5, 0, 0, 0, 4, 10, 1), // SRV t0: RGBA32F positions.
            (0, 5, 0, 1, 0, 4, 10, 1), // SRV t1: packed primitive indices.
        ],
        8,
        4,
    )
}

fn phase1032a_group_id_mesh() -> Vec<u8> {
    // The documented mesh-stage group input is uniform v5 = group_id times
    // max(threads, vertices, primitives). Each selected application record is
    // three float4 positions followed by one float4 visibility record. Its x
    // component is exactly 0.0 or 1.0; the integer scalar min normalizes those
    // raw IEEE bits to 0/1 before constructing the documented GS_ALLOC_REQ.
    let words = [
        0x7E04_0505, // v_readfirstlane_b32 s2, v5: mesh group input
        0x9002_8502, // s_lshr_b32 s2, s2, 5: group id (mesh stride is 32)
        0x800E_020E, // s_add_u32 s14, s14, s2: app descriptor base + group id
        0x8F08_850E, // s_lshl_b32 s8, s14, 5: descriptor byte offset
        0xBE93_0380, // s_mov_b32 s19, 0: direct-index heap address high word
        0xF408_0209,
        0x1000_0000, // s_load_dwordx4 s[8:11], s[18:19], s8
        0xBF8C_C07F, // s_waitcnt lgkmcnt(0)
        0xD765_0001,
        0x0001_00C1, // v_mbcnt_lo_u32_b32 v1, -1, 0: vertex lane index
        0x7E04_0283, // v_mov_b32 v2, 3: fourth record is the visibility flag
        0xE000_2000,
        0x8002_0D02, // buffer_load_format_x v13, v2, s[8:11]: meshlet visibility
        0xE008_2000,
        0x8002_0401, // buffer_load_format_xyz v4, v1, s[8:11]
        0xBF8C_3F70, // s_waitcnt vmcnt(0)
        0x7E10_050D, // v_readfirstlane_b32 s8, v13
        0x8388_8108, // s_min_u32 s8, s8, 1: normalize raw 0.0/1.0 bits
        0x8F09_8C08, // s_lshl_b32 s9, s8, 12: primitive_count << 12
        0x800A_0808, // s_add_u32 s10, s8, s8: 2 * visible
        0x800A_080A, // s_add_u32 s10, s10, s8: vertex_count = 3 * visible
        0x887C_090A, // s_or_b32 m0, s10, s9
        0xBF90_0009, // s_sendmsg GS_ALLOC_REQ: zero counts when culled
        0x7E0E_02F2, // v_mov_b32 v7, 1.0
        0x7E12_02FF,
        1 << 10 | 2 << 20, // packed primitive (0,1,2)
        0xF800_0941,
        0x0000_0009, // exp prim v9, off, off, off done
        0xF800_08CF,
        0x0706_0504, // exp pos0 v4, v5, v6, v7 done
        0xBF81_0000,
    ];
    console_graphics_container_with_layout(
        0x48,
        &words,
        &[
            (0, 0, 1, 6, 0),  // RootType::Constants: app descriptor base in s14.
            (5, 0, 1, 10, 1), // RootType::ResourceHeap: direct-index heap in s18.
        ],
        &[(0, 5, 0, 0, 0, 4, 10, 1)], // SRV t0: app-owned RGBA32F positions.
    )
}

fn phase1032a_unconditional_group_id_mesh() -> Vec<u8> {
    // Baseline fixture retained from the validated group-ID/resource-selection
    // test. It emits one triangle per dispatch group without a culling test.
    let words = [
        0x7E04_0505,
        0x9002_8502,
        0x800E_020E,
        0x8F08_850E,
        0xBE93_0380,
        0xF408_0209,
        0x1000_0000,
        0xBF8C_C07F,
        0xD765_0001,
        0x0001_00C1,
        0xE008_2000,
        0x8002_0401,
        0xBF8C_3F70,
        0x7E0E_02F2,
        0x7E12_02FF,
        1 << 10 | 2 << 20,
        0xF800_0941,
        0x0000_0009,
        0xF800_08CF,
        0x0706_0504,
        0xBF81_0000,
    ];
    console_graphics_container_with_layout(
        0x48,
        &words,
        &[
            (0, 0, 1, 6, 0),
            (5, 0, 1, 10, 1),
        ],
        &[(0, 5, 0, 0, 0, 4, 10, 1)],
    )
}

fn phase1032a_frustum_mesh(predicate_mask: u32) -> Vec<u8> {
    // Repository-authored mesh-stage culling contract. Records 0..2 are the
    // application-owned float4 positions. Records 3..6 contain ordered
    // unsigned Q16 AABB values [minX,maxX,minY,maxY], and records 7..10 hold
    // the application-owned frustum rectangle [left,right,bottom,top]. The
    // monotonic Q16 mapping is documented by the fixture builder below.
    let mut words = vec![
        0x7E04_0505, // v_readfirstlane_b32 s2, v5: mesh group input
        0x9002_8502, // s_lshr_b32 s2, s2, 5: group id (mesh stride is 32)
        0x800E_020E, // s_add_u32 s14, s14, s2: app descriptor base + group id
        0x8F08_850E, // s_lshl_b32 s8, s14, 5: descriptor byte offset
        0xBE93_0380, // s_mov_b32 s19, 0: direct-index heap address high word
        0xF408_0209,
        0x1000_0000, // s_load_dwordx4 s[8:11], s[18:19], s8
        0xBF8C_C07F, // s_waitcnt lgkmcnt(0)
        0xD765_0001,
        0x0001_00C1, // v_mbcnt_lo_u32_b32 v1, -1, 0: position record index
        0xE008_2000,
        0x8002_0401, // buffer_load_format_xyz v4, v1, s[8:11]: vertex position
    ];
    if predicate_mask != 0 {
        for record in 3..11u32 {
            let register = 13 + record - 3;
            words.extend([
                0x7E04_0280 | record, // v_mov_b32 v2, record index
                0xE000_2000,
                0x8002_0002 | (register << 8), // buffer_load_format_x vN, v2, s[8:11]
            ]);
        }
        words.push(0xBF8C_3F70); // s_waitcnt vmcnt(0)
        for offset in 0..8u32 {
            let sgpr = 12 + offset;
            let vgpr = 13 + offset;
            words.push(0x7E00_0500 | (sgpr << 17) | vgpr); // v_readfirstlane_b32 sN, vN
        }
    }
    words.push(0xBE88_0381); // s_mov_b32 s8, 1: start visible after all descriptor reads
    for (bit, compare) in [0xBF09_100D, 0xBF0B_110C, 0xBF09_120F, 0xBF0B_130E]
        .into_iter()
        .enumerate()
    {
        if predicate_mask & (1 << bit) != 0 {
            words.extend([compare, 0x8508_8008]); // compare, s_cselect_b32 s8, s8, 0
        }
    }
    words.extend([
        0x8F09_8C08, // s_lshl_b32 s9, s8, 12: primitive_count << 12
        0x800A_0808, // s_add_u32 s10, s8, s8
        0x800A_080A, // s_add_u32 s10, s10, s8: vertex_count = 3 * visible
        0x887C_090A, // s_or_b32 m0, s10, s9
        0xBF90_0009, // s_sendmsg GS_ALLOC_REQ: zero counts when culled
        0xBF8C_3F70, // s_waitcnt vmcnt(0)
        0x7E0E_02F2, // v_mov_b32 v7, 1.0
        0x7E12_02FF,
        1 << 10 | 2 << 20, // packed primitive (0,1,2)
        0xF800_0941,
        0x0000_0009, // exp prim v9, off, off, off done
        0xF800_08CF,
        0x0706_0504, // exp pos0 v4, v5, v6, v7 done
        0xBF81_0000,
    ]);
    console_graphics_container_with_layout(
        0x48,
        &words,
        &[
            (0, 0, 1, 6, 0),  // RootType::Constants: app descriptor base in s14.
            (5, 0, 1, 10, 1), // RootType::ResourceHeap: direct-index heap in s18.
        ],
        &[(0, 5, 0, 0, 0, 4, 10, 1)], // SRV t0: app-owned RGBA32F meshlet data.
    )
}

fn phase981_constant_pixel() -> Vec<u8> {
    // EXP MRT0: (1.0, 0.5, 0.25, 1.0), matching Phase 9.7's reference.
    let words = [
        0x7E00_02F2u32, // v_mov_b32 v0, 1.0
        0x7E02_02F0,    // v_mov_b32 v1, 0.5
        0x1004_02F0,    // v_mul_f32 v2, 0.5, v1
        0x7E06_02F2,    // v_mov_b32 v3, 1.0
        0xF800_180F,
        0x0302_0100, // exp mrt0 v0, v1, v2, v3 done vm
        0xBF81_0000,
    ];
    console_graphics_container(0x30, &words)
}

fn console_compute_container(
    code_words: &[u32],
    groups: [u32; 3],
    rsrc2: u32,
    resources: &[(u8, u32, u32)],
) -> Vec<u8> {
    const FSSM_SLOT_BYTES: usize = 0x68;
    const FSSM_RECORD_BYTES: usize = 0x54;
    const CS_STAGE_BYTES: usize = 0x34;
    const CS_SLOT_OFFSET: usize = 0x60;
    const ABSENT: u64 = 0xDEAD_BEEF_DEAD_BEEF;
    let code: Vec<u8> = code_words.iter().flat_map(|w| w.to_le_bytes()).collect();
    let mut payload = vec![0u8; FSSM_SLOT_BYTES];
    put_u64(&mut payload, 0, 6); // FSSM graphics-slot count.
    for slot in [8, 16, 24, 32, 40, 48, 72, CS_SLOT_OFFSET] {
        put_u64(&mut payload, slot, ABSENT);
    }

    let record_at = payload.len();
    let stage_data_at = record_at + FSSM_RECORD_BYTES;
    let code_at = stage_data_at + CS_STAGE_BYTES;
    put_u64(&mut payload, CS_SLOT_OFFSET, record_at as u64);

    let mut record = vec![0u8; FSSM_RECORD_BYTES];
    put_u64(&mut record, 0, code_at as u64);
    put_u64(&mut record, 8, code.len() as u64);
    put_u32(&mut record, 0x14, 1 << 5); // FSSM flag: native program uses Wave32.
    let layout_at = code_at + code.len();
    let used_at = layout_at + 2 * 20;
    put_u64(&mut record, 0x28, layout_at as u64);
    put_u64(&mut record, 0x30, used_at as u64);
    put_u32(&mut record, 0x38, 2);
    put_u32(&mut record, 0x3c, resources.len() as u32);
    put_u32(&mut record, 0x50, 8); // Eight VGPRs used by this program.
    payload.extend_from_slice(&record);

    let mut stage = vec![0u8; CS_STAGE_BYTES];
    // Five user SGPRs: four user constants and one descriptor-table index.
    put_u32(&mut stage, 0x24, rsrc2);
    // CS stage data: COMPUTE_PGM_RSRC2, then X/Y/Z group dimensions.
    put_u32(&mut stage, 0x28, groups[0]);
    put_u32(&mut stage, 0x2c, groups[1]);
    put_u32(&mut stage, 0x30, groups[2]);
    payload.extend_from_slice(&stage);
    payload.extend_from_slice(&code);

    // FSSM root-layout entries match the translator's tested raw-UAV
    // fixture: constants occupy s0..s3 and table index is the fifth dword.
    let mut constants = vec![0u8; 20];
    put_u32(&mut constants, 0, 0); // RootType::Constants.
    put_u32(&mut constants, 8, 4);
    constants[16] = 0;
    constants[17] = 0;
    payload.extend_from_slice(&constants);

    let mut table = vec![0u8; 20];
    put_u32(&mut table, 0, 3); // RootType::Table.
    put_u32(&mut table, 8, 1); // Descriptor-table index SGPR.
    put_u32(&mut table, 12, 0);
    table[16] = 4;
    table[17] = 1;
    payload.extend_from_slice(&table);

    for &(kind, table_offset, stride) in resources {
        let mut resource = vec![0u8; 20];
        resource[0] = kind; // ResourceType::Srv or ResourceType::Uav.
        resource[1] = 3; // RootType::Table.
        put_u32(&mut resource, 4, table_offset);
        put_u32(&mut resource, 12, stride);
        resource[16] = 4; // Four-dword raw buffer descriptor.
        resource[17] = 4; // Descriptor table index is the fifth user dword.
        resource[18] = 1; // Root table parameter slot.
        payload.extend_from_slice(&resource);
    }

    let mut fssm = b"FSSM".to_vec();
    fssm.extend_from_slice(&0x101u32.to_le_bytes());
    fssm.extend_from_slice(&(payload.len() as u64).to_le_bytes());
    fssm.extend_from_slice(&payload);

    // DXIL part data with one raw (kind 0x0c) FSSM native program in XDAT.
    let mut part_data = vec![0u8; 0x18];
    part_data.extend_from_slice(b"XDAT");
    part_data.extend_from_slice(&1u32.to_le_bytes());
    part_data.extend_from_slice(&0x24u32.to_le_bytes());
    let fssm_offset = 0x18 + 12 + 12;
    part_data.extend_from_slice(&0x0cu32.to_le_bytes());
    part_data.extend_from_slice(&(fssm_offset as u32).to_le_bytes());
    part_data.extend_from_slice(&(fssm.len() as u32).to_le_bytes());
    part_data.extend_from_slice(&fssm);

    // Standard DXBC container with one DXIL part. The VIctory translator
    // consumes the documented DXBC/DXIL/XDAT/FSSM hierarchy.
    let part_offset = 0x24u32;
    let total = 0x20 + 4 + 8 + part_data.len();
    let mut container = b"DXBC".to_vec();
    container.extend_from_slice(&[0; 16]);
    container.extend_from_slice(&1u16.to_le_bytes());
    container.extend_from_slice(&0u16.to_le_bytes());
    container.extend_from_slice(&(total as u32).to_le_bytes());
    container.extend_from_slice(&1u32.to_le_bytes());
    container.extend_from_slice(&part_offset.to_le_bytes());
    container.extend_from_slice(b"DXIL");
    container.extend_from_slice(&(part_data.len() as u32).to_le_bytes());
    container.extend_from_slice(&part_data);
    container
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=PHASE962_SHADER");
    println!("cargo:rerun-if-env-changed=PHASE981_WORKLOAD");
    println!("cargo:rerun-if-env-changed=PHASE102_WORKLOAD");
    println!("cargo:rerun-if-env-changed=PHASE102_VARIANT");
    println!("cargo:rerun-if-env-changed=PHASE1025_WORKLOAD");
    println!("cargo:rerun-if-env-changed=PHASE1025_VARIANT");
    println!("cargo:rerun-if-env-changed=PHASE1032A_WORKLOAD");
    println!("cargo:rerun-if-env-changed=PHASE1032A_CULL_MODE");
    println!("cargo:rerun-if-env-changed=PHASE1032A_FRUSTUM_CASE");
    println!("cargo:rerun-if-env-changed=PHASE1032A_FRUSTUM_PREDICATES");
    println!("cargo:rerun-if-env-changed=PHASE1032A_VISIBILITY_MASK");
    println!("cargo:rerun-if-env-changed=PHASE1032A_DESCRIPTOR_BASE");
    println!("cargo:rerun-if-env-changed=PHASE1032A_DESCRIPTOR_CAPACITY");
    println!("cargo:rustc-check-cfg=cfg(phase981_mesh)");
    println!("cargo:rustc-check-cfg=cfg(phase102_resource_mesh)");
    println!("cargo:rustc-check-cfg=cfg(phase1025_indexed_mesh)");
    println!("cargo:rustc-check-cfg=cfg(phase103_variable_mesh)");
    println!("cargo:rustc-check-cfg=cfg(phase1032a_group_id_mesh)");
    println!("cargo:rustc-check-cfg=cfg(phase1032a_base_0)");
    println!("cargo:rustc-check-cfg=cfg(phase1032a_base_1)");
    println!("cargo:rustc-check-cfg=cfg(phase1032a_capacity_1)");
    println!("cargo:rustc-check-cfg=cfg(phase1032a_capacity_2)");
    println!("cargo:rustc-check-cfg=cfg(phase1032a_frustum_culling)");
    println!("cargo:rustc-check-cfg=cfg(phase1032a_unconditional)");
    println!("cargo:rustc-check-cfg=cfg(phase1032a_case_inside)");
    println!("cargo:rustc-check-cfg=cfg(phase1032a_case_outside)");
    println!("cargo:rustc-check-cfg=cfg(phase1032a_case_boundary)");
    println!("cargo:rustc-link-arg-cdylib=/DELAYLOAD:victory-probe-delayed.dll");
    println!("cargo:rustc-link-arg-bin=hle-probe=/ENTRY:fixture_entry");
    println!("cargo:rustc-link-arg-bin=hle-probe=/SUBSYSTEM:CONSOLE");
    println!("cargo:rustc-link-arg-bin=hle-probe=/DEFAULTLIB:ucrt.lib");
    println!("cargo:rustc-link-arg-bin=hle-probe=/DEFAULTLIB:vcruntime.lib");
    println!("cargo:rustc-link-lib=delayimp");

    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("Cargo OUT_DIR"));
    const END: u32 = 0xBF81_0000;
    let constant = [
        0xBE85_0380,
        0xF408_0202,
        0xFA00_0000,
        0x7E02_0200,
        0x7E04_0201,
        0x7E06_0202,
        0x7E08_0203,
        0x7E00_0301,
        0xE070_0000,
        0x8002_0000,
        END,
    ];
    // SOP2 s_add_u32 s6, s0, s1; VOP1 move the result to v0.
    let integer_add = [
        0x8006_0100,
        0x7E00_0206,
        0xBE85_0380,
        0xF408_0202,
        0xFA00_0000,
        0xE070_0000,
        0x8002_0000,
        END,
    ];
    // Repository-tested VOP2 form: v_add_f32 v0, s0, v0. Load the second
    // root constant into v0, then add the first root constant to it.
    let float_add = [
        0xBE85_0380,
        0xF408_0202,
        0xFA00_0000,
        0x7E00_0201,
        0x0600_0000,
        0xE070_0000,
        0x8002_0000,
        END,
    ];
    // This branch/join sequence is also covered by the translator's direct
    // execution tests; both equality outcomes are run against the fixture.
    let branch = [
        0xBF06_0100,
        0xBF85_0002,
        0xBE82_0380,
        0xBF82_0002,
        0xBE82_0381,
        0xBF85_0000,
        0x7E00_0202,
        0xBE85_0380,
        0xF408_0202,
        0xFA00_0000,
        0xE070_0000,
        0x8002_0000,
        END,
    ];
    // v0 is the x thread id. Shift by two for a byte address and write four
    // deterministic dwords to the raw UAV.
    let thread_ids = [
        0xBE85_0380,
        0xF408_0202,
        0xFA00_0000,
        0x3402_0082,
        0xE070_1000,
        0x8002_0001,
        END,
    ];
    // In this fixture, system SGPR s5 is TGID.x. Preserve it while s5 is
    // temporarily used for the inline descriptor-table offset.
    let group_ids = [
        0xBE86_0305,
        0xBE85_0380,
        0xF408_0202,
        0xFA00_0000,
        0x7E00_0206,
        0x3402_0082,
        0xE070_1000,
        0x8002_0001,
        END,
    ];
    // Load one raw SRV dword, then store it through a second raw UAV table
    // descriptor. Descriptor offsets follow the sample's documented 8-dword
    // table-slot spacing (32-byte descriptor).
    let raw_buffer_copy = [
        0xBE85_0380,
        0xF408_0202,
        0xFA00_0000,
        0xF408_0302,
        0xFA00_0020,
        0xE030_0000,
        0x8002_0500,
        0xBF8C_3F70,
        0x7E00_0305,
        0xE070_0000,
        0x8003_0000,
        END,
    ];
    // Load element zero from a four-byte structured SRV, then write it to
    // the separate raw UAV. The SRV stride is recorded in its FSSM contract.
    let structured_copy = [
        0xBE85_0380,
        0xF408_0202,
        0xFA00_0000,
        0xF408_0302,
        0xFA00_0020,
        0x7E06_0280,
        0xE030_2000,
        0x8002_0503,
        0xBF8C_3F70,
        0x7E00_0305,
        0xE070_0000,
        0x8003_0000,
        END,
    ];

    let fixtures = [
        (
            "console_compute_fixture.dxbc",
            &constant[..],
            [1, 1, 1],
            5 << 1,
            &[(3, 0, 0)][..],
        ),
        (
            "integer_add.dxbc",
            &integer_add[..],
            [1, 1, 1],
            5 << 1,
            &[(3, 0, 0)][..],
        ),
        (
            "float_add.dxbc",
            &float_add[..],
            [1, 1, 1],
            5 << 1,
            &[(3, 0, 0)][..],
        ),
        (
            "branch.dxbc",
            &branch[..],
            [1, 1, 1],
            5 << 1,
            &[(3, 0, 0)][..],
        ),
        (
            "thread_ids.dxbc",
            &thread_ids[..],
            [4, 1, 1],
            5 << 1,
            &[(3, 0, 0)][..],
        ),
        (
            "group_ids.dxbc",
            &group_ids[..],
            [1, 1, 1],
            (5 << 1) | (1 << 7),
            &[(3, 0, 0)][..],
        ),
        (
            "raw_buffer_copy.dxbc",
            &raw_buffer_copy[..],
            [1, 1, 1],
            5 << 1,
            &[(0, 0, 0), (3, 8, 0)][..],
        ),
        (
            "structured_copy.dxbc",
            &structured_copy[..],
            [1, 1, 1],
            5 << 1,
            &[(0, 0, 4), (3, 8, 0)][..],
        ),
    ];
    let selected = std::env::var("PHASE962_SHADER").unwrap_or_else(|_| "constant".to_owned());
    let index = match selected.as_str() {
        "constant" => 0,
        "integer_add" => 1,
        "float_add" => 2,
        "branch" => 3,
        "thread_ids" => 4,
        "group_ids" => 5,
        "raw_buffer_copy" => 6,
        "structured_copy" => 7,
        _ => panic!("unknown Phase 9.6.2 shader fixture {selected}"),
    };
    let (_fixture_name, code, groups, rsrc2, resources) = fixtures[index];
    fs::write(
        out.join("console_compute_fixture.dxbc"),
        console_compute_container(code, groups, rsrc2, resources),
    )
    .expect("write documented console shader fixture");
    fs::write(
        out.join("phase97_mesh_triangle.dxbc"),
        phase97_mesh_triangle(),
    )
    .expect("write Phase 9.7 mesh fixture");
    fs::write(
        out.join("phase102_resource_mesh_triangle.dxbc"),
        phase102_resource_mesh_triangle(),
    )
    .expect("write resource-driven Phase 10.2 mesh fixture");
    fs::write(
        out.join("phase1025_indexed_mesh.dxbc"),
        phase1025_indexed_mesh(),
    )
    .expect("write indexed resource-driven Phase 10.2.5 mesh fixture");
    fs::write(
        out.join("phase103_variable_mesh.dxbc"),
        phase103_variable_mesh(),
    )
    .expect("write variable-count resource-driven Phase 10.3 mesh fixture");
    fs::write(
        out.join("phase1032a_group_id_mesh.dxbc"),
        phase1032a_group_id_mesh(),
    )
    .expect("write mesh-stage group-id fixture");
    let variant = std::env::var("PHASE102_VARIANT").unwrap_or_else(|_| "full".to_owned());
    let mut positions = vec![0u8; 32 * 16];
    let triangle: [[f32; 4]; 3] = match variant.as_str() {
        "full" | "invalid_indices" | "short_capacity" | "incompatible_binding" => [
            [-1.0, -1.0, 0.5, 1.0],
            [3.0, -1.0, 0.5, 1.0],
            [-1.0, 3.0, 0.5, 1.0],
        ],
        "small" => [
            [-0.5, -0.5, 0.5, 1.0],
            [0.5, -0.5, 0.5, 1.0],
            [0.0, 0.5, 0.5, 1.0],
        ],
        other => panic!("unknown Phase 10.2 input variant {other}"),
    };
    for (index, vertex) in triangle.iter().enumerate() {
        for (component, value) in vertex.iter().enumerate() {
            put_u32(&mut positions, index * 16 + component * 4, value.to_bits());
        }
    }
    fs::write(out.join("phase102_positions.bin"), positions)
        .expect("write application-owned resource fixture input");
    let indexed_variant = std::env::var("PHASE1025_VARIANT").unwrap_or_else(|_| "full".to_owned());
    let mut indexed_positions = vec![0u8; 32 * 16];
    let quad: [[f32; 4]; 4] = match indexed_variant.as_str() {
        "full" | "invalid_indices" | "short_capacity" | "incompatible_binding" => [
            [-1.1, -1.1, 0.5, 1.0],
            [1.1, -1.1, 0.5, 1.0],
            [-1.1, 1.1, 0.5, 1.0],
            [1.1, 1.1, 0.5, 1.0],
        ],
        "small" => [
            [-0.5, -0.5, 0.5, 1.0],
            [0.5, -0.5, 0.5, 1.0],
            [-0.5, 0.5, 0.5, 1.0],
            [0.5, 0.5, 0.5, 1.0],
        ],
        other => panic!("unknown Phase 10.2.5 input variant {other}"),
    };
    for (index, vertex) in quad.iter().enumerate() {
        for (component, value) in vertex.iter().enumerate() {
            put_u32(
                &mut indexed_positions,
                index * 16 + component * 4,
                value.to_bits(),
            );
        }
    }
    fs::write(out.join("phase1025_positions.bin"), indexed_positions)
        .expect("write application-owned indexed vertex fixture input");
    // R32_UINT values use the documented EXP_PRIM layout: three 10-bit
    // indices at bit offsets 0, 10, and 20. Triangles [0,1,2], [1,3,2]
    // tile the quad; inactive lanes remain initialized within the SRV bounds.
    let mut primitive_indices = vec![0u8; 32 * 4];
    let packed = match indexed_variant.as_str() {
        "full" | "short_capacity" | "incompatible_binding" => {
            [1u32 << 10 | 2 << 20, 1 | 3 << 10 | 2 << 20]
        }
        "small" => [1u32 << 10 | 3 << 20, 3 << 10 | 2 << 20],
        "invalid_indices" => [1u32 << 10 | 2 << 20, 1 | 4 << 10 | 2 << 20],
        _ => unreachable!(),
    };
    for (index, value) in packed.iter().enumerate() {
        put_u32(&mut primitive_indices, index * 4, *value);
    }
    fs::write(out.join("phase1025_indices.bin"), primitive_indices)
        .expect("write application-owned packed primitive fixture input");
    println!("cargo:rustc-env=PHASE1025_VARIANT={indexed_variant}");
    println!("cargo:rustc-env=PHASE102_VARIANT={variant}");
    let variable_variant = std::env::var("PHASE103_VARIANT").unwrap_or_else(|_| "large".into());
    let variable_positions: [[f32; 4]; 8] = [
        [-0.9, -0.5, 0.5, 1.0],
        [-0.1, -0.5, 0.5, 1.0],
        [-0.9, 0.5, 0.5, 1.0],
        [-0.1, 0.5, 0.5, 1.0],
        [0.1, -0.5, 0.5, 1.0],
        [0.9, -0.5, 0.5, 1.0],
        [0.1, 0.5, 0.5, 1.0],
        [0.9, 0.5, 0.5, 1.0],
    ];
    let (active_positions, active_primitives) = match variable_variant.as_str() {
        "zero" => (0u32, 0u32),
        "small" => (3, 1),
        "large" => (8, 4),
        "over_limit" => (9, 1),
        other => panic!("unknown Phase 10.3 workload variant {other}"),
    };
    let mut variable_position_bytes = vec![0u8; 32 * 16];
    for (index, vertex) in variable_positions.iter().enumerate() {
        for (component, value) in vertex.iter().enumerate() {
            put_u32(
                &mut variable_position_bytes,
                index * 16 + component * 4,
                value.to_bits(),
            );
        }
    }
    let mut variable_primitive_bytes = vec![0u8; 32 * 4];
    let primitive_words = match variable_variant.as_str() {
        "zero" => [0u32; 4],
        "small" => [1 | (2 << 10), 0, 0, 0],
        "large" => [
            1 | (2 << 20),
            1 | (3 << 10) | (2 << 20),
            4 | (5 << 10) | (6 << 20),
            5 | (7 << 10) | (6 << 20),
        ],
        "over_limit" => [1 | (2 << 20), 0, 0, 0],
        _ => unreachable!(),
    };
    for (index, value) in primitive_words.iter().enumerate() {
        put_u32(&mut variable_primitive_bytes, index * 4, *value);
    }
    put_u32(&mut variable_primitive_bytes, 30 * 4, active_positions);
    put_u32(&mut variable_primitive_bytes, 31 * 4, active_primitives);
    fs::write(out.join("phase103_positions.bin"), variable_position_bytes)
        .expect("write application-owned variable vertex buffer");
    fs::write(
        out.join("phase103_primitives.bin"),
        variable_primitive_bytes,
    )
    .expect("write application-owned variable primitive buffer");
    println!("cargo:rustc-env=PHASE103_VARIANT={variable_variant}");
    fs::write(
        out.join("phase981_pixel_constant.dxbc"),
        phase981_constant_pixel(),
    )
    .expect("write repository-authored console pixel fixture");
    if std::env::var("PHASE981_WORKLOAD").as_deref() == Ok("mesh_triangle") {
        println!("cargo:rustc-cfg=phase981_mesh");
    }
    if std::env::var("PHASE102_WORKLOAD").as_deref() == Ok("resource_mesh") {
        println!("cargo:rustc-cfg=phase102_resource_mesh");
    }
    if std::env::var("PHASE1025_WORKLOAD").as_deref() == Ok("indexed_mesh") {
        println!("cargo:rustc-cfg=phase1025_indexed_mesh");
    }
    println!("cargo:rerun-if-env-changed=PHASE103_WORKLOAD");
    println!("cargo:rerun-if-env-changed=PHASE103_VARIANT");
    if std::env::var("PHASE103_WORKLOAD").as_deref() == Ok("variable_mesh") {
        println!("cargo:rustc-cfg=phase103_variable_mesh");
    }
    if std::env::var("PHASE1032A_WORKLOAD").as_deref() == Ok("group_id") {
        println!("cargo:rustc-cfg=phase1032a_group_id_mesh");
        let frustum = std::env::var("PHASE1032A_CULL_MODE").as_deref() == Ok("frustum");
        let unconditional = std::env::var("PHASE1032A_CULL_MODE").as_deref() == Ok("unconditional");
        if unconditional {
            println!("cargo:rustc-cfg=phase1032a_unconditional");
        }
        if frustum {
            println!("cargo:rustc-cfg=phase1032a_frustum_culling");
        }
        let visibility_mask = std::env::var("PHASE1032A_VISIBILITY_MASK")
            .unwrap_or_else(|_| "3".into())
            .parse::<u32>()
            .expect("Phase 10.3.2A visibility mask is a u32");
        if visibility_mask > 3 {
            panic!("Phase 10.3.2A visibility mask must be in 0..=3");
        }
        let descriptor_base =
            std::env::var("PHASE1032A_DESCRIPTOR_BASE").unwrap_or_else(|_| "0".into());
        let descriptor_capacity =
            std::env::var("PHASE1032A_DESCRIPTOR_CAPACITY").unwrap_or_else(|_| "2".into());
        if !matches!(descriptor_base.as_str(), "0" | "1")
            || !matches!(descriptor_capacity.as_str(), "1" | "2")
        {
            panic!(
                "Phase 10.3.2A descriptor base/capacity must be in [0,1]/[1,2], got {descriptor_base}/{descriptor_capacity}"
            );
        }
        println!("cargo:rustc-cfg=phase1032a_base_{descriptor_base}");
        println!("cargo:rustc-cfg=phase1032a_capacity_{descriptor_capacity}");
        let variant = if frustum {
            let case = std::env::var("PHASE1032A_FRUSTUM_CASE")
                .unwrap_or_else(|_| "inside".into());
            let predicates = std::env::var("PHASE1032A_FRUSTUM_PREDICATES")
                .unwrap_or_else(|_| "15".into())
                .parse::<u32>()
                .expect("Phase 10.3.2A frustum predicate mask is a u32");
            if predicates > 15 {
                panic!("Phase 10.3.2A frustum predicate mask must be in 0..=15");
            }
            format!("frustum-{case}-predicates-{predicates:02x}")
        } else if unconditional {
            "unconditional".to_owned()
        } else {
            format!("flags-{:02x}", visibility_mask)
        };
        let fixture_identity = format!(
            "phase1032a-v1|{variant}|mask={visibility_mask:02x}|base={descriptor_base}|capacity={descriptor_capacity}"
        );
        println!("cargo:rustc-env=PHASE1032A_FIXTURE_ID={fixture_identity}");
        fs::write(out.join("phase1032a_fixture.identity"), &fixture_identity)
            .expect("write Phase 10.3.2A fixture identity");
        let mut meshlets: Vec<[f32; 4]> = if unconditional {
            vec![
                [-0.95, -0.5, 0.5, 1.0],
                [-0.10, -0.5, 0.5, 1.0],
                [-0.525, 0.5, 0.5, 1.0],
                [0.10, -0.5, 0.5, 1.0],
                [0.95, -0.5, 0.5, 1.0],
                [0.525, 0.5, 0.5, 1.0],
            ]
        } else { vec![
            [-0.95, -0.5, 0.5, 1.0],
            [-0.10, -0.5, 0.5, 1.0],
            [-0.525, 0.5, 0.5, 1.0],
            [
                if visibility_mask & 1 != 0 { 1.0 } else { 0.0 },
                0.0,
                0.0,
                0.0,
            ],
            [0.10, -0.5, 0.5, 1.0],
            [0.95, -0.5, 0.5, 1.0],
            [0.525, 0.5, 0.5, 1.0],
            [
                if visibility_mask & 2 != 0 { 1.0 } else { 0.0 },
                0.0,
                0.0,
                0.0,
            ],
        ]};
        if frustum {
            let case = std::env::var("PHASE1032A_FRUSTUM_CASE")
                .unwrap_or_else(|_| "inside".into());
            if !matches!(case.as_str(), "inside" | "outside" | "boundary") {
                panic!("Phase 10.3.2A frustum case must be inside/outside/boundary");
            }
            println!("cargo:rustc-cfg=phase1032a_case_{case}");
            let triangles = match case.as_str() {
                "inside" => [
                    [[-0.45, -0.5, 0.5, 1.0], [-0.05, -0.5, 0.5, 1.0], [-0.25, 0.2, 0.5, 1.0]],
                    [[0.05, -0.5, 0.5, 1.0], [0.45, -0.5, 0.5, 1.0], [0.25, 0.2, 0.5, 1.0]],
                ],
                "outside" => [
                    [[0.60, -0.5, 0.5, 1.0], [0.90, -0.5, 0.5, 1.0], [0.75, 0.2, 0.5, 1.0]],
                    [[-0.90, -0.5, 0.5, 1.0], [-0.60, -0.5, 0.5, 1.0], [-0.75, 0.2, 0.5, 1.0]],
                ],
                _ => [
                    [[0.50, -0.5, 0.5, 1.0], [0.90, -0.5, 0.5, 1.0], [0.70, 0.2, 0.5, 1.0]],
                    [[-0.90, -0.5, 0.5, 1.0], [-0.60, -0.5, 0.5, 1.0], [-0.75, 0.2, 0.5, 1.0]],
                ],
            };
            meshlets.clear();
            for triangle in triangles {
                meshlets.extend(triangle);
                let min_x = triangle.iter().map(|v| v[0]).fold(f32::INFINITY, f32::min);
                let max_x = triangle.iter().map(|v| v[0]).fold(f32::NEG_INFINITY, f32::max);
                let min_y = triangle.iter().map(|v| v[1]).fold(f32::INFINITY, f32::min);
                let max_y = triangle.iter().map(|v| v[1]).fold(f32::NEG_INFINITY, f32::max);
                let encode = |v: f32| ((v + 1.0) * 32768.0).round() as u32;
                for q in [encode(min_x), encode(max_x), encode(min_y), encode(max_y)]
                    .into_iter()
                    .chain([encode(-0.5), encode(0.5), encode(-0.5), encode(0.5)])
                {
                    meshlets.push([f32::from_bits(q), 0.0, 0.0, 0.0]);
                }
            }
        }
        let mut positions = vec![0u8; meshlets.len() * 16];
        for (index, vertex) in meshlets.iter().enumerate() {
            for (component, value) in vertex.iter().enumerate() {
                put_u32(&mut positions, index * 16 + component * 4, value.to_bits());
            }
        }
        let shader = if frustum {
            let predicates = std::env::var("PHASE1032A_FRUSTUM_PREDICATES")
                .unwrap_or_else(|_| "15".into())
                .parse::<u32>()
                .expect("Phase 10.3.2A frustum predicate mask is a u32");
            phase1032a_frustum_mesh(predicates)
        } else if unconditional {
            phase1032a_unconditional_group_id_mesh()
        } else {
            phase1032a_group_id_mesh()
        };
        fs::write(out.join("phase1032a_group_id_mesh.dxbc"), shader)
            .expect("write repository-authored mesh culling shader");
        fs::write(out.join("phase1032a_positions.bin"), positions)
            .expect("write app-owned group-selected positions");
    }
}
