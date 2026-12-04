//! Exact application-owned resource triangle fallback.
//!
//! The caller remains responsible for shader and graphics-pipeline identity
//! checks. This module resolves the one verified typed SRV from the runtime's
//! mirrored direct-indexed heap, refreshes its host shadow on the caller's
//! open command list, and records the shared Compute-to-Draw implementation.

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::{Error, Interface, Result};

use crate::descriptor::{Heap, View};
use crate::host::HostList;
use crate::object::This;

const POSITION_SRV: [u32; 10] = [2, 1, 0x1688, 0, 0, 0, 32, 0, 0, 0];
const POSITION_BYTES: u64 = 32 * 16;
const PRIMITIVE_SRV: [u32; 10] = [42, 1, 0x1688, 0, 0, 0, 32, 0, 0, 0];
const PRIMITIVE_BYTES: u64 = 32 * 4;

pub(crate) struct ResolvedInput {
    pub heaps: [ID3D12DescriptorHeap; 2],
    pub resource_index: u32,
}

pub(crate) struct ResolvedIndexedInput {
    pub heaps: [ID3D12DescriptorHeap; 2],
    pub position_index: u32,
    pub primitive_index: u32,
}

pub(crate) struct ResolvedVariableInput {
    pub heaps: [ID3D12DescriptorHeap; 2],
    pub position_index: u32,
    pub primitive_index: u32,
    pub primitive_count: u32,
}

pub(crate) struct ResolvedMeshletCullInput {
    pub heaps: [ID3D12DescriptorHeap; 2],
    pub descriptor_base: u32,
}

fn invalid(message: &'static str) -> Error {
    Error::new(windows::Win32::Foundation::E_INVALIDARG, message)
}

/// Validates the exact application SRV and causes its translated host copy to
/// be current before the compute dispatch is recorded. Any changed view,
/// non-buffer resource, or out-of-range descriptor is rejected.
pub(crate) fn resolve_input(
    view_heap: &Heap,
    sampler_heap: &Heap,
    resource_index: u32,
    list: &HostList,
) -> Result<ResolvedInput> {
    let handle = view_heap
        .handle(resource_index)
        .ok_or_else(|| invalid("resource descriptor index is outside the application heap"))?;
    let view = crate::descriptor::view(handle)
        .ok_or_else(|| invalid("application resource descriptor is unset or stale"))?;
    let resource = match &view {
        View::Shader(resource, Some(desc)) if *desc == POSITION_SRV => *resource,
        _ => {
            return Err(invalid(
                "application SRV does not match the verified typed position view",
            ));
        }
    };
    if !crate::resource::is_resource(resource as This) {
        return Err(invalid(
            "application position view names an unknown resource",
        ));
    }
    let (_, source_bytes) = crate::resource::buffer_bytes(resource as This)
        .ok_or_else(|| invalid("application position resource is not a buffer"))?;
    if source_bytes != POSITION_BYTES {
        return Err(invalid(
            "application position buffer bounds differ from the 512-byte contract",
        ));
    }
    let (address, len) = crate::descriptor::host::buffer_range(&view)
        .ok_or_else(|| invalid("application SRV is not a bounded buffer view"))?;
    if len != POSITION_BYTES {
        return Err(invalid("application SRV range is not exactly 512 bytes"));
    }

    let host_view_heap = view_heap
        .host()
        .ok_or_else(|| invalid("application view heap has no D3D12 mirror"))?;
    if host_view_heap.mirror(resource_index, handle, true).as_ref() != Some(&view) {
        return Err(invalid(
            "application SRV could not be mirrored to the D3D12 view heap",
        ));
    }
    let (shadow, copied_address, copied_len) = crate::descriptor::host::buffer_copy(&view)
        .ok_or_else(|| invalid("application position buffer has no bounded host shadow"))?;
    if copied_address != address || copied_len != len {
        return Err(invalid(
            "application position shadow range differs from its SRV",
        ));
    }
    let mirrored_resource = host_view_heap
        .kept_in(resource_index)
        .ok_or_else(|| invalid("mirrored SRV does not retain its host resource"))?;
    if mirrored_resource.as_raw() != shadow.buffer.as_raw() {
        return Err(invalid(
            "mirrored SRV and refreshed shadow refer to different buffers",
        ));
    }
    shadow.refresh(list, address, len);
    list.keep(&shadow.buffer);

    let host_sampler_heap = sampler_heap
        .host()
        .ok_or_else(|| invalid("application sampler heap has no D3D12 mirror"))?;
    Ok(ResolvedInput {
        heaps: [host_view_heap.heap.clone(), host_sampler_heap.heap.clone()],
        resource_index,
    })
}

/// Validates the exact two-SRV indexed fixture and refreshes both translated
/// resource shadows on the caller's command list. Any altered format, range,
/// descriptor index, or resource ownership is rejected before recording.
pub(crate) fn resolve_indexed_input(
    view_heap: &Heap,
    sampler_heap: &Heap,
    position_index: u32,
    primitive_index: u32,
    list: &HostList,
) -> Result<ResolvedIndexedInput> {
    if position_index != 0 || primitive_index != 1 {
        return Err(invalid("indexed fixture descriptor indices must be [0, 1]"));
    }
    let host_view_heap = view_heap
        .host()
        .ok_or_else(|| invalid("application view heap has no D3D12 mirror"))?;
    for (index, expected_desc, expected_bytes, label) in [
        (position_index, POSITION_SRV, POSITION_BYTES, "position"),
        (primitive_index, PRIMITIVE_SRV, PRIMITIVE_BYTES, "primitive"),
    ] {
        let handle = view_heap
            .handle(index)
            .ok_or_else(|| invalid("resource descriptor index is outside the application heap"))?;
        let view = crate::descriptor::view(handle)
            .ok_or_else(|| invalid("application resource descriptor is unset or stale"))?;
        let resource = match &view {
            View::Shader(resource, Some(desc)) if *desc == expected_desc => *resource,
            _ => {
                return Err(invalid(
                    "application SRV format/layout differs from indexed contract",
                ));
            }
        };
        if !crate::resource::is_resource(resource as This) {
            return Err(invalid("application indexed SRV names an unknown resource"));
        }
        let (source, source_bytes) = crate::resource::buffer_bytes(resource as This)
            .ok_or_else(|| invalid("application indexed SRV resource is not a buffer"))?;
        if source_bytes != expected_bytes {
            return Err(invalid(
                "application indexed source buffer has invalid bounds",
            ));
        }
        let (address, len) = crate::descriptor::host::buffer_range(&view)
            .ok_or_else(|| invalid("application indexed SRV is not a bounded view"))?;
        if len != expected_bytes {
            return Err(invalid(
                "application indexed SRV range differs from contract",
            ));
        }
        if label == "primitive" {
            // The registered shader reads exactly two packed 10:10:10
            // triangle words. Reject out-of-range references before issuing
            // GPU work so the generated IA index buffer cannot address past
            // the four-vertex output allocation.
            let packed_words = unsafe { std::slice::from_raw_parts(source.cast::<u32>(), 2) };
            if packed_words.iter().any(|packed| {
                (packed >> 30) != 0
                    || (0..3).any(|component| ((packed >> (component * 10)) & 0x3ff) >= 4)
            }) {
                return Err(invalid(
                    "primitive index buffer contains an invalid vertex index or reserved bits",
                ));
            }
        }
        if host_view_heap.mirror(index, handle, true).as_ref() != Some(&view) {
            return Err(invalid("application indexed SRV could not be mirrored"));
        }
        let (shadow, copied_address, copied_len) = crate::descriptor::host::buffer_copy(&view)
            .ok_or_else(|| invalid("application indexed resource has no bounded host shadow"))?;
        if copied_address != address || copied_len != len {
            return Err(invalid(
                "application indexed shadow range differs from its SRV",
            ));
        }
        let mirrored_resource = host_view_heap
            .kept_in(index)
            .ok_or_else(|| invalid("mirrored indexed SRV does not retain its host resource"))?;
        if mirrored_resource.as_raw() != shadow.buffer.as_raw() {
            return Err(invalid(
                "mirrored indexed SRV and shadow refer to different buffers",
            ));
        }
        shadow.refresh(list, address, len);
        list.keep(&shadow.buffer);
        tracing::debug!(
            index,
            label,
            bytes = len,
            "validated indexed mesh source buffer"
        );
    }
    let host_sampler_heap = sampler_heap
        .host()
        .ok_or_else(|| invalid("application sampler heap has no D3D12 mirror"))?;
    Ok(ResolvedIndexedInput {
        heaps: [host_view_heap.heap.clone(), host_sampler_heap.heap.clone()],
        position_index,
        primitive_index,
    })
}

/// Validates the exact 8-vertex/4-primitive variable fixture. The primitive
/// SRV stores four packed triangle words at elements 0..4 and its runtime
/// allocation counts at elements 30 and 31. Descriptor shadows are refreshed
/// onto the same application command list before the executor uses them.
pub(crate) fn resolve_variable_input(
    view_heap: &Heap,
    sampler_heap: &Heap,
    position_index: u32,
    primitive_index: u32,
    list: &HostList,
) -> Result<ResolvedVariableInput> {
    if position_index != 0 || primitive_index != 1 {
        return Err(invalid(
            "variable fixture descriptor indices must be [0, 1]",
        ));
    }
    let host_view_heap = view_heap
        .host()
        .ok_or_else(|| invalid("application view heap has no D3D12 mirror"))?;
    let mut primitive_source = None;
    for (index, expected_desc, expected_bytes, label) in [
        (position_index, POSITION_SRV, POSITION_BYTES, "position"),
        (primitive_index, PRIMITIVE_SRV, PRIMITIVE_BYTES, "primitive"),
    ] {
        let handle = view_heap
            .handle(index)
            .ok_or_else(|| invalid("resource descriptor index is outside the application heap"))?;
        let view = crate::descriptor::view(handle)
            .ok_or_else(|| invalid("application resource descriptor is unset or stale"))?;
        let resource = match &view {
            View::Shader(resource, Some(desc)) if *desc == expected_desc => *resource,
            _ => {
                return Err(invalid(
                    "variable fixture SRV format/layout differs from contract",
                ));
            }
        };
        if !crate::resource::is_resource(resource as This) {
            return Err(invalid("variable fixture SRV names an unknown resource"));
        }
        let (source, source_bytes) = crate::resource::buffer_bytes(resource as This)
            .ok_or_else(|| invalid("variable fixture SRV resource is not a buffer"))?;
        if source_bytes != expected_bytes {
            return Err(invalid("variable fixture source buffer has invalid bounds"));
        }
        if label == "primitive" {
            primitive_source = Some(source);
        }
        let (address, len) = crate::descriptor::host::buffer_range(&view)
            .ok_or_else(|| invalid("variable fixture SRV is not a bounded view"))?;
        if len != expected_bytes {
            return Err(invalid("variable fixture SRV range differs from contract"));
        }
        if host_view_heap.mirror(index, handle, true).as_ref() != Some(&view) {
            return Err(invalid("variable fixture SRV could not be mirrored"));
        }
        let (shadow, copied_address, copied_len) = crate::descriptor::host::buffer_copy(&view)
            .ok_or_else(|| invalid("variable fixture resource has no bounded host shadow"))?;
        if copied_address != address || copied_len != len {
            return Err(invalid("variable fixture shadow range differs from SRV"));
        }
        let mirrored_resource = host_view_heap
            .kept_in(index)
            .ok_or_else(|| invalid("mirrored variable SRV does not retain its resource"))?;
        if mirrored_resource.as_raw() != shadow.buffer.as_raw() {
            return Err(invalid("mirrored variable SRV and shadow differ"));
        }
        shadow.refresh(list, address, len);
        list.keep(&shadow.buffer);
    }
    let primitive_source = primitive_source.ok_or_else(|| invalid("primitive SRV is missing"))?;
    let primitive_words = unsafe { std::slice::from_raw_parts(primitive_source.cast::<u32>(), 32) };
    let vertex_count = primitive_words[30];
    let primitive_count = primitive_words[31];
    if vertex_count > 8 || primitive_count > 4 || (primitive_count != 0 && vertex_count < 3) {
        return Err(invalid(
            "mesh allocation counts exceed registered output limits",
        ));
    }
    for &packed in &primitive_words[..primitive_count as usize] {
        if (packed >> 30) != 0
            || (0..3).any(|component| ((packed >> (component * 10)) & 0x3ff) >= vertex_count)
        {
            return Err(invalid(
                "primitive index is outside the declared vertex count",
            ));
        }
    }
    let host_sampler_heap = sampler_heap
        .host()
        .ok_or_else(|| invalid("application sampler heap has no D3D12 mirror"))?;
    Ok(ResolvedVariableInput {
        heaps: [host_view_heap.heap.clone(), host_sampler_heap.heap.clone()],
        position_index,
        primitive_index,
        primitive_count,
    })
}

/// Resolves the two application-owned per-meshlet buffers for the bounded
/// Phase 10.3.2B fixture. Each descriptor is an R32G32B32A32_FLOAT typed SRV
/// with either four float4 records (positions + visibility flag) or eleven
/// records (positions + Q16 bounds + Q16 frustum). The contents remain GPU
/// inputs: this routine validates only descriptor/resource identity, ranges,
/// and lifetime, then refreshes the runtime shadow on the caller's list.
pub(crate) fn resolve_meshlet_cull_input(
    view_heap: &Heap,
    sampler_heap: &Heap,
    descriptor_base: u32,
    frustum: bool,
    list: &HostList,
) -> Result<ResolvedMeshletCullInput> {
    let records = if frustum { 11u64 } else { 4 };
    let expected_bytes = records * 16;
    let host_view_heap = view_heap
        .host()
        .ok_or_else(|| invalid("application view heap has no D3D12 mirror"))?;
    for offset in 0..2 {
        let index = descriptor_base
            .checked_add(offset)
            .ok_or_else(|| invalid("meshlet descriptor range overflows"))?;
        let handle = view_heap
            .handle(index)
            .ok_or_else(|| invalid("meshlet descriptor range exceeds application heap"))?;
        let view = crate::descriptor::view(handle)
            .ok_or_else(|| invalid("meshlet input descriptor is unset or stale"))?;
        let expected_view = [2, 1, 0x1688, 0, 0, 0, records as u32, 0, 0, 0];
        let resource = match &view {
            View::Shader(resource, Some(desc)) if *desc == expected_view => *resource,
            _ => {
                return Err(invalid(
                    "meshlet input is not the verified typed float4 SRV",
                ));
            }
        };
        if !crate::resource::is_resource(resource as This) {
            return Err(invalid(
                "meshlet input descriptor names an unknown resource",
            ));
        }
        let (_, source_bytes) = crate::resource::buffer_bytes(resource as This)
            .ok_or_else(|| invalid("meshlet input resource is not a buffer"))?;
        let (address, len) = crate::descriptor::host::buffer_range(&view)
            .ok_or_else(|| invalid("meshlet input SRV is not a bounded buffer view"))?;
        if source_bytes != expected_bytes || len != expected_bytes {
            return Err(invalid(
                "meshlet input byte range differs from the registered layout",
            ));
        }
        if host_view_heap.mirror(index, handle, true).as_ref() != Some(&view) {
            return Err(invalid("meshlet input SRV could not be mirrored"));
        }
        let (shadow, copied_address, copied_len) = crate::descriptor::host::buffer_copy(&view)
            .ok_or_else(|| invalid("meshlet input has no bounded host shadow"))?;
        if copied_address != address || copied_len != len {
            return Err(invalid("meshlet input shadow range differs from its SRV"));
        }
        let retained = host_view_heap
            .kept_in(index)
            .ok_or_else(|| invalid("mirrored meshlet SRV does not retain its resource"))?;
        if retained.as_raw() != shadow.buffer.as_raw() {
            return Err(invalid(
                "mirrored meshlet SRV and shadow refer to different buffers",
            ));
        }
        shadow.refresh(list, address, len);
        list.keep(&shadow.buffer);
    }
    let host_sampler_heap = sampler_heap
        .host()
        .ok_or_else(|| invalid("application sampler heap has no D3D12 mirror"))?;
    Ok(ResolvedMeshletCullInput {
        heaps: [host_view_heap.heap.clone(), host_sampler_heap.heap.clone()],
        descriptor_base,
    })
}
