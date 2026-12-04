// Compute-only validation harness for the MIT-licensed Microsoft Meshlet
// Culling sample. It uses captured sample-contract inputs, creates a GPU
// visibility list on the physical Vega adapter, and does not render or emulate
// native mesh shader capabilities.
#include <windows.h>
#include <d3d12.h>
#include <dxgi1_6.h>
#include <wrl/client.h>

#include <algorithm>
#include <array>
#include <chrono>
#include <cmath>
#include <cstdint>
#include <cstring>
#include <filesystem>
#include <fstream>
#include <iomanip>
#include <iostream>
#include <numeric>
#include <sstream>
#include <stdexcept>
#include <string>
#include <vector>

#pragma comment(lib, "d3d12.lib")
#pragma comment(lib, "dxgi.lib")
#pragma comment(lib, "dxguid.lib")

using Microsoft::WRL::ComPtr;
using Clock = std::chrono::steady_clock;

static void check(HRESULT hr, const char* what) {
    if (FAILED(hr)) {
        std::cerr << what << " failed: 0x" << std::hex << static_cast<unsigned long>(hr) << "\n";
        throw std::runtime_error(what);
    }
}

template<class T> static std::vector<T> load_array(const std::filesystem::path& path) {
    std::ifstream in(path, std::ios::binary | std::ios::ate);
    if (!in) throw std::runtime_error("missing captured input: " + path.string());
    const auto size = in.tellg();
    if (size < 0 || static_cast<size_t>(size) % sizeof(T) != 0)
        throw std::runtime_error("captured input has invalid size: " + path.string());
    std::vector<T> data(static_cast<size_t>(size) / sizeof(T));
    in.seekg(0);
    if (size) in.read(reinterpret_cast<char*>(data.data()), size);
    if (!in) throw std::runtime_error("failed reading captured input: " + path.string());
    return data;
}

static std::vector<uint8_t> read_file(const std::filesystem::path& path) {
    std::ifstream in(path, std::ios::binary | std::ios::ate);
    if (!in) throw std::runtime_error("missing file: " + path.string());
    const auto size=in.tellg();
    if (size<0) throw std::runtime_error("invalid file size");
    std::vector<uint8_t> bytes(static_cast<size_t>(size));
    in.seekg(0);
    if(size) in.read(reinterpret_cast<char*>(bytes.data()),size);
    if(!in) throw std::runtime_error("failed reading file");
    return bytes;
}

template<class T> static void write_file(const std::filesystem::path& path, const std::vector<T>& data) {
    std::ofstream out(path,std::ios::binary);
    if(!out) throw std::runtime_error("cannot create " + path.string());
    if(!data.empty()) out.write(reinterpret_cast<const char*>(data.data()),static_cast<std::streamsize>(data.size()*sizeof(T)));
    if(!out) throw std::runtime_error("failed writing " + path.string());
}

struct Vertex { float position[3]; float normal[3]; };
struct Meshlet { uint32_t vert_count, vert_offset, prim_count, prim_offset; };
struct CullData { float sphere[4]; uint32_t normal_cone; float apex_offset; };
struct MeshInfo { uint32_t index_size, meshlet_count, last_vert_count, last_prim_count; };
struct alignas(256) Instance { float world[16]; float world_inv_trans[16]; float scale; uint32_t flags; uint32_t padding[30]; };
struct alignas(256) Constants {
    float view[16]; float view_proj[16]; float planes[6][4];
    float view_position[3]; uint32_t highlighted_index;
    float cull_view_position[3]; uint32_t selected_index;
    uint32_t draw_meshlets; uint32_t padding[62];
};
static_assert(sizeof(Vertex)==24 && sizeof(Meshlet)==16 && sizeof(CullData)==24 && sizeof(MeshInfo)==16);
static_assert(sizeof(Instance)==256 && sizeof(Constants)==512);

struct Inputs {
    std::vector<Vertex> vertices;
    std::vector<Meshlet> meshlets;
    std::vector<uint32_t> unique_indices;
    std::vector<uint32_t> primitive_indices;
    std::vector<CullData> cull_data;
    MeshInfo info{};
    Constants constants{};
    Instance instance{};
};

static Inputs load_inputs(const std::filesystem::path& folder) {
    Inputs i;
    i.vertices=load_array<Vertex>(folder/L"vertices.bin");
    i.meshlets=load_array<Meshlet>(folder/L"meshlets.bin");
    i.unique_indices=load_array<uint32_t>(folder/L"unique_indices.bin");
    i.primitive_indices=load_array<uint32_t>(folder/L"primitive_indices.bin");
    i.cull_data=load_array<CullData>(folder/L"cull_data.bin");
    auto info=load_array<MeshInfo>(folder/L"mesh_info.bin"); if(info.size()!=1) throw std::runtime_error("invalid MeshInfo capture"); i.info=info[0];
    auto constants=load_array<Constants>(folder/L"constants.bin"); if(constants.size()!=1) throw std::runtime_error("invalid Constants capture"); i.constants=constants[0];
    auto instance=load_array<Instance>(folder/L"instance.bin"); if(instance.size()!=1) throw std::runtime_error("invalid Instance capture"); i.instance=instance[0];
    if(i.info.meshlet_count>i.meshlets.size() || i.info.meshlet_count>i.cull_data.size()) throw std::runtime_error("MeshInfo count exceeds captured inputs");
    return i;
}

static std::array<float,4> mul_row(const std::array<float,4>& v,const float m[16]) {
    std::array<float,4> o{};
    for(int col=0;col<4;col++) for(int row=0;row<4;row++) o[col]+=v[row]*m[row*4+col];
    return o;
}
static float dot3(const std::array<float,3>& a,const std::array<float,3>& b) { return a[0]*b[0]+a[1]*b[1]+a[2]*b[2]; }
static std::array<float,3> normalize3(std::array<float,3> v) {
    const float len=std::sqrt(dot3(v,v));
    if(len>0) for(float& x:v) x/=len;
    return v;
}

// Independent CPU transcription of the sample's sphere-plane and packed
// normal-cone predicates. Matrices and plane tests use the sample's row-vector
// mul convention. The fixture's original instance transform is identity.
static bool sample_visible(const CullData& c,const Constants& constants,const Instance& instance) {
    constexpr uint32_t CULL_FLAG=1;
    if((instance.flags&CULL_FLAG)==0) return true;
    const auto center4=mul_row({c.sphere[0],c.sphere[1],c.sphere[2],1.0f},instance.world);
    const float radius=c.sphere[3]*instance.scale;
    for(const auto& plane:constants.planes) {
        const float distance=center4[0]*plane[0]+center4[1]*plane[1]+center4[2]*plane[2]+center4[3]*plane[3];
        if(distance < -radius) return false;
    }
    if((c.normal_cone>>24)==0xff) return true;
    std::array<float,4> cone{};
    for(int k=0;k<4;k++) cone[k]=static_cast<float>((c.normal_cone>>(k*8))&0xff)/255.0f;
    for(int k=0;k<3;k++) cone[k]=cone[k]*2.0f-1.0f;
    auto axis4=mul_row({cone[0],cone[1],cone[2],0.0f},instance.world);
    auto axis=normalize3({axis4[0],axis4[1],axis4[2]});
    std::array<float,3> apex={center4[0]-axis[0]*c.apex_offset*instance.scale,
                              center4[1]-axis[1]*c.apex_offset*instance.scale,
                              center4[2]-axis[2]*c.apex_offset*instance.scale};
    auto view=normalize3({constants.cull_view_position[0]-apex[0],
                          constants.cull_view_position[1]-apex[1],
                          constants.cull_view_position[2]-apex[2]});
    const std::array<float,3> neg_axis={-axis[0],-axis[1],-axis[2]};
    return !(dot3(view,neg_axis)>cone[3]);
}

static std::vector<uint32_t> cpu_visible(const Inputs& inputs) {
    std::vector<uint32_t> visible;
    for(uint32_t i=0;i<inputs.info.meshlet_count;i++)
        if(sample_visible(inputs.cull_data[i],inputs.constants,inputs.instance)) visible.push_back(i);
    return visible;
}

static D3D12_HEAP_PROPERTIES heap(D3D12_HEAP_TYPE type) {
    D3D12_HEAP_PROPERTIES h{}; h.Type=type; h.CPUPageProperty=D3D12_CPU_PAGE_PROPERTY_UNKNOWN;
    h.MemoryPoolPreference=D3D12_MEMORY_POOL_UNKNOWN; h.CreationNodeMask=1; h.VisibleNodeMask=1; return h;
}
static D3D12_RESOURCE_DESC buffer_desc(UINT64 bytes,D3D12_RESOURCE_FLAGS flags=D3D12_RESOURCE_FLAG_NONE) {
    D3D12_RESOURCE_DESC d{}; d.Dimension=D3D12_RESOURCE_DIMENSION_BUFFER; d.Width=std::max<UINT64>(bytes,4);
    d.Height=1; d.DepthOrArraySize=1; d.MipLevels=1; d.SampleDesc.Count=1; d.Layout=D3D12_TEXTURE_LAYOUT_ROW_MAJOR; d.Flags=flags; return d;
}
static ComPtr<ID3D12Resource> upload(ID3D12Device* device,const void* bytes,UINT64 size) {
    auto props=heap(D3D12_HEAP_TYPE_UPLOAD); auto desc=buffer_desc(size);
    ComPtr<ID3D12Resource> r; check(device->CreateCommittedResource(&props,D3D12_HEAP_FLAG_NONE,&desc,D3D12_RESOURCE_STATE_GENERIC_READ,nullptr,IID_PPV_ARGS(&r)),"Create upload buffer");
    void* p=nullptr; D3D12_RANGE no_read{0,0}; check(r->Map(0,&no_read,&p),"Map upload buffer");
    if(size) std::memcpy(p,bytes,static_cast<size_t>(size)); r->Unmap(0,nullptr); return r;
}
static ComPtr<ID3D12Resource> default_uav(ID3D12Device* device,UINT64 bytes) {
    auto props=heap(D3D12_HEAP_TYPE_DEFAULT); auto desc=buffer_desc(bytes,D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS);
    ComPtr<ID3D12Resource> r; check(device->CreateCommittedResource(&props,D3D12_HEAP_FLAG_NONE,&desc,D3D12_RESOURCE_STATE_UNORDERED_ACCESS,nullptr,IID_PPV_ARGS(&r)),"Create GPU UAV buffer"); return r;
}
static std::vector<uint8_t> compile_shader(const std::filesystem::path& dxc,const std::filesystem::path& source_dir,const wchar_t* entry,const std::filesystem::path& output) {
    std::wstring cmd=L"\""+dxc.wstring()+L"\" -nologo -T cs_6_0 -E "+entry+L" -I \""+source_dir.wstring()+L"\" -Fo \""+output.wstring()+L"\" \""+(source_dir/L"MeshletCullCS.hlsl").wstring()+L"\"";
    STARTUPINFOW si{}; si.cb=sizeof(si); PROCESS_INFORMATION pi{};
    if(!CreateProcessW(nullptr,cmd.data(),nullptr,nullptr,FALSE,CREATE_NO_WINDOW,nullptr,nullptr,&si,&pi)) throw std::runtime_error("CreateProcess(DXC) failed");
    WaitForSingleObject(pi.hProcess,INFINITE); DWORD code=1; GetExitCodeProcess(pi.hProcess,&code); CloseHandle(pi.hThread); CloseHandle(pi.hProcess);
    if(code!=0) throw std::runtime_error("DXC failed compiling MeshletCullCS.hlsl"); return read_file(output);
}

struct GpuResult { std::vector<uint32_t> flags,visible; uint32_t count=0; std::vector<double> gpu_us; double cpu_submit_us=0; double cpu_wait_us=0; size_t logical_bytes=0; };

static void append_uav_barriers(ID3D12GraphicsCommandList* list,const std::array<ID3D12Resource*,3>& resources) {
    std::array<D3D12_RESOURCE_BARRIER,3> barriers{};
    for(size_t i=0;i<resources.size();i++) { barriers[i].Type=D3D12_RESOURCE_BARRIER_TYPE_UAV; barriers[i].UAV.pResource=resources[i]; }
    list->ResourceBarrier(static_cast<UINT>(barriers.size()),barriers.data());
}

static GpuResult run_compute(ID3D12Device* device,ID3D12CommandQueue* queue,const Inputs& inputs,
                             ID3D12RootSignature* root,ID3D12PipelineState* classify_pso,ID3D12PipelineState* compact_pso,
                             const std::vector<uint8_t>& vertex_bytes,const std::vector<uint8_t>& meshlet_bytes,
                             const std::vector<uint8_t>& unique_bytes,const std::vector<uint8_t>& primitive_bytes,
                             const std::vector<uint8_t>& cull_bytes) {
    const uint32_t n=inputs.info.meshlet_count;
    const uint64_t flags_bytes=std::max<uint64_t>(4,uint64_t(n)*4), visible_bytes=std::max<uint64_t>(4,uint64_t(n)*4), count_bytes=4;
    const uint64_t query_offset=(flags_bytes+visible_bytes+count_bytes+7)&~uint64_t(7);
    constexpr UINT iterations=21;
    const uint64_t readback_size=query_offset+uint64_t(iterations)*16;
    auto cb0=upload(device,&inputs.constants,sizeof(inputs.constants));
    auto cb1=upload(device,&inputs.info,sizeof(inputs.info));
    auto cb2=upload(device,&inputs.instance,sizeof(inputs.instance));
    auto vb=upload(device,vertex_bytes.data(),vertex_bytes.size());
    auto mb=upload(device,meshlet_bytes.data(),meshlet_bytes.size());
    auto uib=upload(device,unique_bytes.data(),unique_bytes.size());
    auto pib=upload(device,primitive_bytes.data(),primitive_bytes.size());
    auto cdb=upload(device,cull_bytes.data(),cull_bytes.size());
    auto flags=default_uav(device,flags_bytes), visible=default_uav(device,visible_bytes), count=default_uav(device,count_bytes);
    const size_t logical_bytes=sizeof(inputs.constants)+sizeof(inputs.info)+sizeof(inputs.instance)+vertex_bytes.size()+meshlet_bytes.size()+unique_bytes.size()+primitive_bytes.size()+cull_bytes.size()+flags_bytes+visible_bytes+count_bytes;

    std::array<ID3D12Resource*,8> srvs={vb.Get(),mb.Get(),uib.Get(),pib.Get(),cdb.Get(),nullptr,nullptr,nullptr};
    // The sample's common HLSL maps t0..t4; b0..b2 and t0..t4 retain their
    // exact register identities. The five bound SRVs are the captured assets.
    ComPtr<ID3D12QueryHeap> queries; D3D12_QUERY_HEAP_DESC qd{}; qd.Type=D3D12_QUERY_HEAP_TYPE_TIMESTAMP; qd.Count=iterations*2;
    check(device->CreateQueryHeap(&qd,IID_PPV_ARGS(&queries)),"Create timestamp query heap");
    auto readback_desc=buffer_desc(readback_size); auto readback_props=heap(D3D12_HEAP_TYPE_READBACK);
    ComPtr<ID3D12Resource> readback; check(device->CreateCommittedResource(&readback_props,D3D12_HEAP_FLAG_NONE,&readback_desc,D3D12_RESOURCE_STATE_COPY_DEST,nullptr,IID_PPV_ARGS(&readback)),"Create compute readback");
    ComPtr<ID3D12CommandAllocator> allocator; check(device->CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_COMPUTE,IID_PPV_ARGS(&allocator)),"Create compute allocator");
    ComPtr<ID3D12GraphicsCommandList> list; check(device->CreateCommandList(0,D3D12_COMMAND_LIST_TYPE_COMPUTE,allocator.Get(),nullptr,IID_PPV_ARGS(&list)),"Create compute list");
    list->SetComputeRootSignature(root);
    list->SetComputeRootConstantBufferView(0,cb0->GetGPUVirtualAddress());
    list->SetComputeRootConstantBufferView(1,cb1->GetGPUVirtualAddress());
    list->SetComputeRootConstantBufferView(2,cb2->GetGPUVirtualAddress());
    for(UINT i=0;i<5;i++) list->SetComputeRootShaderResourceView(3+i,srvs[i]->GetGPUVirtualAddress());
    list->SetComputeRootUnorderedAccessView(8,flags->GetGPUVirtualAddress());
    list->SetComputeRootUnorderedAccessView(9,visible->GetGPUVirtualAddress());
    list->SetComputeRootUnorderedAccessView(10,count->GetGPUVirtualAddress());
    const UINT groups=(n+63)/64;
    constexpr UINT warmup_iterations=3;
    for(UINT iter=0;iter<warmup_iterations;iter++) {
        if(n) { list->SetPipelineState(classify_pso); list->Dispatch(groups,1,1); }
        D3D12_RESOURCE_BARRIER flags_barrier{}; flags_barrier.Type=D3D12_RESOURCE_BARRIER_TYPE_UAV; flags_barrier.UAV.pResource=flags.Get(); list->ResourceBarrier(1,&flags_barrier);
        list->SetPipelineState(compact_pso); list->Dispatch(1,1,1);
        append_uav_barriers(list.Get(),{flags.Get(),visible.Get(),count.Get()});
    }
    for(UINT iter=0;iter<iterations;iter++) {
        list->EndQuery(queries.Get(),D3D12_QUERY_TYPE_TIMESTAMP,iter*2);
        if(n) { list->SetPipelineState(classify_pso); list->Dispatch(groups,1,1); }
        D3D12_RESOURCE_BARRIER flags_barrier{}; flags_barrier.Type=D3D12_RESOURCE_BARRIER_TYPE_UAV; flags_barrier.UAV.pResource=flags.Get(); list->ResourceBarrier(1,&flags_barrier);
        list->SetPipelineState(compact_pso); list->Dispatch(1,1,1);
        list->EndQuery(queries.Get(),D3D12_QUERY_TYPE_TIMESTAMP,iter*2+1);
        if(iter+1<iterations) append_uav_barriers(list.Get(),{flags.Get(),visible.Get(),count.Get()});
    }
    std::array<D3D12_RESOURCE_BARRIER,3> transitions{};
    ID3D12Resource* outputs[]={flags.Get(),visible.Get(),count.Get()};
    for(size_t i=0;i<3;i++) { transitions[i].Type=D3D12_RESOURCE_BARRIER_TYPE_TRANSITION; transitions[i].Transition.pResource=outputs[i]; transitions[i].Transition.Subresource=D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES; transitions[i].Transition.StateBefore=D3D12_RESOURCE_STATE_UNORDERED_ACCESS; transitions[i].Transition.StateAfter=D3D12_RESOURCE_STATE_COPY_SOURCE; }
    list->ResourceBarrier(static_cast<UINT>(transitions.size()),transitions.data());
    list->CopyBufferRegion(readback.Get(),0,flags.Get(),0,flags_bytes);
    list->CopyBufferRegion(readback.Get(),flags_bytes,visible.Get(),0,visible_bytes);
    list->CopyBufferRegion(readback.Get(),flags_bytes+visible_bytes,count.Get(),0,count_bytes);
    list->ResolveQueryData(queries.Get(),D3D12_QUERY_TYPE_TIMESTAMP,0,iterations*2,readback.Get(),query_offset);
    check(list->Close(),"Close compute list");
    ComPtr<ID3D12Fence> fence; check(device->CreateFence(0,D3D12_FENCE_FLAG_NONE,IID_PPV_ARGS(&fence)),"Create compute fence");
    HANDLE event=CreateEventW(nullptr,FALSE,FALSE,nullptr); if(!event) throw std::runtime_error("CreateEvent failed");
    const auto cpu_start=Clock::now(); ID3D12CommandList* lists[]={list.Get()}; queue->ExecuteCommandLists(1,lists); const auto cpu_submit_end=Clock::now(); check(queue->Signal(fence.Get(),1),"Signal compute fence"); check(fence->SetEventOnCompletion(1,event),"SetEventOnCompletion");
    if(WaitForSingleObject(event,INFINITE)!=WAIT_OBJECT_0) throw std::runtime_error("WaitForSingleObject failed"); CloseHandle(event);
    const auto cpu_end=Clock::now();
    void* mapped=nullptr; D3D12_RANGE range{0,static_cast<SIZE_T>(readback_size)}; check(readback->Map(0,&range,&mapped),"Map compute results");
    auto* bytes=static_cast<uint8_t*>(mapped); GpuResult out; out.logical_bytes=logical_bytes; out.cpu_submit_us=std::chrono::duration<double,std::micro>(cpu_submit_end-cpu_start).count(); out.cpu_wait_us=std::chrono::duration<double,std::micro>(cpu_end-cpu_submit_end).count();
    out.flags.resize(n); out.visible.resize(n);
    if(n) { std::memcpy(out.flags.data(),bytes,n*4); std::memcpy(out.visible.data(),bytes+flags_bytes,n*4); }
    std::memcpy(&out.count,bytes+flags_bytes+visible_bytes,4); if(out.count>n) throw std::runtime_error("GPU count exceeded meshlet capacity"); out.visible.resize(out.count);
    std::vector<uint64_t> stamps(iterations*2); std::memcpy(stamps.data(),bytes+query_offset,stamps.size()*sizeof(uint64_t));
    D3D12_RANGE no_write{0,0}; readback->Unmap(0,&no_write);
    UINT64 frequency=0; check(queue->GetTimestampFrequency(&frequency),"GetTimestampFrequency");
    for(UINT i=0;i<iterations;i++) out.gpu_us.push_back(double(stamps[i*2+1]-stamps[i*2])*1.0e6/double(frequency));
    return out;
}

static double median(std::vector<double> values) { std::sort(values.begin(),values.end()); return values[values.size()/2]; }
static std::string list_string(const std::vector<uint32_t>& ids) { std::ostringstream s; s<<"["; for(size_t i=0;i<ids.size();i++){if(i)s<<",";s<<ids[i];} s<<"]"; return s.str(); }

template<class T> static std::vector<uint8_t> bytes_of(const std::vector<T>& v) {
    const auto* p=reinterpret_cast<const uint8_t*>(v.data()); return v.empty()?std::vector<uint8_t>{}:std::vector<uint8_t>(p,p+v.size()*sizeof(T));
}

#ifndef VEGA_COMPUTE_NO_ENTRY
int wmain(int argc,wchar_t** argv) try {
    if(argc!=5) { std::wcerr<<L"usage: vega_compute.exe <dxc.exe> <shader-dir> <warp-capture-dir> <output-dir>\n"; return 2; }
    const std::filesystem::path dxc(argv[1]), source_dir(argv[2]), capture_dir(argv[3]), output_dir(argv[4]); std::filesystem::create_directories(output_dir);
    if(!std::filesystem::exists(dxc)) throw std::runtime_error("DXC executable missing at the expected Windows SDK location");
    const auto cs_classify=compile_shader(dxc,source_dir,L"classify",output_dir/L"MeshletCullCS-classify.dxil");
    const auto cs_compact=compile_shader(dxc,source_dir,L"compact",output_dir/L"MeshletCullCS-compact.dxil");

    ComPtr<IDXGIFactory4> factory; check(CreateDXGIFactory2(0,IID_PPV_ARGS(&factory)),"CreateDXGIFactory2");
    ComPtr<IDXGIAdapter1> adapter; DXGI_ADAPTER_DESC1 adapter_desc{};
    for(UINT i=0;;i++) { ComPtr<IDXGIAdapter1> candidate; if(factory->EnumAdapters1(i,&candidate)==DXGI_ERROR_NOT_FOUND) break; check(candidate->GetDesc1(&adapter_desc),"Get adapter description");
        if(adapter_desc.VendorId==0x1002 && adapter_desc.DeviceId==0x1638 && (adapter_desc.Flags&DXGI_ADAPTER_FLAG_SOFTWARE)==0) { adapter=candidate; break; }
    }
    if(!adapter) throw std::runtime_error("physical AMD Vega adapter 1002:1638 not found; refusing software substitution");
    ComPtr<ID3D12Device> device; check(D3D12CreateDevice(adapter.Get(),D3D_FEATURE_LEVEL_12_0,IID_PPV_ARGS(&device)),"D3D12CreateDevice(AMD Vega)");
    if(device->GetAdapterLuid().LowPart!=adapter_desc.AdapterLuid.LowPart || device->GetAdapterLuid().HighPart!=adapter_desc.AdapterLuid.HighPart) throw std::runtime_error("device LUID does not match enumerated AMD adapter");
    D3D12_FEATURE_DATA_D3D12_OPTIONS7 opts{}; check(device->CheckFeatureSupport(D3D12_FEATURE_D3D12_OPTIONS7,&opts,sizeof(opts)),"CheckFeatureSupport(OPTIONS7)");
    if(opts.MeshShaderTier!=D3D12_MESH_SHADER_TIER_NOT_SUPPORTED) throw std::runtime_error("target adapter is not the expected Mesh Shader-unsupported Vega device");
    std::wcout<<L"Compute adapter: "<<adapter_desc.Description<<L" PCI=1002:1638 MeshShaderTier=NOT_SUPPORTED\n";

    std::array<D3D12_ROOT_PARAMETER,11> params{};
    for(UINT i=0;i<3;i++){params[i].ParameterType=D3D12_ROOT_PARAMETER_TYPE_CBV;params[i].Descriptor.ShaderRegister=i;params[i].ShaderVisibility=D3D12_SHADER_VISIBILITY_ALL;}
    for(UINT i=0;i<5;i++){params[i+3].ParameterType=D3D12_ROOT_PARAMETER_TYPE_SRV;params[i+3].Descriptor.ShaderRegister=i;params[i+3].ShaderVisibility=D3D12_SHADER_VISIBILITY_ALL;}
    for(UINT i=0;i<3;i++){params[i+8].ParameterType=D3D12_ROOT_PARAMETER_TYPE_UAV;params[i+8].Descriptor.ShaderRegister=i;params[i+8].ShaderVisibility=D3D12_SHADER_VISIBILITY_ALL;}
    D3D12_ROOT_SIGNATURE_DESC root_desc{};root_desc.NumParameters=static_cast<UINT>(params.size());root_desc.pParameters=params.data();
    ComPtr<ID3DBlob> root_blob,root_error;check(D3D12SerializeRootSignature(&root_desc,D3D_ROOT_SIGNATURE_VERSION_1,&root_blob,&root_error),"Serialize compute root signature");
    ComPtr<ID3D12RootSignature> root;check(device->CreateRootSignature(0,root_blob->GetBufferPointer(),root_blob->GetBufferSize(),IID_PPV_ARGS(&root)),"Create compute root signature");
    auto make_pso=[&](const std::vector<uint8_t>& code){D3D12_COMPUTE_PIPELINE_STATE_DESC d{};d.pRootSignature=root.Get();d.CS={code.data(),code.size()};ComPtr<ID3D12PipelineState> p;check(device->CreateComputePipelineState(&d,IID_PPV_ARGS(&p)),"Create compute PSO");return p;};
    auto classify_pso=make_pso(cs_classify),compact_pso=make_pso(cs_compact);
    D3D12_COMMAND_QUEUE_DESC qd{};qd.Type=D3D12_COMMAND_LIST_TYPE_COMPUTE;ComPtr<ID3D12CommandQueue> queue;check(device->CreateCommandQueue(&qd,IID_PPV_ARGS(&queue)),"Create compute queue");

    Inputs base=load_inputs(capture_dir);
    const auto reference_ids=load_array<uint32_t>(capture_dir/L"visible_meshlets.bin");
    auto ref_result=read_file(capture_dir/L"result.txt");
    const std::string ref_text(ref_result.begin(),ref_result.end());
    if(ref_text.find("meshlet_1_color_pixels=1038")==std::string::npos) throw std::runtime_error("WARP reference output does not contain expected meshlet-1 visibility color");
    auto vbbytes=bytes_of(base.vertices),mbbytes=bytes_of(base.meshlets),uibytes=bytes_of(base.unique_indices),pibytes=bytes_of(base.primitive_indices);

    struct Scenario { std::string name; Inputs inputs; };
    std::vector<Scenario> cases;
    cases.push_back({"partially_visible",base});
    Inputs all_visible=base; all_visible.vertices[0].position[0]=-0.75f;all_visible.vertices[0].position[1]=-0.4f;all_visible.vertices[1].position[0]=-0.25f;all_visible.vertices[1].position[1]=-0.4f;all_visible.vertices[2].position[0]=-0.5f;all_visible.vertices[2].position[1]=0.0f;
    all_visible.cull_data[0].sphere[0]=-0.5f;all_visible.cull_data[0].sphere[1]=-0.2f;all_visible.cull_data[0].sphere[3]=0.4f;all_visible.cull_data[0].normal_cone=0xff000000u;
    cases.push_back({"all_visible",all_visible});
    Inputs all_culled=base; all_culled.cull_data[1].sphere[0]=3.0f; for(size_t i=3;i<6;i++) all_culled.vertices[i].position[0]+=3.0f;
    cases.push_back({"all_culled",all_culled});
    Inputs empty=base; empty.info.meshlet_count=0; cases.push_back({"empty",empty});
    Inputs cone=all_visible; cone.cull_data[0].normal_cone=0x00ff8080u; for(size_t i=0;i<3;i++) cone.vertices[i].normal[2]=1.0f;
    cases.push_back({"normal_cone_culled",cone});

    constexpr UINT warmup_iterations=3;
    std::ofstream results(output_dir/L"compute_results.json"); results<<"{\n  \"adapter\":\"AMD 1002:1638\",\n  \"native_mesh_shader_required\":false,\n  \"cases\":[\n";
    for(size_t ci=0;ci<cases.size();ci++) {
        Inputs& in=cases[ci].inputs; auto expected=cpu_visible(in);
        const auto vertex=bytes_of(in.vertices),meshlet=bytes_of(in.meshlets),cull=bytes_of(in.cull_data);
        auto gpu=run_compute(device.Get(),queue.Get(),in,root.Get(),classify_pso.Get(),compact_pso.Get(),vertex,meshlet,uibytes,pibytes,cull);
        std::vector<uint32_t> expected_flags(in.info.meshlet_count); for(uint32_t id:expected) expected_flags[id]=1;
        if(gpu.visible!=expected) throw std::runtime_error(cases[ci].name+": GPU visible list differs from CPU reference: GPU="+list_string(gpu.visible)+" CPU="+list_string(expected));
        if(gpu.flags!=expected_flags || gpu.count!=expected.size()) throw std::runtime_error(cases[ci].name+": GPU flags/count differ from CPU reference");
        if(ci==0 && gpu.visible!=reference_ids) throw std::runtime_error("sample fixture GPU visibility differs from WARP-observable meshlet list");
        const auto base_name=cases[ci].name;
        write_file(output_dir/(base_name+"_flags.bin"),gpu.flags); write_file(output_dir/(base_name+"_visible.bin"),gpu.visible);
        std::ofstream summary(output_dir/(base_name+".txt"));
        summary<<"visible="<<list_string(gpu.visible)<<"\ncount="<<gpu.count<<"\n"
               <<"median_gpu_us="<<median(gpu.gpu_us)<<"\nworst_gpu_us="<<*std::max_element(gpu.gpu_us.begin(),gpu.gpu_us.end())<<"\n"
               <<"cpu_submit_us="<<gpu.cpu_submit_us<<"\ncpu_wait_us="<<gpu.cpu_wait_us<<"\nlogical_buffer_payload_bytes="<<gpu.logical_bytes<<"\nwarmup_iterations="<<warmup_iterations<<"\nmeasured_iterations="<<gpu.gpu_us.size()<<"\n";
        results<<"    {\"name\":\""<<base_name<<"\",\"visible\":"<<list_string(gpu.visible)<<",\"count\":"<<gpu.count
               <<",\"median_gpu_us\":"<<median(gpu.gpu_us)<<",\"worst_gpu_us\":"<<*std::max_element(gpu.gpu_us.begin(),gpu.gpu_us.end())
               <<",\"cpu_submit_us\":"<<gpu.cpu_submit_us<<",\"cpu_wait_us\":"<<gpu.cpu_wait_us<<",\"logical_buffer_payload_bytes\":"<<gpu.logical_bytes<<"}"<<(ci+1<cases.size()?",":"")<<"\n";
        std::cout<<base_name<<" visible="<<list_string(gpu.visible)<<" count="<<gpu.count<<" median/worst_gpu_us="<<median(gpu.gpu_us)<<"/"<<*std::max_element(gpu.gpu_us.begin(),gpu.gpu_us.end())<<" cpu_submit_us="<<gpu.cpu_submit_us<<" buffer_payload_bytes="<<gpu.logical_bytes<<"\n";
    }
    results<<"  ]\n}\n";
    return 0;
} catch(const std::exception& e) { std::cerr<<"FAIL: "<<e.what()<<"\n"; return 1; }
#endif
