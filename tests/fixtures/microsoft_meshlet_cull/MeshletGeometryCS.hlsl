// Compute equivalent of Microsoft Meshlet Culling sample MeshletMS.hlsl.
// It consumes the sample visibility IDs written by MeshletCullCS.hlsl and
// materializes the sample's VertexOut records and triangle-list indices.
// Copyright (c) Microsoft. All rights reserved.
// Licensed under the MIT License (MIT). See LICENSE in this directory.
#include "MeshletCommon.hlsli"

#define GEOMETRY_ROOT_SIG \
    "CBV(b0), CBV(b1), CBV(b2), " \
    "SRV(t0), SRV(t1), SRV(t2), SRV(t3), SRV(t4), SRV(t5), SRV(t6), " \
    "UAV(u0), UAV(u1), UAV(u2), UAV(u3), UAV(u4)"

struct GeneratedVertex
{
    float4 PositionHS;
    float3 PositionVS;
    float3 Normal;
    uint MeshletIndex;
};

StructuredBuffer<uint> VisibleMeshlets : register(t5);
ByteAddressBuffer VisibleCount : register(t6);
RWByteAddressBuffer MeshletOffsets : register(u0);
RWByteAddressBuffer BlockOffsets : register(u1);
RWStructuredBuffer<GeneratedVertex> GeneratedVertices : register(u2);
RWStructuredBuffer<uint> GeneratedIndices : register(u3);
RWByteAddressBuffer DrawArguments : register(u4);

uint GetVertexIndex(Meshlet m, uint localIndex)
{
    localIndex += m.VertOffset;
    if (MeshInfo.IndexSize == 4)
        return UniqueVertexIndices.Load(localIndex * 4);

    uint wordOffset = localIndex & 1;
    uint byteOffset = (localIndex / 2) * 4;
    uint indexPair = UniqueVertexIndices.Load(byteOffset);
    return (indexPair >> (wordOffset * 16)) & 0xffff;
}

uint3 GetPrimitive(Meshlet m, uint primitiveIndex)
{
    uint packed = PrimitiveIndices[m.PrimOffset + primitiveIndex];
    return uint3(packed & 0x3ff, (packed >> 10) & 0x3ff, (packed >> 20) & 0x3ff);
}

[RootSignature(GEOMETRY_ROOT_SIG)]
[numthreads(64, 1, 1)]
void countMeshlets(uint3 dispatchThreadId : SV_DispatchThreadID)
{
    uint visibleCount = VisibleCount.Load(0);
    uint visibleIndex = dispatchThreadId.x;
    if (visibleIndex >= visibleCount)
        return;

    uint meshletIndex = VisibleMeshlets[visibleIndex];
    if (meshletIndex >= MeshInfo.MeshletCount)
    {
        MeshletOffsets.Store(visibleIndex * 16, 0);
        MeshletOffsets.Store(visibleIndex * 16 + 4, 0);
        return;
    }
    Meshlet meshlet = Meshlets[meshletIndex];
    MeshletOffsets.Store(visibleIndex * 16, meshlet.VertCount);
    MeshletOffsets.Store(visibleIndex * 16 + 4, meshlet.PrimCount * 3);
    MeshletOffsets.Store(visibleIndex * 16 + 8, 0);
    MeshletOffsets.Store(visibleIndex * 16 + 12, 0);
}

groupshared uint ScanVertices[256];
groupshared uint ScanIndices[256];

[RootSignature(GEOMETRY_ROOT_SIG)]
[numthreads(256, 1, 1)]
void scanLocal(uint3 dispatchThreadId : SV_DispatchThreadID,
               uint3 groupId : SV_GroupID,
               uint lane : SV_GroupIndex)
{
    uint visibleCount = VisibleCount.Load(0);
    uint meshlet = dispatchThreadId.x;
    uint vertexCount = meshlet < visibleCount ? MeshletOffsets.Load(meshlet * 16) : 0;
    uint indexCount = meshlet < visibleCount ? MeshletOffsets.Load(meshlet * 16 + 4) : 0;
    ScanVertices[lane] = vertexCount;
    ScanIndices[lane] = indexCount;
    GroupMemoryBarrierWithGroupSync();

    for (uint offset = 1; offset < 256; offset <<= 1)
    {
        uint addVertices = lane >= offset ? ScanVertices[lane - offset] : 0;
        uint addIndices = lane >= offset ? ScanIndices[lane - offset] : 0;
        GroupMemoryBarrierWithGroupSync();
        ScanVertices[lane] += addVertices;
        ScanIndices[lane] += addIndices;
        GroupMemoryBarrierWithGroupSync();
    }

    if (meshlet < visibleCount)
    {
        MeshletOffsets.Store(meshlet * 16 + 8, ScanVertices[lane] - vertexCount);
        MeshletOffsets.Store(meshlet * 16 + 12, ScanIndices[lane] - indexCount);
    }
    if (lane == 255)
    {
        uint block = groupId.x * 16;
        BlockOffsets.Store(block, ScanVertices[lane]);
        BlockOffsets.Store(block + 4, ScanIndices[lane]);
    }
}

groupshared uint ScanBlockVertices[128];
groupshared uint ScanBlockIndices[128];

[RootSignature(GEOMETRY_ROOT_SIG)]
[numthreads(128, 1, 1)]
void scanBlocks(uint lane : SV_GroupIndex)
{
    uint visibleCount = VisibleCount.Load(0);
    uint blockCount = (visibleCount + 255) / 256;
    uint block = lane * 16;
    ScanBlockVertices[lane] = lane < blockCount ? BlockOffsets.Load(block) : 0;
    ScanBlockIndices[lane] = lane < blockCount ? BlockOffsets.Load(block + 4) : 0;
    GroupMemoryBarrierWithGroupSync();

    for (uint offset = 1; offset < 128; offset <<= 1)
    {
        uint addVertices = lane >= offset ? ScanBlockVertices[lane - offset] : 0;
        uint addIndices = lane >= offset ? ScanBlockIndices[lane - offset] : 0;
        GroupMemoryBarrierWithGroupSync();
        ScanBlockVertices[lane] += addVertices;
        ScanBlockIndices[lane] += addIndices;
        GroupMemoryBarrierWithGroupSync();
    }

    if (lane < blockCount)
    {
        BlockOffsets.Store(lane * 16 + 8, ScanBlockVertices[lane] - BlockOffsets.Load(lane * 16));
        BlockOffsets.Store(lane * 16 + 12, ScanBlockIndices[lane] - BlockOffsets.Load(lane * 16 + 4));
    }
    if (lane == 127)
    {
        uint indexCount = ScanBlockIndices[lane];
        DrawArguments.Store(0, indexCount);
        DrawArguments.Store(4, 1);
        DrawArguments.Store(8, 0);
        DrawArguments.Store(12, 0);
        DrawArguments.Store(16, 0);
    }
}

[RootSignature(GEOMETRY_ROOT_SIG)]
[numthreads(64, 1, 1)]
void scatter(uint3 dispatchThreadId : SV_DispatchThreadID)
{
    uint visibleCount = VisibleCount.Load(0);
    uint visibleIndex = dispatchThreadId.x;
    if (visibleIndex >= visibleCount)
        return;

    uint meshletIndex = VisibleMeshlets[visibleIndex];
    if (meshletIndex >= MeshInfo.MeshletCount)
        return;
    Meshlet meshlet = Meshlets[meshletIndex];
    uint vertexCount = MeshletOffsets.Load(visibleIndex * 16);
    uint indexCount = MeshletOffsets.Load(visibleIndex * 16 + 4);
    uint block = visibleIndex / 256;
    uint vertexBase = MeshletOffsets.Load(visibleIndex * 16 + 8) + BlockOffsets.Load(block * 16 + 8);
    uint indexBase = MeshletOffsets.Load(visibleIndex * 16 + 12) + BlockOffsets.Load(block * 16 + 12);

    for (uint localVertex = 0; localVertex < vertexCount; ++localVertex)
    {
        uint sourceIndex = GetVertexIndex(meshlet, localVertex);
        Vertex source = Vertices[sourceIndex];
        float4 positionWS = mul(float4(source.Position, 1), Instance.World);

        GeneratedVertex outputVertex;
        outputVertex.PositionVS = mul(positionWS, Constants.View).xyz;
        outputVertex.PositionHS = mul(positionWS, Constants.ViewProj);
        outputVertex.Normal = mul(float4(source.Normal, 0), Instance.WorldInvTrans).xyz;
        outputVertex.MeshletIndex = meshletIndex;
        GeneratedVertices[vertexBase + localVertex] = outputVertex;
    }

    uint primitiveCount = indexCount / 3;
    for (uint primitive = 0; primitive < primitiveCount; ++primitive)
    {
        uint3 local = GetPrimitive(meshlet, primitive);
        uint outputIndex = indexBase + primitive * 3;
        GeneratedIndices[outputIndex] = vertexBase + local.x;
        GeneratedIndices[outputIndex + 1] = vertexBase + local.y;
        GeneratedIndices[outputIndex + 2] = vertexBase + local.z;
    }
}

// Preserved Phase 8.3.4 implementation for controlled A/B benchmarking and
// small inputs where the scan/dispatch setup cost can dominate. It shares the
// verified sample resource contract and output ABI with the parallel path.
[RootSignature(GEOMETRY_ROOT_SIG)]
[numthreads(1, 1, 1)]
void generateSerial(uint3 dispatchThreadId : SV_DispatchThreadID)
{
    if (dispatchThreadId.x != 0)
        return;

    uint visibleCount = VisibleCount.Load(0);
    uint vertexCursor = 0;
    uint indexCursor = 0;
    for (uint visibleIndex = 0; visibleIndex < visibleCount; ++visibleIndex)
    {
        uint meshletIndex = VisibleMeshlets[visibleIndex];
        if (meshletIndex >= MeshInfo.MeshletCount)
            continue;
        Meshlet meshlet = Meshlets[meshletIndex];
        uint vertexBase = vertexCursor;
        for (uint localVertex = 0; localVertex < meshlet.VertCount; ++localVertex)
        {
            uint sourceIndex = GetVertexIndex(meshlet, localVertex);
            Vertex source = Vertices[sourceIndex];
            float4 positionWS = mul(float4(source.Position, 1), Instance.World);
            GeneratedVertex outputVertex;
            outputVertex.PositionVS = mul(positionWS, Constants.View).xyz;
            outputVertex.PositionHS = mul(positionWS, Constants.ViewProj);
            outputVertex.Normal = mul(float4(source.Normal, 0), Instance.WorldInvTrans).xyz;
            outputVertex.MeshletIndex = meshletIndex;
            GeneratedVertices[vertexCursor++] = outputVertex;
        }
        for (uint primitive = 0; primitive < meshlet.PrimCount; ++primitive)
        {
            uint3 local = GetPrimitive(meshlet, primitive);
            GeneratedIndices[indexCursor++] = vertexBase + local.x;
            GeneratedIndices[indexCursor++] = vertexBase + local.y;
            GeneratedIndices[indexCursor++] = vertexBase + local.z;
        }
    }
    DrawArguments.Store(0, indexCursor);
    DrawArguments.Store(4, 1);
    DrawArguments.Store(8, 0);
    DrawArguments.Store(12, 0);
    DrawArguments.Store(16, 0);
}
