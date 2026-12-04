//! Shared synthetic meshlet workload contract and CPU reference.
//!
//! This fixture is deliberately isolated from runtime pipeline registration.
//! Its layout is a validation format, not a guessed application shader ABI.

/// Input record consumed by the controlled synthetic meshlet workload.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct MeshletInput {
    pub rect: [f32; 4],
    pub color: [f32; 4],
    pub visible: u32,
    pub vertices: u32,
    pub primitives: u32,
    pub padding: u32,
}

/// Output vertex produced by the synthetic CPU and GPU references.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MeshletVertex {
    pub position: [f32; 4],
    pub color: [f32; 4],
}

#[derive(Default)]
pub struct MeshletCpu {
    pub vertices: Vec<MeshletVertex>,
    pub indices: Vec<u32>,
    pub visible: u32,
    pub primitives: u32,
}

/// Conservative maximum output allocation for one synthetic workload.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutputBounds {
    pub vertices: u32,
    pub indices: u32,
    pub meshlet_count: u32,
}

/// Rejects work that exceeds the validated synthetic executor's bounds and
/// computes overflow-checked output capacities before any GPU submission.
pub fn output_bounds(inputs: &[MeshletInput]) -> Result<OutputBounds, &'static str> {
    if inputs.len() > 32_768 {
        return Err("synthetic meshlet count exceeds the validated 32768 limit");
    }
    let mut vertices = 0u32;
    let mut indices = 0u32;
    for input in inputs.iter().filter(|input| input.visible != 0) {
        let count = input.vertices.clamp(3, 8);
        let primitives = input.primitives.min(count - 2).min(6);
        if primitives == 0 {
            continue;
        }
        vertices = vertices
            .checked_add(count)
            .ok_or("synthetic vertex capacity overflows u32")?;
        indices = indices
            .checked_add(
                primitives
                    .checked_mul(3)
                    .ok_or("synthetic index capacity overflows u32")?,
            )
            .ok_or("synthetic index capacity overflows u32")?;
    }
    Ok(OutputBounds {
        vertices,
        indices,
        meshlet_count: inputs.len() as u32,
    })
}

/// Deterministic reference for the synthetic GPU producer output.
pub fn cpu_reference(inputs: &[MeshletInput]) -> MeshletCpu {
    let mut out = MeshletCpu::default();
    for input in inputs
        .iter()
        .filter(|m| m.visible != 0 && m.primitives != 0)
    {
        let nverts = input.vertices.clamp(3, 8);
        let nprims = input.primitives.min(nverts - 2).min(6);
        let base = out.vertices.len() as u32;
        let [x0, y0, x1, y1] = input.rect;
        let center = [(x0 + x1) * 0.5, (y0 + y1) * 0.5];
        let shape = [
            [-1.0, -1.0],
            [0.0, -1.0],
            [1.0, -1.0],
            [1.0, 0.0],
            [1.0, 1.0],
            [0.0, 1.0],
            [-1.0, 1.0],
            [-1.0, 0.0],
        ];
        for i in 0..nverts {
            let [sx, sy] = shape[(i * 8 / nverts) as usize];
            out.vertices.push(MeshletVertex {
                position: [
                    center[0] + sx * (x1 - x0) * 0.5,
                    center[1] + sy * (y1 - y0) * 0.5,
                    0.5,
                    1.0,
                ],
                color: input.color,
            });
        }
        for i in 0..nprims {
            out.indices.extend([base, base + i + 1, base + i + 2]);
        }
        out.visible += 1;
        out.primitives += nprims;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meshlet(visible: u32, vertices: u32, primitives: u32) -> MeshletInput {
        MeshletInput {
            rect: [-1.0, -1.0, 1.0, 1.0],
            color: [1.0; 4],
            visible,
            vertices,
            primitives,
            padding: 0,
        }
    }

    #[test]
    fn output_bounds_cover_variable_geometry_and_culling() {
        let inputs = [meshlet(1, 3, 1), meshlet(1, 8, 6), meshlet(0, 8, 6)];
        assert_eq!(
            output_bounds(&inputs),
            Ok(OutputBounds {
                vertices: 11,
                indices: 21,
                meshlet_count: 3,
            })
        );
        let reference = cpu_reference(&inputs);
        assert_eq!(reference.vertices.len(), 11);
        assert_eq!(reference.indices.len(), 21);
    }

    #[test]
    fn empty_and_fully_culled_workloads_have_zero_output_capacity() {
        assert_eq!(
            output_bounds(&[]),
            Ok(OutputBounds {
                vertices: 0,
                indices: 0,
                meshlet_count: 0,
            })
        );
        assert_eq!(
            output_bounds(&[meshlet(0, 8, 6)]),
            Ok(OutputBounds {
                vertices: 0,
                indices: 0,
                meshlet_count: 1,
            })
        );
    }

    #[test]
    fn counts_are_clamped_to_the_verified_synthetic_shader_contract() {
        assert_eq!(
            output_bounds(&[meshlet(1, u32::MAX, u32::MAX)]),
            Ok(OutputBounds {
                vertices: 8,
                indices: 18,
                meshlet_count: 1,
            })
        );
    }

    #[test]
    fn no_primitives_requires_no_vertex_or_index_output() {
        assert_eq!(
            output_bounds(&[meshlet(1, 8, 0)]),
            Ok(OutputBounds {
                vertices: 0,
                indices: 0,
                meshlet_count: 1,
            })
        );
    }

    #[test]
    fn rejects_counts_beyond_the_executors_registered_capacity() {
        let input = vec![meshlet(1, 3, 1); 32_769];
        assert_eq!(
            output_bounds(&input),
            Err("synthetic meshlet count exceeds the validated 32768 limit")
        );
    }
}
