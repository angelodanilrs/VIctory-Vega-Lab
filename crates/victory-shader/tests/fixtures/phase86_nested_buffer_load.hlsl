// Standalone DXC repro for the per-lane structured-buffer selection pattern.
// It uses D3D12 ResourceDescriptorHeap directly and does not pass through the
// VIctory shader translator. Descriptor indices: first SRV 0, second SRV 1,
// raw UAV 2. Run with VARIANT=0 for the nested-branch reproducer.

[numthreads(32, 1, 1)]
void main(uint3 dispatchThreadID : SV_DispatchThreadID)
{
    const uint lane = dispatchThreadID.x;
    RWByteAddressBuffer output = ResourceDescriptorHeap[2];

#if VARIANT == 0
    if (lane < 16)
    {
        StructuredBuffer<uint> selected = ResourceDescriptorHeap[0];
        output.Store(lane * 4, selected[lane]);
    }
    else if (lane < 24)
    {
        StructuredBuffer<uint> selected = ResourceDescriptorHeap[1];
        output.Store(lane * 4, selected[lane]);
    }
#elif VARIANT == 1
    if (lane < 16)
    {
        StructuredBuffer<uint> selected = ResourceDescriptorHeap[0];
        output.Store(lane * 4, selected[lane]);
    }
    if (lane >= 16 && lane < 24)
    {
        StructuredBuffer<uint> selected = ResourceDescriptorHeap[1];
        output.Store(lane * 4, selected[lane]);
    }
#elif VARIANT == 2
    uint descriptorIndex = 0;
    bool active = false;
    if (lane < 16)
    {
        descriptorIndex = 0;
        active = true;
    }
    else if (lane < 24)
    {
        descriptorIndex = 1;
        active = true;
    }
    if (active)
    {
        StructuredBuffer<uint> selected =
            ResourceDescriptorHeap[NonUniformResourceIndex(descriptorIndex)];
        output.Store(lane * 4, selected[lane]);
    }
#elif VARIANT == 3
    if (lane < 24)
    {
        const uint descriptorIndex = lane < 16 ? 0 : 1;
        StructuredBuffer<uint> selected =
            ResourceDescriptorHeap[NonUniformResourceIndex(descriptorIndex)];
        output.Store(lane * 4, selected[lane]);
    }
#elif VARIANT == 4
    if (lane < 32)
    {
        StructuredBuffer<uint> selected = ResourceDescriptorHeap[0];
        output.Store(lane * 4, selected[lane]);
    }
#elif VARIANT == 5
    if (lane < 16)
    {
        ByteAddressBuffer selected = ResourceDescriptorHeap[0];
        output.Store(lane * 4, selected.Load(lane * 4));
    }
    else if (lane < 24)
    {
        ByteAddressBuffer selected = ResourceDescriptorHeap[1];
        output.Store(lane * 4, selected.Load(lane * 4));
    }
#elif VARIANT == 6
    uint descriptorIndex = 0;
    bool active = false;
    if (lane < 16)
    {
        descriptorIndex = 0;
        active = true;
    }
    else if (lane < 24)
    {
        descriptorIndex = 1;
        active = true;
    }
    if (active)
    {
        ByteAddressBuffer selected =
            ResourceDescriptorHeap[NonUniformResourceIndex(descriptorIndex)];
        output.Store(lane * 4, selected.Load(lane * 4));
    }
#elif VARIANT == 7
    if (lane < 24)
    {
        const uint descriptorIndex = lane < 16 ? 0 : 1;
        ByteAddressBuffer selected =
            ResourceDescriptorHeap[NonUniformResourceIndex(descriptorIndex)];
        output.Store(lane * 4, selected.Load(lane * 4));
    }
#elif VARIANT == 8
    if (lane < 16)
    {
        ByteAddressBuffer selected = ResourceDescriptorHeap[0];
        const float value = selected.Load<float>(lane * 4);
        output.Store(lane * 4, asuint(value));
    }
    else if (lane < 24)
    {
        ByteAddressBuffer selected = ResourceDescriptorHeap[1];
        const float value = selected.Load<float>(lane * 4);
        output.Store(lane * 4, asuint(value));
    }
#else
#error Unsupported VARIANT
#endif
}
