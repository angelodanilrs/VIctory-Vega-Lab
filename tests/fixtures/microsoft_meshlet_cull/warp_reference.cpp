// Minimal WARP reference harness for the MIT-licensed Microsoft Meshlet Cull
// sample shaders in this directory. The deterministic two-meshlet data below
// follows Model.h / MeshletUtils.hlsli and does not include third-party models.
#include <windows.h>
#include <d3d12.h>
#include <dxgi1_6.h>
#include <wrl/client.h>
#ifdef min
#undef min
#endif
#ifdef max
#undef max
#endif

#include <array>
#include <algorithm>
#include <cmath>
#include <cstdint>
#include <cstring>
#include <filesystem>
#include <fstream>
#include <iostream>
#include <stdexcept>
#include <string>
#include <vector>

#pragma comment(lib, "d3d12.lib")
#pragma comment(lib, "dxgi.lib")
#pragma comment(lib, "dxguid.lib")

using Microsoft::WRL::ComPtr;

static void check(HRESULT hr, const char* what) {
    if (FAILED(hr)) {
        std::cerr << what << " failed: 0x" << std::hex << static_cast<unsigned long>(hr) << "\n";
        throw std::runtime_error(what);
    }
}

template<class T> static void write_binary(const std::filesystem::path& path, const T* data, size_t count) {
    std::ofstream out(path, std::ios::binary);
    if (!out) throw std::runtime_error("cannot create output file");
    out.write(reinterpret_cast<const char*>(data), static_cast<std::streamsize>(sizeof(T) * count));
    if (!out) throw std::runtime_error("failed writing output file");
}

static std::vector<uint8_t> read_file(const std::filesystem::path& path) {
    std::ifstream in(path, std::ios::binary | std::ios::ate);
    if (!in) throw std::runtime_error("cannot open compiled shader");
    const auto size = in.tellg();
    if (size <= 0) throw std::runtime_error("compiled shader is empty");
    std::vector<uint8_t> bytes(static_cast<size_t>(size));
    in.seekg(0);
    in.read(reinterpret_cast<char*>(bytes.data()), size);
    if (!in) throw std::runtime_error("cannot read compiled shader");
    return bytes;
}

struct Vertex { float position[3]; float normal[3]; };
struct Meshlet { uint32_t vert_count, vert_offset, prim_count, prim_offset; };
struct CullData { float sphere[4]; uint32_t normal_cone; float apex_offset; };
struct MeshInfo { uint32_t index_size, meshlet_count, last_vert_count, last_prim_count; };
struct alignas(256) Instance {
    float world[16];
    float world_inv_trans[16];
    float scale;
    uint32_t flags;
    uint32_t padding[30];
};
struct alignas(256) Constants {
    float view[16];
    float view_proj[16];
    float planes[6][4];
    float view_position[3]; uint32_t highlighted_index;
    float cull_view_position[3]; uint32_t selected_index;
    uint32_t draw_meshlets;
    uint32_t padding[62];
};
static_assert(sizeof(Vertex) == 24);
static_assert(sizeof(Meshlet) == 16);
static_assert(sizeof(CullData) == 24);
static_assert(sizeof(MeshInfo) == 16);
static_assert(sizeof(Instance) == 256);
static_assert(sizeof(Constants) == 512);

static D3D12_HEAP_PROPERTIES heap(D3D12_HEAP_TYPE type) {
    D3D12_HEAP_PROPERTIES h{};
    h.Type = type; h.CPUPageProperty = D3D12_CPU_PAGE_PROPERTY_UNKNOWN;
    h.MemoryPoolPreference = D3D12_MEMORY_POOL_UNKNOWN;
    h.CreationNodeMask = 1; h.VisibleNodeMask = 1;
    return h;
}

static ComPtr<ID3D12Resource> upload(ID3D12Device* device, const void* data, UINT64 size) {
    D3D12_RESOURCE_DESC desc{};
    desc.Dimension = D3D12_RESOURCE_DIMENSION_BUFFER;
    desc.Width = std::max<UINT64>(size, 4); desc.Height = 1; desc.DepthOrArraySize = 1;
    desc.MipLevels = 1; desc.SampleDesc.Count = 1; desc.Layout = D3D12_TEXTURE_LAYOUT_ROW_MAJOR;
    ComPtr<ID3D12Resource> resource;
    const auto heap_props = heap(D3D12_HEAP_TYPE_UPLOAD);
    check(device->CreateCommittedResource(&heap_props, D3D12_HEAP_FLAG_NONE,
        &desc, D3D12_RESOURCE_STATE_GENERIC_READ, nullptr, IID_PPV_ARGS(&resource)), "Create upload buffer");
    void* mapped = nullptr;
    D3D12_RANGE no_read{0, 0};
    check(resource->Map(0, &no_read, &mapped), "Map upload buffer");
    if (size) std::memcpy(mapped, data, static_cast<size_t>(size));
    resource->Unmap(0, nullptr);
    return resource;
}

template<class T> struct alignas(8) Subobject {
    D3D12_PIPELINE_STATE_SUBOBJECT_TYPE type;
    T value;
};

static uint64_t fnv1a(const uint8_t* bytes, size_t size) {
    uint64_t h = 14695981039346656037ull;
    for (size_t i = 0; i < size; ++i) { h ^= bytes[i]; h *= 1099511628211ull; }
    return h;
}
static std::string narrow_ascii(const std::wstring& value) {
    std::string result;result.reserve(value.size());for(wchar_t c:value)result.push_back(static_cast<char>(c));return result;
}

static std::array<float,4> mul_row(const std::array<float,4>& v,const float m[16]) {
    std::array<float,4> out{};
    // Match the default column-major constant-buffer interpretation of the
    // DirectX::XMFLOAT4X4 bytes copied into the HLSL fixture.
    for(int col=0;col<4;col++)for(int row=0;row<4;row++)out[col]+=v[row]*m[col*4+row];
    return out;
}
static std::array<float,3> normalize3(std::array<float,3> v) {
    const float len=std::sqrt(v[0]*v[0]+v[1]*v[1]+v[2]*v[2]);
    if(len>0)for(float& x:v)x/=len;
    return v;
}
static float dot3(const std::array<float,3>& a,const std::array<float,3>& b){return a[0]*b[0]+a[1]*b[1]+a[2]*b[2];}
static bool sample_visible(const CullData& c,const Constants& constants,const Instance& instance) {
    if((instance.flags&1)==0)return true;
    const auto center=mul_row({c.sphere[0],c.sphere[1],c.sphere[2],1},instance.world);
    const float radius=c.sphere[3]*instance.scale;
    for(const auto& plane:constants.planes)if(center[0]*plane[0]+center[1]*plane[1]+center[2]*plane[2]+center[3]*plane[3]<-radius)return false;
    if((c.normal_cone>>24)==0xff)return true;
    std::array<float,4> cone{};for(int k=0;k<4;k++)cone[k]=float((c.normal_cone>>(k*8))&0xff)/255.f;for(int k=0;k<3;k++)cone[k]=cone[k]*2.f-1.f;
    const auto axis4=mul_row({cone[0],cone[1],cone[2],0},instance.world);const auto axis=normalize3({axis4[0],axis4[1],axis4[2]});
    const std::array<float,3> apex={center[0]-axis[0]*c.apex_offset*instance.scale,center[1]-axis[1]*c.apex_offset*instance.scale,center[2]-axis[2]*c.apex_offset*instance.scale};
    const auto view=normalize3({constants.cull_view_position[0]-apex[0],constants.cull_view_position[1]-apex[1],constants.cull_view_position[2]-apex[2]});
    return !(dot3(view,{-axis[0],-axis[1],-axis[2]})>cone[3]);
}

int wmain(int argc, wchar_t** argv) try {
    if (argc != 5) {
        std::wcerr << L"usage: warp_reference.exe <shader-dir> <output-dir> <meshlet-count> <fixture|empty|all-visible|partial|all-culled|cone|translated|camera-behind>\n";
        return 2;
    }
    const std::filesystem::path shader_dir(argv[1]);
    const std::filesystem::path output_dir(argv[2]);
    const uint32_t meshlet_count=static_cast<uint32_t>(std::stoul(argv[3]));
    const std::wstring mode(argv[4]);
    if(meshlet_count>32768) throw std::runtime_error("WARP fixture meshlet count must not exceed 32768");
    if(mode!=L"fixture"&&mode!=L"empty"&&mode!=L"all-visible"&&mode!=L"partial"&&mode!=L"all-culled"&&mode!=L"cone"&&mode!=L"translated"&&mode!=L"camera-behind")throw std::runtime_error("unsupported fixture mode");
    if(mode==L"empty"&&meshlet_count!=0)throw std::runtime_error("empty mode requires a meshlet count of zero");
    std::filesystem::create_directories(output_dir);

    ComPtr<IDXGIFactory4> factory;
    check(CreateDXGIFactory2(0, IID_PPV_ARGS(&factory)), "CreateDXGIFactory2");
    ComPtr<IDXGIAdapter> warp;
    check(factory->EnumWarpAdapter(IID_PPV_ARGS(&warp)), "EnumWarpAdapter");
    ComPtr<IDXGIAdapter1> warp1;
    check(warp.As(&warp1), "Query WARP adapter");
    DXGI_ADAPTER_DESC1 adapter_desc{};
    check(warp1->GetDesc1(&adapter_desc), "Get WARP adapter description");
    if ((adapter_desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE) == 0)
        throw std::runtime_error("EnumWarpAdapter did not return a software adapter");
    std::wcout << L"WARP adapter: " << adapter_desc.Description << L" PCI="
               << std::hex << adapter_desc.VendorId << L":" << adapter_desc.DeviceId << std::dec << L"\n";

    ComPtr<ID3D12Device> device;
    check(D3D12CreateDevice(warp.Get(), D3D_FEATURE_LEVEL_12_0, IID_PPV_ARGS(&device)), "D3D12CreateDevice(WARP)");
    D3D12_FEATURE_DATA_D3D12_OPTIONS7 options7{};
    check(device->CheckFeatureSupport(D3D12_FEATURE_D3D12_OPTIONS7, &options7, sizeof(options7)), "CheckFeatureSupport(OPTIONS7)");
    if (options7.MeshShaderTier == D3D12_MESH_SHADER_TIER_NOT_SUPPORTED)
        throw std::runtime_error("explicit WARP device reports no Mesh Shader support");

    std::vector<Vertex> vertices;std::vector<Meshlet> meshlets;std::vector<uint32_t> unique_indices,primitive_indices;std::vector<CullData> cull_data;
    Constants constants{}; Instance instance{};
    for (int i=0;i<4;i++) { constants.view[i*4+i]=1.0f; constants.view_proj[i*4+i]=1.0f; instance.world[i*4+i]=1.0f; instance.world_inv_trans[i*4+i]=1.0f; }
    constants.planes[0][0]=1; constants.planes[0][3]=1;
    constants.planes[1][0]=-1; constants.planes[1][3]=1;
    constants.planes[2][1]=1; constants.planes[2][3]=1;
    constants.planes[3][1]=-1; constants.planes[3][3]=1;
    constants.planes[4][2]=1;
    constants.planes[5][2]=-1; constants.planes[5][3]=1;
    constants.view_position[2]=-1; constants.cull_view_position[2]=-1;
    constants.highlighted_index=UINT32_MAX; constants.selected_index=UINT32_MAX; constants.draw_meshlets=1;
    instance.scale=1.0f; instance.flags=3; // CULL_FLAG | MESHLET_FLAG, from sample Shared.h
    if(mode==L"translated") { instance.world[12]=0.05f; }
    if(mode==L"camera-behind"||mode==L"cone") { constants.view_position[2]=1.5f;constants.cull_view_position[2]=1.5f; }

    if(mode==L"empty") {
        // Keep the sample's normal buffers empty while preserving valid
        // metadata and zero-sized visible output for the explicit empty case.
    } else if(meshlet_count==2&&mode==L"fixture") {
        vertices={{{2.15f,-0.6f,0.5f},{0,0,-1}},{{2.85f,-0.6f,0.5f},{0,0,-1}},{{2.5f,0.2f,0.5f},{0,0,-1}},{{-0.72f,-0.62f,0.5f},{0,0,-1}},{{0.72f,-0.62f,0.5f},{0,0,-1}},{{0.0f,0.78f,0.5f},{0,0,-1}}};
        meshlets={{3,0,1,0},{3,3,1,1}};unique_indices={0,1,2,3,4,5};primitive_indices={0u|(1u<<10)|(2u<<20),0u|(1u<<10)|(2u<<20)};
        cull_data={{{2.5f,-0.2f,0.5f,0.2f},0xff000000u,0.0f},{{0.0f,0.0f,0.5f,0.2f},0xff000000u,0.0f}};
    } else {
        if(meshlet_count<2)throw std::runtime_error("generated scenes require at least two meshlets; use empty mode for zero, or fixture mode for the two-meshlet baseline");
        const uint32_t columns=std::max(1u,static_cast<uint32_t>(std::ceil(std::sqrt(double(meshlet_count)*1.5))));
        const uint32_t rows=(meshlet_count+columns-1)/columns;
        const float cell_width=1.8f/float(columns),cell_height=1.8f/float(rows);
        for(uint32_t i=0;i<meshlet_count;i++) {
            const uint32_t vert_count=3+(i%4),prim_count=vert_count-2;
            const uint32_t column=i%columns,row=i/columns;
            const float cx=-0.9f+(float(column)+0.5f)*cell_width,cy=0.9f-(float(row)+0.5f)*cell_height;
            const float radius=std::min(cell_width,cell_height)*0.42f;
            const uint32_t vert_offset=static_cast<uint32_t>(unique_indices.size()),prim_offset=static_cast<uint32_t>(primitive_indices.size());
            meshlets.push_back({vert_count,vert_offset,prim_count,prim_offset});
            for(uint32_t v=0;v<vert_count;v++) {
                const float angle=-1.57079632679f+6.28318530718f*float(v)/float(vert_count);
                vertices.push_back({{cx+std::cos(angle)*radius,cy+std::sin(angle)*radius,0.5f},{0,0,-1}});
                unique_indices.push_back(static_cast<uint32_t>(vertices.size()-1));
            }
            for(uint32_t p=0;p<prim_count;p++)primitive_indices.push_back(0u|((p+1)<<10)|((p+2)<<20));
            uint32_t cone=0xff000000u;
            if((mode==L"cone"&&i%2==0)||mode==L"camera-behind")cone=0x00008080u;
            float sphere_x=cx;
            if(mode==L"all-culled"||(mode==L"partial"&&i%4==0))sphere_x=2.5f;
            cull_data.push_back({{sphere_x,cy,0.5f,radius*1.35f},cone,0.0f});
        }
    }
    MeshInfo mesh_info{4,meshlet_count,meshlets.empty()?0u:meshlets.back().vert_count,meshlets.empty()?0u:meshlets.back().prim_count};

    std::vector<uint32_t> cpu_visible;
    for (uint32_t i=0;i<mesh_info.meshlet_count;i++) {
        if(sample_visible(cull_data[i],constants,instance))cpu_visible.push_back(i);
    }
    if(meshlet_count==2&&mode==L"fixture"&&cpu_visible!=std::vector<uint32_t>{1})throw std::runtime_error("CPU reference visibility did not match baseline fixture expectation");

    write_binary(output_dir / L"vertices.bin", vertices.data(), vertices.size());
    write_binary(output_dir / L"meshlets.bin", meshlets.data(), meshlets.size());
    write_binary(output_dir / L"unique_indices.bin", unique_indices.data(), unique_indices.size());
    write_binary(output_dir / L"primitive_indices.bin", primitive_indices.data(), primitive_indices.size());
    write_binary(output_dir / L"cull_data.bin", cull_data.data(), cull_data.size());
    write_binary(output_dir / L"mesh_info.bin", &mesh_info, 1);
    write_binary(output_dir / L"constants.bin", &constants, 1);
    write_binary(output_dir / L"instance.bin", &instance, 1);
    write_binary(output_dir / L"visible_meshlets.bin", cpu_visible.data(), cpu_visible.size());

    std::ofstream metadata(output_dir / L"capture.json");
    const uint32_t as_groups=std::max(1u,(meshlet_count+31)/32);
    metadata << "{\n  \"adapter\":\"WARP\",\n  \"meshlet_count\":"<<meshlet_count<<",\n  \"as_dispatch\":["<<as_groups<<",1,1],\n"
             << "  \"as_group_size\":32,\n  \"scene_meshlets\":"<<meshlet_count<<",\n  \"mode\":\""<<narrow_ascii(mode)<<"\",\n  \"cpu_visible_meshlets\":[";
    for(size_t i=0;i<cpu_visible.size();i++){if(i)metadata<<",";metadata<<cpu_visible[i];}
    metadata<<"],\n"
             << "  \"root_bindings\":{\"cbv\":[\"b0 Constants\",\"b1 MeshInfo\",\"b2 Instance\"],\"srv\":[\"t0 Vertices\",\"t1 Meshlets\",\"t2 UniqueVertexIndices\",\"t3 PrimitiveIndices\",\"t4 MeshletCullData\"]}\n}\n";

    auto cb0 = upload(device.Get(), &constants, sizeof(constants));
    auto cb1 = upload(device.Get(), &mesh_info, sizeof(mesh_info));
    auto cb2 = upload(device.Get(), &instance, sizeof(instance));
    auto vb = upload(device.Get(), vertices.data(), vertices.size()*sizeof(Vertex));
    auto mb = upload(device.Get(), meshlets.data(), meshlets.size()*sizeof(Meshlet));
    auto uib = upload(device.Get(), unique_indices.data(), unique_indices.size()*sizeof(uint32_t));
    auto pib = upload(device.Get(), primitive_indices.data(), primitive_indices.size()*sizeof(uint32_t));
    auto cdb = upload(device.Get(), cull_data.data(), cull_data.size()*sizeof(CullData));

    std::array<D3D12_ROOT_PARAMETER, 8> params{};
    for (UINT i=0;i<3;i++) { params[i].ParameterType=D3D12_ROOT_PARAMETER_TYPE_CBV; params[i].Descriptor.ShaderRegister=i; params[i].ShaderVisibility=D3D12_SHADER_VISIBILITY_ALL; }
    for (UINT i=0;i<5;i++) { params[i+3].ParameterType=D3D12_ROOT_PARAMETER_TYPE_SRV; params[i+3].Descriptor.ShaderRegister=i; params[i+3].ShaderVisibility=D3D12_SHADER_VISIBILITY_ALL; }
    D3D12_ROOT_SIGNATURE_DESC root_desc{}; root_desc.NumParameters=static_cast<UINT>(params.size()); root_desc.pParameters=params.data();
    ComPtr<ID3DBlob> root_blob, root_errors;
    check(D3D12SerializeRootSignature(&root_desc, D3D_ROOT_SIGNATURE_VERSION_1, &root_blob, &root_errors), "D3D12SerializeRootSignature");
    ComPtr<ID3D12RootSignature> root;
    check(device->CreateRootSignature(0, root_blob->GetBufferPointer(), root_blob->GetBufferSize(), IID_PPV_ARGS(&root)), "CreateRootSignature");

    auto as = read_file(shader_dir / L"MeshletAS.dxil");
    auto ms = read_file(shader_dir / L"MeshletMS.dxil");
    auto ps = read_file(shader_dir / L"MeshletPS.dxil");
    struct Stream {
        Subobject<ID3D12RootSignature*> root;
        Subobject<D3D12_SHADER_BYTECODE> as;
        Subobject<D3D12_SHADER_BYTECODE> ms;
        Subobject<D3D12_SHADER_BYTECODE> ps;
        Subobject<D3D12_BLEND_DESC> blend;
        Subobject<UINT> sample_mask;
        Subobject<D3D12_RASTERIZER_DESC> rasterizer;
        Subobject<D3D12_DEPTH_STENCIL_DESC> depth;
        Subobject<D3D12_RT_FORMAT_ARRAY> rt_formats;
        Subobject<DXGI_FORMAT> dsv_format;
        Subobject<DXGI_SAMPLE_DESC> sample_desc;
    } stream{};
    stream.root={D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_ROOT_SIGNATURE,root.Get()};
    stream.as={D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_AS,{as.data(),as.size()}};
    stream.ms={D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_MS,{ms.data(),ms.size()}};
    stream.ps={D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_PS,{ps.data(),ps.size()}};
    stream.blend={D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_BLEND,D3D12_BLEND_DESC{}};
    stream.blend.value.RenderTarget[0].RenderTargetWriteMask=D3D12_COLOR_WRITE_ENABLE_ALL;
    stream.sample_mask={D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_SAMPLE_MASK,UINT_MAX};
    auto raster=D3D12_RASTERIZER_DESC{}; raster.FillMode=D3D12_FILL_MODE_SOLID; raster.CullMode=D3D12_CULL_MODE_NONE; raster.DepthClipEnable=TRUE; raster.MultisampleEnable=FALSE; raster.AntialiasedLineEnable=FALSE; raster.ForcedSampleCount=0; raster.ConservativeRaster=D3D12_CONSERVATIVE_RASTERIZATION_MODE_OFF;
    stream.rasterizer={D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_RASTERIZER,raster};
    auto depth=D3D12_DEPTH_STENCIL_DESC{}; depth.DepthEnable=FALSE; depth.DepthWriteMask=D3D12_DEPTH_WRITE_MASK_ZERO; depth.DepthFunc=D3D12_COMPARISON_FUNC_ALWAYS; depth.StencilEnable=FALSE;
    stream.depth={D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_DEPTH_STENCIL,depth};
    D3D12_RT_FORMAT_ARRAY formats{}; formats.NumRenderTargets=1; formats.RTFormats[0]=DXGI_FORMAT_R8G8B8A8_UNORM;
    stream.rt_formats={D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_RENDER_TARGET_FORMATS,formats};
    stream.dsv_format={D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_DEPTH_STENCIL_FORMAT,DXGI_FORMAT_UNKNOWN};
    stream.sample_desc={D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_SAMPLE_DESC,{1,0}};
    D3D12_PIPELINE_STATE_STREAM_DESC stream_desc{sizeof(stream),&stream};
    ComPtr<ID3D12Device2> device2; check(device.As(&device2), "Query ID3D12Device2");
    ComPtr<ID3D12PipelineState> pso;
    check(device2->CreatePipelineState(&stream_desc,IID_PPV_ARGS(&pso)), "CreatePipelineState(MeshletCull AS/MS/PS)");

    D3D12_COMMAND_QUEUE_DESC qd{}; qd.Type=D3D12_COMMAND_LIST_TYPE_DIRECT;
    ComPtr<ID3D12CommandQueue> queue; check(device->CreateCommandQueue(&qd,IID_PPV_ARGS(&queue)), "CreateCommandQueue");
    ComPtr<ID3D12CommandAllocator> alloc; check(device->CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT,IID_PPV_ARGS(&alloc)), "CreateCommandAllocator");
    ComPtr<ID3D12GraphicsCommandList> list; check(device->CreateCommandList(0,D3D12_COMMAND_LIST_TYPE_DIRECT,alloc.Get(),pso.Get(),IID_PPV_ARGS(&list)), "CreateCommandList");
    ComPtr<ID3D12GraphicsCommandList6> list6; check(list.As(&list6), "Query command list 6");

    D3D12_RESOURCE_DESC tex{}; tex.Dimension=D3D12_RESOURCE_DIMENSION_TEXTURE2D; tex.Width=64; tex.Height=64; tex.DepthOrArraySize=1; tex.MipLevels=1; tex.Format=DXGI_FORMAT_R8G8B8A8_UNORM; tex.SampleDesc.Count=1; tex.Layout=D3D12_TEXTURE_LAYOUT_UNKNOWN; tex.Flags=D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET;
    D3D12_CLEAR_VALUE clear{}; clear.Format=tex.Format; clear.Color[0]=0.02f; clear.Color[1]=0.02f; clear.Color[2]=0.02f; clear.Color[3]=1.0f;
    const auto default_heap=heap(D3D12_HEAP_TYPE_DEFAULT);
    ComPtr<ID3D12Resource> target; check(device->CreateCommittedResource(&default_heap,D3D12_HEAP_FLAG_NONE,&tex,D3D12_RESOURCE_STATE_RENDER_TARGET,&clear,IID_PPV_ARGS(&target)), "Create render target");
    D3D12_DESCRIPTOR_HEAP_DESC rhd{}; rhd.Type=D3D12_DESCRIPTOR_HEAP_TYPE_RTV; rhd.NumDescriptors=1;
    ComPtr<ID3D12DescriptorHeap> rtv_heap; check(device->CreateDescriptorHeap(&rhd,IID_PPV_ARGS(&rtv_heap)), "Create RTV heap");
    auto rtv=rtv_heap->GetCPUDescriptorHandleForHeapStart(); device->CreateRenderTargetView(target.Get(),nullptr,rtv);
    D3D12_PLACED_SUBRESOURCE_FOOTPRINT footprint{}; UINT rows=0; UINT64 row_size=0,total=0;
    device->GetCopyableFootprints(&tex,0,1,0,&footprint,&rows,&row_size,&total);
    D3D12_RESOURCE_DESC rd{}; rd.Dimension=D3D12_RESOURCE_DIMENSION_BUFFER; rd.Width=total; rd.Height=1; rd.DepthOrArraySize=1; rd.MipLevels=1; rd.SampleDesc.Count=1; rd.Layout=D3D12_TEXTURE_LAYOUT_ROW_MAJOR;
    const auto readback_heap=heap(D3D12_HEAP_TYPE_READBACK);
    ComPtr<ID3D12Resource> readback; check(device->CreateCommittedResource(&readback_heap,D3D12_HEAP_FLAG_NONE,&rd,D3D12_RESOURCE_STATE_COPY_DEST,nullptr,IID_PPV_ARGS(&readback)), "Create readback");

    D3D12_VIEWPORT viewport{0,0,64,64,0,1}; D3D12_RECT scissor{0,0,64,64};
    list->RSSetViewports(1,&viewport); list->RSSetScissorRects(1,&scissor);
    list->OMSetRenderTargets(1,&rtv,FALSE,nullptr);
    const float clear_color[4]={0.02f,0.02f,0.02f,1}; list->ClearRenderTargetView(rtv,clear_color,0,nullptr);
    list->SetGraphicsRootSignature(root.Get()); list->SetPipelineState(pso.Get());
    list->SetGraphicsRootConstantBufferView(0,cb0->GetGPUVirtualAddress());
    list->SetGraphicsRootConstantBufferView(1,cb1->GetGPUVirtualAddress());
    list->SetGraphicsRootConstantBufferView(2,cb2->GetGPUVirtualAddress());
    ID3D12Resource* srvs[]={vb.Get(),mb.Get(),uib.Get(),pib.Get(),cdb.Get()};
    for (UINT i=0;i<5;i++) list->SetGraphicsRootShaderResourceView(i+3,srvs[i]->GetGPUVirtualAddress());
    list6->DispatchMesh(std::max(1u,(mesh_info.meshlet_count+31)/32),1,1);
    D3D12_RESOURCE_BARRIER barrier{}; barrier.Type=D3D12_RESOURCE_BARRIER_TYPE_TRANSITION; barrier.Transition.pResource=target.Get(); barrier.Transition.Subresource=D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES; barrier.Transition.StateBefore=D3D12_RESOURCE_STATE_RENDER_TARGET; barrier.Transition.StateAfter=D3D12_RESOURCE_STATE_COPY_SOURCE;
    list->ResourceBarrier(1,&barrier);
    D3D12_TEXTURE_COPY_LOCATION dst{}; dst.pResource=readback.Get(); dst.Type=D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT; dst.PlacedFootprint=footprint;
    D3D12_TEXTURE_COPY_LOCATION src{}; src.pResource=target.Get(); src.Type=D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX; src.SubresourceIndex=0;
    list->CopyTextureRegion(&dst,0,0,0,&src,nullptr);
    check(list->Close(), "Close command list"); ID3D12CommandList* lists[]={list.Get()}; queue->ExecuteCommandLists(1,lists);
    ComPtr<ID3D12Fence> fence; check(device->CreateFence(0,D3D12_FENCE_FLAG_NONE,IID_PPV_ARGS(&fence)), "CreateFence");
    check(queue->Signal(fence.Get(),1), "Signal fence");
    HANDLE event=CreateEventW(nullptr,FALSE,FALSE,nullptr); if(!event) throw std::runtime_error("CreateEvent failed");
    check(fence->SetEventOnCompletion(1,event), "SetEventOnCompletion");
    if(WaitForSingleObject(event,INFINITE)!=WAIT_OBJECT_0) throw std::runtime_error("WaitForSingleObject failed"); CloseHandle(event);

    std::vector<uint8_t> pixels(64*64*4); void* mapped=nullptr; D3D12_RANGE range{0,static_cast<SIZE_T>(total)};
    check(readback->Map(0,&range,&mapped), "Map pixel readback");
    for(UINT y=0;y<64;y++) std::memcpy(pixels.data()+y*64*4,static_cast<uint8_t*>(mapped)+footprint.Offset+y*footprint.Footprint.RowPitch,64*4);
    D3D12_RANGE no_write{0,0}; readback->Unmap(0,&no_write);
    size_t colored=0, meshlet_one_color=0;
    for(size_t i=0;i<pixels.size();i+=4) {
        if(pixels[i]>30 || pixels[i+1]>30 || pixels[i+2]>30) colored++;
        // The sample PS encodes meshlet index 1 as (1, 1/4, 1/8); index 0
        // is black. This verifies the AS payload selected the intended meshlet.
        if(pixels[i]>pixels[i+1]*2 && pixels[i+1]>pixels[i+2]) meshlet_one_color++;
    }
    if(cpu_visible.empty()&&colored!=0)throw std::runtime_error("fully culled WARP scene unexpectedly rendered geometry");
    if(!cpu_visible.empty()&&colored==0)throw std::runtime_error("visible WARP scene produced no colored sample pixels");
    if(meshlet_count==2&&mode==L"fixture"&&meshlet_one_color<100)throw std::runtime_error("baseline WARP output did not show meshlet 1");
    write_binary(output_dir / L"reference.rgba",pixels.data(),pixels.size());
    std::ofstream ppm(output_dir / L"reference.ppm",std::ios::binary);
    ppm << "P6\n64 64\n255\n";
    for(size_t i=0;i<pixels.size();i+=4) ppm.write(reinterpret_cast<const char*>(pixels.data()+i),3);
    std::ofstream visible_file(output_dir / L"visible_meshlets.txt");
    for(auto id:cpu_visible) visible_file << id << "\n";
    std::ofstream result(output_dir / L"result.txt");
    result << "adapter=WARP\nmesh_shader_tier=" << options7.MeshShaderTier << "\nmeshlets="<<meshlet_count<<"\nmode="<<narrow_ascii(mode)<<"\nexpected_visible="<<cpu_visible.size()<<"\nvisible_ids=";
    for(size_t i=0;i<cpu_visible.size();i++){if(i)result<<",";result<<cpu_visible[i];}
    result << "\ndispatch_groups="<<as_groups<<",1,1\ncolored_pixels=" << colored << "\nmeshlet_1_color_pixels=" << meshlet_one_color << "\nfnv1a64=" << std::hex << fnv1a(pixels.data(),pixels.size()) << "\n";
    std::cout << "Sample AS/MS/PS rendered; meshlets="<<std::dec<<meshlet_count<<" visible="<<cpu_visible.size()<<" colored-pixels="<<colored<<" meshlet-1 pixels=" << meshlet_one_color
              << " fnv1a64=" << std::hex << fnv1a(pixels.data(),pixels.size()) << "\n";
    return 0;
} catch (const std::exception& e) {
    std::cerr << "FAIL: " << e.what() << "\n";
    return 1;
}
