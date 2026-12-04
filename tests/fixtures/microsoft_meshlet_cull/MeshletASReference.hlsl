// WARP reference-only amplification shader for larger validation fixtures.
// It applies the Microsoft sample's exact visibility predicate and stable
// ascending-ID payload contract, but uses a group-wide scan instead of the
// sample's WavePrefixCountBits/ WaveActiveCountBits assumptions.
// Copyright (c) Microsoft. All rights reserved.
// Licensed under the MIT License (MIT). See LICENSE in this directory.
#include "MeshletCommon.hlsli"

groupshared Payload s_Payload;
groupshared uint s_Prefix[AS_GROUP_SIZE];

bool IsVisible(CullData c, float4x4 world, float scale, float3 viewPos)
{
    if ((Instance.Flags & CULL_FLAG) == 0)
        return true;

    float4 center = mul(float4(c.BoundingSphere.xyz, 1), world);
    float radius = c.BoundingSphere.w * scale;
    for (int i = 0; i < 6; ++i)
        if (dot(center, Constants.Planes[i]) < -radius)
            return false;

    if (IsConeDegenerate(c))
        return true;

    float4 normalCone = UnpackCone(c.NormalCone);
    float3 axis = normalize(mul(float4(normalCone.xyz, 0), world)).xyz;
    float3 apex = center.xyz - axis * c.ApexOffset * scale;
    float3 view = normalize(viewPos - apex);
    return dot(view, -axis) <= normalCone.w;
}

[RootSignature(ROOT_SIG)]
[NumThreads(AS_GROUP_SIZE, 1, 1)]
void main(uint gtid : SV_GroupThreadID, uint dtid : SV_DispatchThreadID)
{
    bool visible = dtid < MeshInfo.MeshletCount &&
        IsVisible(MeshletCullData[dtid], Instance.World, Instance.Scale, Constants.CullViewPosition);
    s_Prefix[gtid] = visible ? 1 : 0;
    GroupMemoryBarrierWithGroupSync();

    for (uint offset = 1; offset < AS_GROUP_SIZE; offset <<= 1)
    {
        uint add = gtid >= offset ? s_Prefix[gtid - offset] : 0;
        GroupMemoryBarrierWithGroupSync();
        s_Prefix[gtid] += add;
        GroupMemoryBarrierWithGroupSync();
    }

    if (visible)
        s_Payload.MeshletIndices[s_Prefix[gtid] - 1] = dtid;
    GroupMemoryBarrierWithGroupSync();
    DispatchMesh(s_Prefix[AS_GROUP_SIZE - 1], 1, 1, s_Payload);
}
