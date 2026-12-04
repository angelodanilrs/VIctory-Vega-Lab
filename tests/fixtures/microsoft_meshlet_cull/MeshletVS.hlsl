// Conventional vertex-stage adapter for the MIT-licensed sample pixel shader.
// Position and lighting attributes were produced by MeshletGeometryCS.hlsl
// using the original MeshletMS.hlsl transform equations.
// Copyright (c) Microsoft. All rights reserved.
// Licensed under the MIT License (MIT). See LICENSE in this directory.
#define MESHLET_ENABLE_VEGA_IA
#include "MeshletCommon.hlsli"

struct GeneratedVertexInput
{
    float4 PositionHS : POSITION0;
    float3 PositionVS : POSITION1;
    float3 Normal : NORMAL0;
    uint MeshletIndex : COLOR0;
};

[RootSignature(ROOT_SIG)]
VertexOut main(GeneratedVertexInput input)
{
    VertexOut output;
    output.PositionHS = input.PositionHS;
    output.PositionVS = input.PositionVS;
    output.Normal = input.Normal;
    output.MeshletIndex = input.MeshletIndex;
    return output;
}
