// Compute adaptation of the Microsoft Meshlet Culling sample's IsVisible
// predicate. The predicate is retained from the MIT-licensed sample shader;
// the two kernels replace AS visibility dispatch with flags plus stable compaction.
// Copyright (c) Microsoft. All rights reserved.
// Licensed under the MIT License (MIT). See LICENSE in this directory.
#include "MeshletCommon.hlsli"

#define CS_ROOT_SIG \
    "CBV(b0), CBV(b1), CBV(b2), " \
    "SRV(t0), SRV(t1), SRV(t2), SRV(t3), SRV(t4), " \
    "UAV(u0), UAV(u1), UAV(u2)"

RWStructuredBuffer<uint> VisibilityFlags : register(u0);
RWStructuredBuffer<uint> VisibleMeshlets  : register(u1);
RWByteAddressBuffer VisibleCount         : register(u2);

bool IsVisible(CullData c, float4x4 world, float scale, float3 viewPos)
{
    if ((Instance.Flags & CULL_FLAG) == 0)
        return true;

    // Keep the sample's six-plane transformed bounding-sphere test.
    float4 center = mul(float4(c.BoundingSphere.xyz, 1), world);
    float radius = c.BoundingSphere.w * scale;
    for (int i = 0; i < 6; ++i)
    {
        if (dot(center, Constants.Planes[i]) < -radius)
            return false;
    }

    // Keep the sample's packed normal-cone decoding and apex/view test.
    if (IsConeDegenerate(c))
        return true;

    float4 normalCone = UnpackCone(c.NormalCone);
    float3 axis = normalize(mul(float4(normalCone.xyz, 0), world)).xyz;
    float3 apex = center.xyz - axis * c.ApexOffset * scale;
    float3 view = normalize(viewPos - apex);
    if (dot(view, -axis) > normalCone.w)
        return false;

    return true;
}

[RootSignature(CS_ROOT_SIG)]
[numthreads(64, 1, 1)]
void classify(uint3 dispatchThreadId : SV_DispatchThreadID)
{
    uint meshlet = dispatchThreadId.x;
    if (meshlet >= MeshInfo.MeshletCount)
        return;

    bool visible = IsVisible(
        MeshletCullData[meshlet],
        Instance.World,
        Instance.Scale,
        Constants.CullViewPosition);
    VisibilityFlags[meshlet] = visible ? 1 : 0;
}

// The first supported subset prioritizes stable sample ordering and small
// deterministic captures. This one-thread scan is intentionally bounded to the
// harness fixtures; a hierarchical prefix scan is the next scaling step.
[RootSignature(CS_ROOT_SIG)]
[numthreads(1, 1, 1)]
void compact(uint3 dispatchThreadId : SV_DispatchThreadID)
{
    if (dispatchThreadId.x != 0)
        return;

    uint visibleCount = 0;
    for (uint meshlet = 0; meshlet < MeshInfo.MeshletCount; ++meshlet)
    {
        if (VisibilityFlags[meshlet] != 0)
            VisibleMeshlets[visibleCount++] = meshlet;
    }
    VisibleCount.Store(0, visibleCount);
}
