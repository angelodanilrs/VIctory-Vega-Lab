#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <d3d12.h>
#include <dxgi1_6.h>
#include <d3dcompiler.h>
#include <wrl/client.h>

#include <array>
#include <chrono>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <iterator>
#include <stdexcept>
#include <string>
#include <vector>

#pragma comment(lib, "d3d12.lib")
#pragma comment(lib, "dxgi.lib")
#pragma comment(lib, "d3dcompiler.lib")
#pragma comment(lib, "dxguid.lib")

using Microsoft::WRL::ComPtr;

namespace {

constexpr UINT kVendorAmd = 0x1002;
constexpr UINT kDeviceCezanne = 0x1638;
constexpr UINT kWidth = 64;
constexpr UINT kHeight = 64;
constexpr UINT kVertexCount = 3;
constexpr UINT kVertexStride = 7 * sizeof(float);
constexpr UINT kQueryCount = 4;

struct Vertex {
    float position[3];
    float color[4];
};
static_assert(sizeof(Vertex) == kVertexStride);

const std::array<Vertex, kVertexCount> kExpectedVertices{{
    {{-0.75f, -0.75f, 0.5f}, {1.0f, 0.0f, 0.0f, 1.0f}},
    {{ 0.00f,  0.75f, 0.5f}, {1.0f, 0.0f, 0.0f, 1.0f}},
    {{ 0.75f, -0.75f, 0.5f}, {1.0f, 0.0f, 0.0f, 1.0f}},
}};

void check(HRESULT hr, const char* what) {
    if (FAILED(hr)) {
        char message[256]{};
        std::snprintf(message, sizeof(message), "%s failed: HRESULT 0x%08lX", what,
            static_cast<unsigned long>(hr));
        throw std::runtime_error(message);
    }
}

void printLuid(const LUID& luid) {
    std::printf("%08lX:%08lX", static_cast<unsigned long>(luid.HighPart),
        static_cast<unsigned long>(luid.LowPart));
}

std::string utf8(const wchar_t* text) {
    const int size = WideCharToMultiByte(CP_UTF8, 0, text, -1, nullptr, 0, nullptr, nullptr);
    if (size <= 1) return {};
    std::string result(static_cast<size_t>(size), '\0');
    WideCharToMultiByte(CP_UTF8, 0, text, -1, result.data(), size, nullptr, nullptr);
    result.resize(static_cast<size_t>(size - 1));
    return result;
}

ComPtr<ID3DBlob> compileShader(const char* source, const char* entry, const char* target) {
    ComPtr<ID3DBlob> bytecode, errors;
    const HRESULT hr = D3DCompile(source, std::strlen(source), nullptr, nullptr, nullptr,
        entry, target, D3DCOMPILE_ENABLE_STRICTNESS, 0, &bytecode, &errors);
    if (FAILED(hr)) {
        if (errors) std::fprintf(stderr, "%s\n", static_cast<const char*>(errors->GetBufferPointer()));
        check(hr, "D3DCompile");
    }
    return bytecode;
}

ComPtr<ID3D12Resource> makeBuffer(ID3D12Device* device, UINT64 bytes,
    D3D12_HEAP_TYPE heapType, D3D12_RESOURCE_FLAGS flags,
    D3D12_RESOURCE_STATES state) {
    D3D12_HEAP_PROPERTIES heap{};
    heap.Type = heapType;
    heap.CreationNodeMask = 1;
    heap.VisibleNodeMask = 1;
    D3D12_RESOURCE_DESC desc{};
    desc.Dimension = D3D12_RESOURCE_DIMENSION_BUFFER;
    desc.Width = bytes;
    desc.Height = 1;
    desc.DepthOrArraySize = 1;
    desc.MipLevels = 1;
    desc.SampleDesc.Count = 1;
    desc.Layout = D3D12_TEXTURE_LAYOUT_ROW_MAJOR;
    desc.Flags = flags;
    ComPtr<ID3D12Resource> result;
    check(device->CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state,
        nullptr, IID_PPV_ARGS(&result)), "Create buffer");
    return result;
}

ComPtr<ID3D12RootSignature> makeRootSignature(ID3D12Device* device,
    const D3D12_ROOT_SIGNATURE_DESC& desc) {
    ComPtr<ID3DBlob> blob, errors;
    check(D3D12SerializeRootSignature(&desc, D3D_ROOT_SIGNATURE_VERSION_1,
        &blob, &errors), "Serialize root signature");
    ComPtr<ID3D12RootSignature> root;
    check(device->CreateRootSignature(0, blob->GetBufferPointer(), blob->GetBufferSize(),
        IID_PPV_ARGS(&root)), "Create root signature");
    return root;
}

struct Adapter {
    ComPtr<IDXGIAdapter1> dxgi;
    ComPtr<ID3D12Device> device;
    DXGI_ADAPTER_DESC1 desc{};
};

Adapter selectVegaAdapter(IDXGIFactory6* factory) {
    std::vector<Adapter> matches;
    for (UINT i = 0;; ++i) {
        ComPtr<IDXGIAdapter1> adapter;
        const HRESULT enumHr = factory->EnumAdapters1(i, &adapter);
        if (enumHr == DXGI_ERROR_NOT_FOUND) break;
        check(enumHr, "EnumAdapters1");
        DXGI_ADAPTER_DESC1 desc{};
        check(adapter->GetDesc1(&desc), "GetDesc1");
        if (desc.VendorId != kVendorAmd || desc.DeviceId != kDeviceCezanne ||
            (desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE)) continue;
        Adapter candidate;
        candidate.dxgi = adapter;
        candidate.desc = desc;
        const HRESULT createHr = D3D12CreateDevice(adapter.Get(), D3D_FEATURE_LEVEL_12_1,
            IID_PPV_ARGS(&candidate.device));
        const auto description = utf8(desc.Description);
        std::printf("PCI match: %s vendor=%04X device=%04X LUID=", description.c_str(),
            desc.VendorId, desc.DeviceId);
        printLuid(desc.AdapterLuid);
        if (SUCCEEDED(createHr)) {
            std::puts(" D3D12 device creation succeeded");
            matches.push_back(std::move(candidate));
        } else {
            std::printf(" D3D12 device creation failed: 0x%08lX\n",
                static_cast<unsigned long>(createHr));
        }
    }
    if (matches.empty()) throw std::runtime_error("No D3D12 adapter with PCI ID 1002:1638 was found");

    // Enumerate all exact PCI matches above, then select the first usable
    // hardware match in DXGI enumeration order. The chosen LUID is printed.
    Adapter selected = std::move(matches.front());
    const auto selectedName = utf8(selected.desc.Description);
    std::printf("Selected adapter: %s PCI=%04X:%04X LUID=", selectedName.c_str(),
        selected.desc.VendorId, selected.desc.DeviceId);
    printLuid(selected.desc.AdapterLuid);
    std::puts(" (first D3D12-capable exact PCI match in DXGI enumeration order)");
    return selected;
}

void run() {
    ComPtr<IDXGIFactory6> factory;
    check(CreateDXGIFactory2(0, IID_PPV_ARGS(&factory)), "CreateDXGIFactory2");
    Adapter adapter = selectVegaAdapter(factory.Get());
    ID3D12Device* device = adapter.device.Get();
    D3D12_FEATURE_DATA_SHADER_MODEL shaderModel{D3D_SHADER_MODEL_6_7};
    const HRESULT shaderHr = device->CheckFeatureSupport(D3D12_FEATURE_SHADER_MODEL,
        &shaderModel, sizeof(shaderModel));
    if (FAILED(shaderHr)) check(shaderHr, "CheckFeatureSupport(SHADER_MODEL)");
    std::printf("Verified device feature level: 12_1 minimum; highest queried Shader Model: %u.%u\n",
        static_cast<unsigned>(shaderModel.HighestShaderModel) >> 4,
        static_cast<unsigned>(shaderModel.HighestShaderModel) & 0xF);

    D3D12_FEATURE_DATA_D3D12_OPTIONS7 options7{};
    const HRESULT meshHr = device->CheckFeatureSupport(D3D12_FEATURE_D3D12_OPTIONS7,
        &options7, sizeof(options7));
    std::printf("Mesh Shader capability query: ");
    if (SUCCEEDED(meshHr)) {
        std::printf("tier %u (this test does not use it)\n", static_cast<unsigned>(options7.MeshShaderTier));
    } else {
        std::printf("failed 0x%08lX (this test does not use it)\n", static_cast<unsigned long>(meshHr));
    }

    ComPtr<IDXGIAdapter3> adapter3;
    if (SUCCEEDED(adapter.dxgi.As(&adapter3))) {
        DXGI_QUERY_VIDEO_MEMORY_INFO local{}, nonlocal{};
        if (SUCCEEDED(adapter3->QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &local)))
            std::printf("DXGI local budget/current usage: %.2f / %.2f MiB\n",
                local.Budget / 1048576.0, local.CurrentUsage / 1048576.0);
        if (SUCCEEDED(adapter3->QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL, &nonlocal)))
            std::printf("DXGI non-local budget/current usage: %.2f / %.2f MiB\n",
                nonlocal.Budget / 1048576.0, nonlocal.CurrentUsage / 1048576.0);
    }

    ComPtr<ID3D12CommandQueue> queue;
    D3D12_COMMAND_QUEUE_DESC queueDesc{};
    queueDesc.Type = D3D12_COMMAND_LIST_TYPE_DIRECT;
    check(device->CreateCommandQueue(&queueDesc, IID_PPV_ARGS(&queue)), "CreateCommandQueue");
    ComPtr<ID3D12CommandAllocator> allocator;
    check(device->CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT,
        IID_PPV_ARGS(&allocator)), "CreateCommandAllocator");
    ComPtr<ID3D12GraphicsCommandList> list;
    check(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, allocator.Get(), nullptr,
        IID_PPV_ARGS(&list)), "CreateCommandList");

    // Compute writes a packed [float3 position, float4 color] vertex record.
    const char* csSource = R"(
        struct Vertex { float3 position; float4 color; };
        RWStructuredBuffer<Vertex> outputVertices : register(u0);
        [numthreads(3, 1, 1)]
        void CSMain(uint3 tid : SV_DispatchThreadID) {
            const float2 p[3] = { float2(-0.75, -0.75), float2(0.0, 0.75), float2(0.75, -0.75) };
            Vertex v;
            v.position = float3(p[tid.x], 0.5);
            v.color = float4(1.0, 0.0, 0.0, 1.0);
            outputVertices[tid.x] = v;
        }
    )";
    const char* vsSource = R"(
        struct VSIn { float3 position : POSITION; float4 color : COLOR; };
        struct VSOut { float4 position : SV_Position; float4 color : COLOR; };
        VSOut VSMain(VSIn input) {
            VSOut output;
            output.position = float4(input.position, 1.0);
            output.color = input.color;
            return output;
        }
    )";
    const char* psSource = R"(
        float4 PSMain(float4 position : SV_Position, float4 color : COLOR) : SV_Target {
            return color;
        }
    )";
    auto cs = compileShader(csSource, "CSMain", "cs_5_1");
    auto vs = compileShader(vsSource, "VSMain", "vs_5_1");
    auto ps = compileShader(psSource, "PSMain", "ps_5_1");

    auto vertices = makeBuffer(device, sizeof(Vertex) * kVertexCount, D3D12_HEAP_TYPE_DEFAULT,
        D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
    auto vertexReadback = makeBuffer(device, sizeof(Vertex) * kVertexCount, D3D12_HEAP_TYPE_READBACK,
        D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
    D3D12_DESCRIPTOR_HEAP_DESC heapDesc{};
    heapDesc.Type = D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV;
    heapDesc.NumDescriptors = 1;
    heapDesc.Flags = D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE;
    ComPtr<ID3D12DescriptorHeap> descriptors;
    check(device->CreateDescriptorHeap(&heapDesc, IID_PPV_ARGS(&descriptors)), "CreateDescriptorHeap");
    D3D12_UNORDERED_ACCESS_VIEW_DESC uav{};
    uav.ViewDimension = D3D12_UAV_DIMENSION_BUFFER;
    uav.Format = DXGI_FORMAT_UNKNOWN;
    uav.Buffer.NumElements = kVertexCount;
    uav.Buffer.StructureByteStride = kVertexStride;
    device->CreateUnorderedAccessView(vertices.Get(), nullptr, &uav, descriptors->GetCPUDescriptorHandleForHeapStart());

    D3D12_DESCRIPTOR_RANGE range{};
    range.RangeType = D3D12_DESCRIPTOR_RANGE_TYPE_UAV;
    range.NumDescriptors = 1;
    range.BaseShaderRegister = 0;
    range.OffsetInDescriptorsFromTableStart = D3D12_DESCRIPTOR_RANGE_OFFSET_APPEND;
    D3D12_ROOT_PARAMETER computeParameter{};
    computeParameter.ParameterType = D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE;
    computeParameter.DescriptorTable.NumDescriptorRanges = 1;
    computeParameter.DescriptorTable.pDescriptorRanges = &range;
    computeParameter.ShaderVisibility = D3D12_SHADER_VISIBILITY_ALL;
    D3D12_ROOT_SIGNATURE_DESC computeRootDesc{};
    computeRootDesc.NumParameters = 1;
    computeRootDesc.pParameters = &computeParameter;
    auto computeRoot = makeRootSignature(device, computeRootDesc);

    D3D12_COMPUTE_PIPELINE_STATE_DESC computePsoDesc{};
    computePsoDesc.pRootSignature = computeRoot.Get();
    computePsoDesc.CS = {cs->GetBufferPointer(), cs->GetBufferSize()};
    ComPtr<ID3D12PipelineState> computePso;
    check(device->CreateComputePipelineState(&computePsoDesc, IID_PPV_ARGS(&computePso)),
        "CreateComputePipelineState");

    D3D12_ROOT_SIGNATURE_DESC graphicsRootDesc{};
    graphicsRootDesc.Flags = D3D12_ROOT_SIGNATURE_FLAG_ALLOW_INPUT_ASSEMBLER_INPUT_LAYOUT;
    auto graphicsRoot = makeRootSignature(device, graphicsRootDesc);
    D3D12_INPUT_ELEMENT_DESC inputLayout[] = {
        {"POSITION", 0, DXGI_FORMAT_R32G32B32_FLOAT, 0, 0, D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA, 0},
        {"COLOR", 0, DXGI_FORMAT_R32G32B32A32_FLOAT, 0, 12, D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA, 0},
    };
    D3D12_GRAPHICS_PIPELINE_STATE_DESC graphicsPsoDesc{};
    graphicsPsoDesc.pRootSignature = graphicsRoot.Get();
    graphicsPsoDesc.VS = {vs->GetBufferPointer(), vs->GetBufferSize()};
    graphicsPsoDesc.PS = {ps->GetBufferPointer(), ps->GetBufferSize()};
    graphicsPsoDesc.InputLayout = {inputLayout, static_cast<UINT>(std::size(inputLayout))};
    graphicsPsoDesc.PrimitiveTopologyType = D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE;
    graphicsPsoDesc.NumRenderTargets = 1;
    graphicsPsoDesc.RTVFormats[0] = DXGI_FORMAT_R8G8B8A8_UNORM;
    graphicsPsoDesc.SampleDesc.Count = 1;
    graphicsPsoDesc.SampleMask = UINT_MAX;
    graphicsPsoDesc.RasterizerState.FillMode = D3D12_FILL_MODE_SOLID;
    graphicsPsoDesc.RasterizerState.CullMode = D3D12_CULL_MODE_NONE;
    graphicsPsoDesc.RasterizerState.DepthClipEnable = TRUE;
    graphicsPsoDesc.BlendState.AlphaToCoverageEnable = FALSE;
    graphicsPsoDesc.BlendState.IndependentBlendEnable = FALSE;
    auto& blend = graphicsPsoDesc.BlendState.RenderTarget[0];
    blend.BlendEnable = FALSE;
    blend.LogicOpEnable = FALSE;
    blend.SrcBlend = D3D12_BLEND_ONE;
    blend.DestBlend = D3D12_BLEND_ZERO;
    blend.BlendOp = D3D12_BLEND_OP_ADD;
    blend.SrcBlendAlpha = D3D12_BLEND_ONE;
    blend.DestBlendAlpha = D3D12_BLEND_ZERO;
    blend.BlendOpAlpha = D3D12_BLEND_OP_ADD;
    blend.LogicOp = D3D12_LOGIC_OP_NOOP;
    blend.RenderTargetWriteMask = D3D12_COLOR_WRITE_ENABLE_ALL;
    ComPtr<ID3D12PipelineState> graphicsPso;
    check(device->CreateGraphicsPipelineState(&graphicsPsoDesc, IID_PPV_ARGS(&graphicsPso)),
        "CreateGraphicsPipelineState");

    D3D12_RESOURCE_DESC textureDesc{};
    textureDesc.Dimension = D3D12_RESOURCE_DIMENSION_TEXTURE2D;
    textureDesc.Width = kWidth;
    textureDesc.Height = kHeight;
    textureDesc.DepthOrArraySize = 1;
    textureDesc.MipLevels = 1;
    textureDesc.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
    textureDesc.SampleDesc.Count = 1;
    textureDesc.Layout = D3D12_TEXTURE_LAYOUT_UNKNOWN;
    textureDesc.Flags = D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET;
    D3D12_HEAP_PROPERTIES defaultHeap{};
    defaultHeap.Type = D3D12_HEAP_TYPE_DEFAULT;
    defaultHeap.CreationNodeMask = 1;
    defaultHeap.VisibleNodeMask = 1;
    D3D12_CLEAR_VALUE clear{};
    clear.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
    clear.Color[0] = 0.0f; clear.Color[1] = 0.0f; clear.Color[2] = 0.0f; clear.Color[3] = 1.0f;
    ComPtr<ID3D12Resource> target;
    check(device->CreateCommittedResource(&defaultHeap, D3D12_HEAP_FLAG_NONE, &textureDesc,
        D3D12_RESOURCE_STATE_RENDER_TARGET, &clear, IID_PPV_ARGS(&target)), "Create render target");
    D3D12_DESCRIPTOR_HEAP_DESC rtvHeapDesc{};
    rtvHeapDesc.Type = D3D12_DESCRIPTOR_HEAP_TYPE_RTV;
    rtvHeapDesc.NumDescriptors = 1;
    ComPtr<ID3D12DescriptorHeap> rtvHeap;
    check(device->CreateDescriptorHeap(&rtvHeapDesc, IID_PPV_ARGS(&rtvHeap)), "Create RTV heap");
    D3D12_CPU_DESCRIPTOR_HANDLE rtv = rtvHeap->GetCPUDescriptorHandleForHeapStart();
    device->CreateRenderTargetView(target.Get(), nullptr, rtv);
    D3D12_PLACED_SUBRESOURCE_FOOTPRINT footprint{};
    UINT rows = 0;
    UINT64 rowSize = 0, totalBytes = 0;
    device->GetCopyableFootprints(&textureDesc, 0, 1, 0, &footprint, &rows, &rowSize, &totalBytes);
    auto targetReadback = makeBuffer(device, totalBytes, D3D12_HEAP_TYPE_READBACK,
        D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);

    ComPtr<ID3D12QueryHeap> queryHeap;
    D3D12_QUERY_HEAP_DESC queryDesc{};
    queryDesc.Count = kQueryCount;
    queryDesc.Type = D3D12_QUERY_HEAP_TYPE_TIMESTAMP;
    check(device->CreateQueryHeap(&queryDesc, IID_PPV_ARGS(&queryHeap)), "Create timestamp heap");
    auto queryReadback = makeBuffer(device, sizeof(UINT64) * kQueryCount,
        D3D12_HEAP_TYPE_READBACK, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);

    const auto cpuStart = std::chrono::steady_clock::now();
    list->SetPipelineState(computePso.Get());
    list->SetComputeRootSignature(computeRoot.Get());
    ID3D12DescriptorHeap* descriptorArray[] = {descriptors.Get()};
    list->SetDescriptorHeaps(1, descriptorArray);
    list->SetComputeRootDescriptorTable(0, descriptors->GetGPUDescriptorHandleForHeapStart());
    list->EndQuery(queryHeap.Get(), D3D12_QUERY_TYPE_TIMESTAMP, 0);
    list->Dispatch(1, 1, 1);
    list->EndQuery(queryHeap.Get(), D3D12_QUERY_TYPE_TIMESTAMP, 1);
    D3D12_RESOURCE_BARRIER barrier{};
    barrier.Type = D3D12_RESOURCE_BARRIER_TYPE_TRANSITION;
    barrier.Transition.pResource = vertices.Get();
    barrier.Transition.Subresource = D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES;
    barrier.Transition.StateBefore = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;
    barrier.Transition.StateAfter = D3D12_RESOURCE_STATE_COPY_SOURCE;
    list->ResourceBarrier(1, &barrier);
    list->CopyBufferRegion(vertexReadback.Get(), 0, vertices.Get(), 0, sizeof(Vertex) * kVertexCount);
    barrier.Transition.StateBefore = D3D12_RESOURCE_STATE_COPY_SOURCE;
    barrier.Transition.StateAfter = D3D12_RESOURCE_STATE_VERTEX_AND_CONSTANT_BUFFER;
    list->ResourceBarrier(1, &barrier);

    D3D12_CPU_DESCRIPTOR_HANDLE rtvHandle = rtv;
    const float clearColor[4] = {0, 0, 0, 1};
    list->ClearRenderTargetView(rtvHandle, clearColor, 0, nullptr);
    list->OMSetRenderTargets(1, &rtvHandle, FALSE, nullptr);
    D3D12_VIEWPORT viewport{0.0f, 0.0f, static_cast<float>(kWidth), static_cast<float>(kHeight), 0.0f, 1.0f};
    D3D12_RECT scissor{0, 0, static_cast<LONG>(kWidth), static_cast<LONG>(kHeight)};
    list->RSSetViewports(1, &viewport);
    list->RSSetScissorRects(1, &scissor);
    list->SetGraphicsRootSignature(graphicsRoot.Get());
    list->SetPipelineState(graphicsPso.Get());
    D3D12_VERTEX_BUFFER_VIEW vbv{};
    vbv.BufferLocation = vertices->GetGPUVirtualAddress();
    vbv.SizeInBytes = sizeof(Vertex) * kVertexCount;
    vbv.StrideInBytes = kVertexStride;
    list->IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
    list->IASetVertexBuffers(0, 1, &vbv);
    list->EndQuery(queryHeap.Get(), D3D12_QUERY_TYPE_TIMESTAMP, 2);
    list->DrawInstanced(kVertexCount, 1, 0, 0);
    list->EndQuery(queryHeap.Get(), D3D12_QUERY_TYPE_TIMESTAMP, 3);

    barrier.Transition.pResource = target.Get();
    barrier.Transition.StateBefore = D3D12_RESOURCE_STATE_RENDER_TARGET;
    barrier.Transition.StateAfter = D3D12_RESOURCE_STATE_COPY_SOURCE;
    list->ResourceBarrier(1, &barrier);
    D3D12_TEXTURE_COPY_LOCATION source{};
    source.pResource = target.Get();
    source.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
    source.SubresourceIndex = 0;
    D3D12_TEXTURE_COPY_LOCATION destination{};
    destination.pResource = targetReadback.Get();
    destination.Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
    destination.PlacedFootprint = footprint;
    list->CopyTextureRegion(&destination, 0, 0, 0, &source, nullptr);

    list->ResolveQueryData(queryHeap.Get(), D3D12_QUERY_TYPE_TIMESTAMP, 0, kQueryCount,
        queryReadback.Get(), 0);
    check(list->Close(), "Close command list");
    ID3D12CommandList* lists[] = {list.Get()};
    queue->ExecuteCommandLists(1, lists);
    const auto cpuSubmitEnd = std::chrono::steady_clock::now();
    ComPtr<ID3D12Fence> fence;
    check(device->CreateFence(0, D3D12_FENCE_FLAG_NONE, IID_PPV_ARGS(&fence)), "CreateFence");
    check(queue->Signal(fence.Get(), 1), "Signal fence");
    HANDLE eventHandle = CreateEventW(nullptr, FALSE, FALSE, nullptr);
    if (!eventHandle) throw std::runtime_error("CreateEvent failed");
    if (fence->GetCompletedValue() < 1) {
        check(fence->SetEventOnCompletion(1, eventHandle), "SetEventOnCompletion");
        WaitForSingleObject(eventHandle, INFINITE);
    }
    CloseHandle(eventHandle);
    const auto cpuEnd = std::chrono::steady_clock::now();

    D3D12_RANGE readRange{0, sizeof(Vertex) * kVertexCount};
    void* mappedVertices = nullptr;
    check(vertexReadback->Map(0, &readRange, &mappedVertices), "Map vertex readback");
    bool verticesMatch = std::memcmp(mappedVertices, kExpectedVertices.data(),
        sizeof(Vertex) * kVertexCount) == 0;
    D3D12_RANGE noWrite{0, 0};
    vertexReadback->Unmap(0, &noWrite);

    D3D12_RANGE imageReadRange{0, static_cast<SIZE_T>(totalBytes)};
    void* mappedImage = nullptr;
    check(targetReadback->Map(0, &imageReadRange, &mappedImage), "Map render readback");
    const auto* image = static_cast<const std::uint8_t*>(mappedImage);
    const auto pixel = [&](UINT x, UINT y) {
        return image + footprint.Offset + static_cast<SIZE_T>(y) * footprint.Footprint.RowPitch + x * 4;
    };
    const auto* center = pixel(kWidth / 2, kHeight / 2);
    const auto* corner = pixel(0, 0);
    const bool centerRed = center[0] == 255 && center[1] == 0 && center[2] == 0 && center[3] == 255;
    const bool cornerBlack = corner[0] == 0 && corner[1] == 0 && corner[2] == 0 && corner[3] == 255;
    const std::array<std::uint8_t, 4> centerPixel{center[0], center[1], center[2], center[3]};
    const std::array<std::uint8_t, 4> cornerPixel{corner[0], corner[1], corner[2], corner[3]};
    targetReadback->Unmap(0, &noWrite);

    D3D12_RANGE timestampRange{0, sizeof(UINT64) * kQueryCount};
    void* mappedQueries = nullptr;
    check(queryReadback->Map(0, &timestampRange, &mappedQueries), "Map timestamp readback");
    const auto* timestamps = static_cast<const UINT64*>(mappedQueries);
    UINT64 frequency = 0;
    check(queue->GetTimestampFrequency(&frequency), "GetTimestampFrequency");
    const double computeGpuUs = frequency ? (timestamps[1] - timestamps[0]) * 1.0e6 / frequency : 0.0;
    const double drawGpuUs = frequency ? (timestamps[3] - timestamps[2]) * 1.0e6 / frequency : 0.0;
    queryReadback->Unmap(0, &noWrite);

    std::printf("Generated geometry: %u vertices, %u indices (non-indexed triangle), %u bytes\n",
        kVertexCount, 0u, static_cast<unsigned>(sizeof(Vertex) * kVertexCount));
    std::printf("Vertex buffer exact CPU-reference comparison: %s\n", verticesMatch ? "PASS" : "FAIL");
    std::printf("Offscreen pixels: center RGBA=(%u,%u,%u,%u), corner RGBA=(%u,%u,%u,%u)\n",
        centerPixel[0], centerPixel[1], centerPixel[2], centerPixel[3],
        cornerPixel[0], cornerPixel[1], cornerPixel[2], cornerPixel[3]);
    std::printf("Pixel correctness (center red, corner clear): %s\n",
        centerRed && cornerBlack ? "PASS" : "FAIL");
    std::printf("GPU timestamp: compute dispatch %.3f us; draw %.3f us (queue timestamp frequency %llu Hz)\n",
        computeGpuUs, drawGpuUs, static_cast<unsigned long long>(frequency));
    std::printf("CPU wall time: command recording+submit %.3f us; submit-to-fence completion %.3f us\n",
        std::chrono::duration<double, std::micro>(cpuSubmitEnd - cpuStart).count(),
        std::chrono::duration<double, std::micro>(cpuEnd - cpuSubmitEnd).count());
    std::printf("Explicit prototype allocations: generated buffer 84 B, render target %u x %u RGBA8 (%u B); readback buffers are additional\n",
        kWidth, kHeight, kWidth * kHeight * 4);
    if (adapter3) {
        DXGI_QUERY_VIDEO_MEMORY_INFO local{}, nonlocal{};
        if (SUCCEEDED(adapter3->QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &local)))
            std::printf("DXGI local memory after run: budget %.2f MiB, usage %.2f MiB, reservation %.2f MiB\n",
                local.Budget / 1048576.0, local.CurrentUsage / 1048576.0, local.CurrentReservation / 1048576.0);
        if (SUCCEEDED(adapter3->QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL, &nonlocal)))
            std::printf("DXGI non-local memory after run: budget %.2f MiB, usage %.2f MiB\n",
                nonlocal.Budget / 1048576.0, nonlocal.CurrentUsage / 1048576.0);
    }
    if (!verticesMatch || !centerRed || !cornerBlack) throw std::runtime_error("Output correctness validation failed");
}

} // namespace

int wmain() {
    try {
        run();
        return 0;
    } catch (const std::exception& e) {
        std::fprintf(stderr, "FAIL: %s\n", e.what());
        return 1;
    }
}
