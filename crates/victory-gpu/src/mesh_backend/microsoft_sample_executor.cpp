// End-to-end Vega compute-to-draw validation for the MIT-licensed Microsoft
// Meshlet Culling sample. Shared capture parsing, CPU culling reference, and
// adapter/resource helpers are reused from the Phase 8.3.3 compute harness.
#define VEGA_COMPUTE_NO_ENTRY
#include "../../../../tests/fixtures/microsoft_meshlet_cull/vega_compute.cpp"
#include "../../../../tests/fixtures/microsoft_meshlet_cull/DeviceBufferPool.cpp"
#ifdef min
#undef min
#endif
#ifdef max
#undef max
#endif

struct GeneratedVertexCpu {
    float position_hs[4];
    float position_vs[3];
    float normal[3];
    uint32_t meshlet_index;
};
static_assert(sizeof(GeneratedVertexCpu)==44);

struct DrawArgsCpu {
    uint32_t index_count;
    uint32_t instance_count;
    uint32_t start_index;
    int32_t base_vertex;
    uint32_t start_instance;
};
static_assert(sizeof(DrawArgsCpu)==20);

static std::vector<uint8_t> compile_hlsl(const std::filesystem::path& dxc,
                                         const std::filesystem::path& source,
                                         const wchar_t* profile,
                                         const wchar_t* entry,
                                         const std::filesystem::path& output) {
    std::wstring cmd=L"\""+dxc.wstring()+L"\" -nologo -T "+profile+L" -E "+entry+
        L" -I \""+source.parent_path().wstring()+L"\" -Fo \""+output.wstring()+L"\" \""+source.wstring()+L"\"";
    STARTUPINFOW si{}; si.cb=sizeof(si); PROCESS_INFORMATION pi{};
    if(!CreateProcessW(nullptr,cmd.data(),nullptr,nullptr,FALSE,CREATE_NO_WINDOW,nullptr,nullptr,&si,&pi))
        throw std::runtime_error("CreateProcess(DXC) failed");
    if(WaitForSingleObject(pi.hProcess,INFINITE)!=WAIT_OBJECT_0) throw std::runtime_error("DXC wait failed");
    DWORD code=1; GetExitCodeProcess(pi.hProcess,&code); CloseHandle(pi.hThread); CloseHandle(pi.hProcess);
    if(code!=0) throw std::runtime_error("DXC failed compiling "+source.filename().string());
    return read_file(output);
}

static ComPtr<ID3D12Resource> readback_buffer(ID3D12Device* device,UINT64 bytes) {
    const auto props=heap(D3D12_HEAP_TYPE_READBACK); const auto desc=buffer_desc(bytes);
    ComPtr<ID3D12Resource> resource;
    check(device->CreateCommittedResource(&props,D3D12_HEAP_FLAG_NONE,&desc,D3D12_RESOURCE_STATE_COPY_DEST,nullptr,IID_PPV_ARGS(&resource)),"Create readback buffer");
    return resource;
}

static UINT64 allocation_size(ID3D12Device* device,const D3D12_RESOURCE_DESC& desc) {
    const auto info=device->GetResourceAllocationInfo(0,1,&desc);
    if(info.SizeInBytes==UINT64_MAX) throw std::runtime_error("GetResourceAllocationInfo failed");
    return info.SizeInBytes;
}

static ComPtr<ID3D12RootSignature> root_signature(ID3D12Device* device,
                                                 const std::vector<D3D12_ROOT_PARAMETER>& params,
                                                 D3D12_ROOT_SIGNATURE_FLAGS flags=D3D12_ROOT_SIGNATURE_FLAG_NONE) {
    D3D12_ROOT_SIGNATURE_DESC desc{}; desc.NumParameters=static_cast<UINT>(params.size()); desc.pParameters=params.data(); desc.Flags=flags;
    ComPtr<ID3DBlob> blob,error;
    check(D3D12SerializeRootSignature(&desc,D3D_ROOT_SIGNATURE_VERSION_1,&blob,&error),"Serialize root signature");
    ComPtr<ID3D12RootSignature> root;
    check(device->CreateRootSignature(0,blob->GetBufferPointer(),blob->GetBufferSize(),IID_PPV_ARGS(&root)),"Create root signature");
    return root;
}

static std::vector<D3D12_ROOT_PARAMETER> common_root_params(UINT srvs,UINT uavs) {
    std::vector<D3D12_ROOT_PARAMETER> params(3+srvs+uavs);
    for(UINT i=0;i<3;i++){params[i].ParameterType=D3D12_ROOT_PARAMETER_TYPE_CBV;params[i].Descriptor.ShaderRegister=i;params[i].ShaderVisibility=D3D12_SHADER_VISIBILITY_ALL;}
    for(UINT i=0;i<srvs;i++){auto& p=params[3+i];p.ParameterType=D3D12_ROOT_PARAMETER_TYPE_SRV;p.Descriptor.ShaderRegister=i;p.ShaderVisibility=D3D12_SHADER_VISIBILITY_ALL;}
    for(UINT i=0;i<uavs;i++){auto& p=params[3+srvs+i];p.ParameterType=D3D12_ROOT_PARAMETER_TYPE_UAV;p.Descriptor.ShaderRegister=i;p.ShaderVisibility=D3D12_SHADER_VISIBILITY_ALL;}
    return params;
}

static std::array<float,4> mul_row4(const std::array<float,4>& v,const float m[16]) {
    std::array<float,4> out{};
    // HLSL constant-buffer matrices use column-major packing by default. The
    // captured DirectX::XMFLOAT4X4 bytes therefore appear transposed to HLSL.
    for(int col=0;col<4;col++) for(int row=0;row<4;row++) out[col]+=v[row]*m[col*4+row];
    return out;
}

static std::vector<GeneratedVertexCpu> cpu_generate(const Inputs& inputs,const std::vector<uint32_t>& visible) {
    std::vector<GeneratedVertexCpu> vertices;
    for(uint32_t meshlet_index:visible) {
        if(meshlet_index>=inputs.info.meshlet_count) throw std::runtime_error("CPU reference meshlet ID out of range");
        const auto& meshlet=inputs.meshlets[meshlet_index];
        if(inputs.info.index_size!=4) throw std::runtime_error("CPU reference currently validates the captured 32-bit-index fixture only");
        if(uint64_t(meshlet.vert_offset)+meshlet.vert_count>inputs.unique_indices.size() ||
           uint64_t(meshlet.prim_offset)+meshlet.prim_count>inputs.primitive_indices.size())
            throw std::runtime_error("meshlet geometry range exceeds captured source buffers");
        for(uint32_t local=0;local<meshlet.vert_count;local++) {
            const uint32_t source_index=inputs.unique_indices[meshlet.vert_offset+local];
            if(source_index>=inputs.vertices.size()) throw std::runtime_error("unique vertex index exceeds source vertex buffer");
            const auto& source=inputs.vertices[source_index];
            const auto position_ws=mul_row4({source.position[0],source.position[1],source.position[2],1.0f},inputs.instance.world);
            const auto position_vs=mul_row4(position_ws,inputs.constants.view);
            const auto position_hs=mul_row4(position_ws,inputs.constants.view_proj);
            const auto normal=mul_row4({source.normal[0],source.normal[1],source.normal[2],0.0f},inputs.instance.world_inv_trans);
            GeneratedVertexCpu v{};
            std::copy(position_hs.begin(),position_hs.end(),v.position_hs);
            std::copy_n(position_vs.begin(),3,v.position_vs);
            std::copy_n(normal.begin(),3,v.normal);
            v.meshlet_index=meshlet_index;
            vertices.push_back(v);
        }
    }
    return vertices;
}

static std::vector<uint32_t> cpu_indices(const Inputs& inputs,const std::vector<uint32_t>& visible) {
    std::vector<uint32_t> indices; uint32_t vertex_base=0;
    for(uint32_t meshlet_index:visible) {
        const auto& meshlet=inputs.meshlets.at(meshlet_index);
        for(uint32_t prim=0;prim<meshlet.prim_count;prim++) {
            const uint32_t packed=inputs.primitive_indices.at(meshlet.prim_offset+prim);
            indices.push_back(vertex_base+(packed&0x3ff));
            indices.push_back(vertex_base+((packed>>10)&0x3ff));
            indices.push_back(vertex_base+((packed>>20)&0x3ff));
        }
        vertex_base+=meshlet.vert_count;
    }
    return indices;
}

static std::vector<uint8_t> map_bytes(ID3D12Resource* resource,UINT64 bytes) {
    void* ptr=nullptr; D3D12_RANGE range{0,static_cast<SIZE_T>(bytes)};
    check(resource->Map(0,&range,&ptr),"Map readback resource");
    std::vector<uint8_t> data(static_cast<size_t>(bytes)); if(bytes) std::memcpy(data.data(),ptr,static_cast<size_t>(bytes));
    D3D12_RANGE no_write{0,0}; resource->Unmap(0,&no_write); return data;
}

static std::string narrow_ascii(const std::wstring& value) {
    std::string result;result.reserve(value.size());
    for(wchar_t c:value)result.push_back(static_cast<char>(c));
    return result;
}

static std::string runtime_error;

static int run_vega_draw(const std::filesystem::path& dxc,
                         const std::filesystem::path& source_dir,
                         const std::filesystem::path& capture_dir,
                         const std::filesystem::path& output_dir,
                         const std::wstring& requested_mode,
                         ID3D12Device* existing_device=nullptr,
                         ID3D12CommandQueue* existing_queue=nullptr) try {
    runtime_error.clear();
    if(requested_mode!=L"serial"&&requested_mode!=L"parallel"&&requested_mode!=L"adaptive")throw std::runtime_error("unknown geometry mode; expected serial, parallel, or adaptive");
    std::filesystem::create_directories(output_dir);
    for(const wchar_t* name:{L"vertices.bin",L"meshlets.bin",L"unique_indices.bin",L"primitive_indices.bin",L"cull_data.bin",L"mesh_info.bin",L"constants.bin",L"instance.bin",L"visible_meshlets.bin",L"reference.rgba",L"result.txt"})
        if(!std::filesystem::exists(capture_dir/name)) throw std::runtime_error("required WARP fixture capture is missing");
    Inputs inputs=load_inputs(capture_dir);
    if(inputs.info.meshlet_count>32768 || inputs.info.index_size!=4) throw std::runtime_error("unsupported sample workload: this implementation supports up to 32768 meshlets with 32-bit global indices");
    for(const auto& meshlet:inputs.meshlets){
        if(meshlet.vert_count>64||meshlet.prim_count>126)throw std::runtime_error("unsupported meshlet exceeds the Microsoft sample's 64-vertex or 126-primitive output limit");
        if(uint64_t(meshlet.vert_offset)+meshlet.vert_count>inputs.unique_indices.size()||uint64_t(meshlet.prim_offset)+meshlet.prim_count>inputs.primitive_indices.size())throw std::runtime_error("unsupported meshlet range exceeds its captured source buffer");
        for(uint32_t p=0;p<meshlet.prim_count;p++){const uint32_t packed=inputs.primitive_indices[meshlet.prim_offset+p];if(((packed&0x3ff)>=meshlet.vert_count)||(((packed>>10)&0x3ff)>=meshlet.vert_count)||(((packed>>20)&0x3ff)>=meshlet.vert_count))throw std::runtime_error("unsupported primitive references a local vertex outside its meshlet");}
    }
    const auto warp_ids=load_array<uint32_t>(capture_dir/L"visible_meshlets.bin");
    const auto warp_pixels=read_file(capture_dir/L"reference.rgba");
    const auto warp_text=read_file(capture_dir/L"result.txt");
    const std::string warp_summary(warp_text.begin(),warp_text.end());
    const bool baseline_fixture=inputs.info.meshlet_count==2&&warp_summary.find("mode=fixture")!=std::string::npos;
    if(warp_pixels.size()!=64*64*4 || (baseline_fixture&&warp_summary.find("fnv1a64=61387f89966344b2")==std::string::npos))
        throw std::runtime_error("WARP reference does not match the expected deterministic RGBA8 fixture output");
    const auto cpu_ids=cpu_visible(inputs);
    if(cpu_ids!=warp_ids || (baseline_fixture&&cpu_ids!=std::vector<uint32_t>{1})) throw std::runtime_error("CPU/WARP fixture visible meshlet references disagree");
    // Adaptive mode remains available to the standalone measurement harness.
    // The runtime bridge requests "parallel" explicitly and never uses the CPU
    // reference visibility list to select its GPU execution path.
    const uint32_t serial_crossover_visible_meshlets=4;
    const std::wstring geometry_mode=requested_mode==L"adaptive"
        ? (cpu_ids.size()<=serial_crossover_visible_meshlets?L"serial":L"parallel")
        : requested_mode;
    const auto cpu_vertices=cpu_generate(inputs,cpu_ids);
    const auto cpu_index_data=cpu_indices(inputs,cpu_ids);
    if(cpu_index_data.size()%3) throw std::runtime_error("CPU reference index count is not triangle-list aligned");
    const DrawArgsCpu expected_args{static_cast<uint32_t>(cpu_index_data.size()),1,0,0,0};

    const auto cull_flags=compile_shader(dxc,source_dir,L"classify",output_dir/L"MeshletCullCS-classify.dxil");
    const auto cull_compact=compile_shader(dxc,source_dir,L"compact",output_dir/L"MeshletCullCS-compact.dxil");
    const auto geometry_count=compile_hlsl(dxc,source_dir/L"MeshletGeometryCS.hlsl",L"cs_6_0",L"countMeshlets",output_dir/L"MeshletGeometryCS-count.dxil");
    const auto geometry_scan=compile_hlsl(dxc,source_dir/L"MeshletGeometryCS.hlsl",L"cs_6_0",L"scanLocal",output_dir/L"MeshletGeometryCS-scan.dxil");
    const auto geometry_blocks=compile_hlsl(dxc,source_dir/L"MeshletGeometryCS.hlsl",L"cs_6_0",L"scanBlocks",output_dir/L"MeshletGeometryCS-blocks.dxil");
    const auto geometry_scatter=compile_hlsl(dxc,source_dir/L"MeshletGeometryCS.hlsl",L"cs_6_0",L"scatter",output_dir/L"MeshletGeometryCS-scatter.dxil");
    const auto geometry_serial=compile_hlsl(dxc,source_dir/L"MeshletGeometryCS.hlsl",L"cs_6_0",L"generateSerial",output_dir/L"MeshletGeometryCS-serial.dxil");
    const auto vertex_code=compile_hlsl(dxc,source_dir/L"MeshletVS.hlsl",L"vs_6_0",L"main",output_dir/L"MeshletVS.dxil");
    const auto pixel_code=compile_hlsl(dxc,source_dir/L"MeshletPSVega.hlsl",L"ps_6_0",L"main",output_dir/L"MeshletPSVega.dxil");

    ComPtr<ID3D12Debug> debug; if(!existing_device && SUCCEEDED(D3D12GetDebugInterface(IID_PPV_ARGS(&debug)))) debug->EnableDebugLayer();
    ComPtr<IDXGIFactory4> factory;check(CreateDXGIFactory2(0,IID_PPV_ARGS(&factory)),"CreateDXGIFactory2");
    ComPtr<ID3D12Device> device;
    ComPtr<ID3D12CommandQueue> queue;
    if(existing_device){
        device=existing_device;
        if(!existing_queue)throw std::runtime_error("runtime direct queue is required");
        queue=existing_queue;
    }else{
        ComPtr<IDXGIAdapter1> selected;DXGI_ADAPTER_DESC1 selected_desc{};
        for(UINT i=0;;i++){ComPtr<IDXGIAdapter1> a;if(factory->EnumAdapters1(i,&a)==DXGI_ERROR_NOT_FOUND)break;DXGI_ADAPTER_DESC1 d{};check(a->GetDesc1(&d),"GetDesc1");if(d.VendorId==0x1002&&d.DeviceId==0x1638&&(d.Flags&DXGI_ADAPTER_FLAG_SOFTWARE)==0){selected=a;selected_desc=d;break;}}
        if(!selected) throw std::runtime_error("physical AMD Vega adapter 1002:1638 not found; refusing software substitution");
        check(D3D12CreateDevice(selected.Get(),D3D_FEATURE_LEVEL_12_0,IID_PPV_ARGS(&device)),"D3D12CreateDevice(AMD Vega)");
        const auto luid=device->GetAdapterLuid();if(luid.LowPart!=selected_desc.AdapterLuid.LowPart||luid.HighPart!=selected_desc.AdapterLuid.HighPart)throw std::runtime_error("created device LUID differs from selected AMD adapter");
    }
    ComPtr<IDXGIAdapter1> adapter;check(factory->EnumAdapterByLuid(device->GetAdapterLuid(),IID_PPV_ARGS(&adapter)),"EnumAdapterByLuid(runtime device)");
    DXGI_ADAPTER_DESC1 adapter_desc{};check(adapter->GetDesc1(&adapter_desc),"GetDesc1(runtime device)");
    if(adapter_desc.VendorId!=0x1002||adapter_desc.DeviceId!=0x1638||(adapter_desc.Flags&DXGI_ADAPTER_FLAG_SOFTWARE)!=0)throw std::runtime_error("runtime Host device is not physical AMD adapter 1002:1638; refusing substitution");
    D3D12_FEATURE_DATA_D3D12_OPTIONS7 opts{};check(device->CheckFeatureSupport(D3D12_FEATURE_D3D12_OPTIONS7,&opts,sizeof(opts)),"CheckFeatureSupport(OPTIONS7)");
    if(opts.MeshShaderTier!=D3D12_MESH_SHADER_TIER_NOT_SUPPORTED)throw std::runtime_error("expected mesh-shader-unsupported Vega adapter; refusing different device");
    std::wcout<<L"Rendering adapter: "<<adapter_desc.Description<<L" PCI=1002:1638 MeshShaderTier=NOT_SUPPORTED\n";

    const auto cull_params=common_root_params(5,3);auto cull_root=root_signature(device.Get(),cull_params);
    const auto geometry_params=common_root_params(7,5);auto geometry_root=root_signature(device.Get(),geometry_params);
    const auto graphics_params=common_root_params(5,0);auto graphics_root=root_signature(device.Get(),graphics_params,D3D12_ROOT_SIGNATURE_FLAG_ALLOW_INPUT_ASSEMBLER_INPUT_LAYOUT);
    auto compute_pso=[&](ID3D12RootSignature* root,const std::vector<uint8_t>& code){D3D12_COMPUTE_PIPELINE_STATE_DESC d{};d.pRootSignature=root;d.CS={code.data(),code.size()};ComPtr<ID3D12PipelineState> p;check(device->CreateComputePipelineState(&d,IID_PPV_ARGS(&p)),"Create compute PSO");return p;};
    const auto classify_pso=compute_pso(cull_root.Get(),cull_flags),compact_pso=compute_pso(cull_root.Get(),cull_compact);
    const auto geometry_count_pso=compute_pso(geometry_root.Get(),geometry_count),geometry_scan_pso=compute_pso(geometry_root.Get(),geometry_scan),geometry_blocks_pso=compute_pso(geometry_root.Get(),geometry_blocks),geometry_scatter_pso=compute_pso(geometry_root.Get(),geometry_scatter);
    const auto geometry_serial_pso=compute_pso(geometry_root.Get(),geometry_serial);

    std::vector<D3D12_INPUT_ELEMENT_DESC> input_layout={
        {"POSITION",0,DXGI_FORMAT_R32G32B32A32_FLOAT,0,0,D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA,0},
        {"POSITION",1,DXGI_FORMAT_R32G32B32_FLOAT,0,16,D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA,0},
        {"NORMAL",0,DXGI_FORMAT_R32G32B32_FLOAT,0,28,D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA,0},
        {"COLOR",0,DXGI_FORMAT_R32_UINT,0,40,D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA,0}};
    D3D12_GRAPHICS_PIPELINE_STATE_DESC gp{};gp.pRootSignature=graphics_root.Get();gp.VS={vertex_code.data(),vertex_code.size()};gp.PS={pixel_code.data(),pixel_code.size()};
    gp.BlendState.AlphaToCoverageEnable=FALSE;gp.BlendState.IndependentBlendEnable=FALSE;gp.BlendState.RenderTarget[0].RenderTargetWriteMask=D3D12_COLOR_WRITE_ENABLE_ALL;
    gp.SampleMask=UINT_MAX;gp.RasterizerState.FillMode=D3D12_FILL_MODE_SOLID;gp.RasterizerState.CullMode=D3D12_CULL_MODE_NONE;gp.RasterizerState.DepthClipEnable=TRUE;
    gp.DepthStencilState.DepthEnable=FALSE;gp.DepthStencilState.DepthWriteMask=D3D12_DEPTH_WRITE_MASK_ZERO;gp.DepthStencilState.DepthFunc=D3D12_COMPARISON_FUNC_ALWAYS;gp.DepthStencilState.StencilEnable=FALSE;
    gp.InputLayout={input_layout.data(),static_cast<UINT>(input_layout.size())};gp.PrimitiveTopologyType=D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE;
    gp.NumRenderTargets=1;gp.RTVFormats[0]=DXGI_FORMAT_R8G8B8A8_UNORM;gp.SampleDesc.Count=1;
    ComPtr<ID3D12PipelineState> graphics_pso;const HRESULT graphics_hr=device->CreateGraphicsPipelineState(&gp,IID_PPV_ARGS(&graphics_pso));
    if(FAILED(graphics_hr)){
        std::cerr<<"Create conventional graphics PSO failed: 0x"<<std::hex<<static_cast<unsigned long>(graphics_hr)<<"\n";
        ComPtr<ID3D12InfoQueue> info;if(SUCCEEDED(device.As(&info))){for(UINT64 i=0;i<info->GetNumStoredMessages();i++){SIZE_T bytes=0;info->GetMessage(i,nullptr,&bytes);std::vector<uint8_t> storage(bytes);auto* message=reinterpret_cast<D3D12_MESSAGE*>(storage.data());if(SUCCEEDED(info->GetMessage(i,message,&bytes)))std::cerr<<message->pDescription<<"\n";}}
        throw std::runtime_error("Create conventional graphics PSO");
    }

    if(!queue){D3D12_COMMAND_QUEUE_DESC qd{};qd.Type=D3D12_COMMAND_LIST_TYPE_DIRECT;check(device->CreateCommandQueue(&qd,IID_PPV_ARGS(&queue)),"Create direct queue");}
    if(queue->GetDesc().Type!=D3D12_COMMAND_LIST_TYPE_DIRECT)throw std::runtime_error("runtime Host queue is not a D3D12 direct queue");
    ComPtr<ID3D12Device> queue_device;check(queue->GetDevice(IID_PPV_ARGS(&queue_device)),"GetDevice(runtime queue)");if(queue_device->GetAdapterLuid().LowPart!=device->GetAdapterLuid().LowPart||queue_device->GetAdapterLuid().HighPart!=device->GetAdapterLuid().HighPart)throw std::runtime_error("runtime queue and device adapter LUIDs differ");
    D3D12_COMMAND_SIGNATURE_DESC sig_desc{};D3D12_INDIRECT_ARGUMENT_DESC arg{};arg.Type=D3D12_INDIRECT_ARGUMENT_TYPE_DRAW_INDEXED;sig_desc.ByteStride=sizeof(D3D12_DRAW_INDEXED_ARGUMENTS);sig_desc.NumArgumentDescs=1;sig_desc.pArgumentDescs=&arg;
    ComPtr<ID3D12CommandSignature> command_signature;check(device->CreateCommandSignature(&sig_desc,nullptr,IID_PPV_ARGS(&command_signature)),"Create DRAW_INDEXED command signature");

    auto cb0=upload(device.Get(),&inputs.constants,sizeof(inputs.constants));auto cb1=upload(device.Get(),&inputs.info,sizeof(inputs.info));auto cb2=upload(device.Get(),&inputs.instance,sizeof(inputs.instance));
    auto vb=upload(device.Get(),inputs.vertices.data(),inputs.vertices.size()*sizeof(Vertex));auto mb=upload(device.Get(),inputs.meshlets.data(),inputs.meshlets.size()*sizeof(Meshlet));
    auto uib=upload(device.Get(),inputs.unique_indices.data(),inputs.unique_indices.size()*sizeof(uint32_t));auto pib=upload(device.Get(),inputs.primitive_indices.data(),inputs.primitive_indices.size()*sizeof(uint32_t));auto cdb=upload(device.Get(),inputs.cull_data.data(),inputs.cull_data.size()*sizeof(CullData));
    DeviceBufferPool sample_pool(device.Get());
    const UINT vertex_capacity=static_cast<UINT>(std::accumulate(inputs.meshlets.begin(),inputs.meshlets.end(),uint64_t(0),[](uint64_t n,const Meshlet& m){return n+m.vert_count;}));
    const UINT index_capacity=static_cast<UINT>(std::accumulate(inputs.meshlets.begin(),inputs.meshlets.end(),uint64_t(0),[](uint64_t n,const Meshlet& m){return n+uint64_t(m.prim_count)*3;}));
    if(cpu_vertices.size()>vertex_capacity||cpu_index_data.size()>index_capacity)throw std::runtime_error("CPU expected output exceeds dynamic GPU buffer capacities");
    const UINT64 flags_bytes=std::max<UINT64>(4,UINT64(inputs.info.meshlet_count)*4),visible_bytes=std::max<UINT64>(4,UINT64(inputs.info.meshlet_count)*4);
    const auto uav=D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS;
    auto flags_lease=sample_pool.acquire("visibility-flags",flags_bytes,uav,D3D12_RESOURCE_STATE_UNORDERED_ACCESS);auto flags=flags_lease.resource;
    auto visible_lease=sample_pool.acquire("visible-meshlets",visible_bytes,uav,D3D12_RESOURCE_STATE_UNORDERED_ACCESS);auto visible=visible_lease.resource;
    auto visible_count_lease=sample_pool.acquire("visible-count",4,uav,D3D12_RESOURCE_STATE_UNORDERED_ACCESS);auto visible_count=visible_count_lease.resource;
    const bool uses_parallel_geometry=geometry_mode!=L"serial";
    const UINT64 meta_bytes=uses_parallel_geometry?std::max<UINT64>(16,UINT64(inputs.info.meshlet_count)*16):16;
    const UINT64 block_bytes=uses_parallel_geometry?std::max<UINT64>(16,((UINT64(inputs.info.meshlet_count)+255)/256)*16):16;
    auto meshlet_offsets_lease=sample_pool.acquire("meshlet-offsets",meta_bytes,uav,D3D12_RESOURCE_STATE_UNORDERED_ACCESS);auto meshlet_offsets=meshlet_offsets_lease.resource;
    auto block_offsets_lease=sample_pool.acquire("block-offsets",block_bytes,uav,D3D12_RESOURCE_STATE_UNORDERED_ACCESS);auto block_offsets=block_offsets_lease.resource;
    const UINT64 out_vb_bytes=std::max<UINT64>(4,UINT64(vertex_capacity)*sizeof(GeneratedVertexCpu)),out_ib_bytes=std::max<UINT64>(4,UINT64(index_capacity)*4);
    auto generated_vb_lease=sample_pool.acquire("generated-vertices",out_vb_bytes,uav,D3D12_RESOURCE_STATE_UNORDERED_ACCESS);auto generated_vb=generated_vb_lease.resource;
    auto generated_ib_lease=sample_pool.acquire("generated-indices",out_ib_bytes,uav,D3D12_RESOURCE_STATE_UNORDERED_ACCESS);auto generated_ib=generated_ib_lease.resource;
    auto draw_args_lease=sample_pool.acquire("indirect-arguments",sizeof(DrawArgsCpu),uav,D3D12_RESOURCE_STATE_UNORDERED_ACCESS);auto draw_args=draw_args_lease.resource;

    D3D12_RESOURCE_DESC tex{};tex.Dimension=D3D12_RESOURCE_DIMENSION_TEXTURE2D;tex.Width=64;tex.Height=64;tex.DepthOrArraySize=1;tex.MipLevels=1;tex.Format=DXGI_FORMAT_R8G8B8A8_UNORM;tex.SampleDesc.Count=1;tex.Layout=D3D12_TEXTURE_LAYOUT_UNKNOWN;tex.Flags=D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET;
    D3D12_CLEAR_VALUE clear{};clear.Format=tex.Format;clear.Color[0]=0.02f;clear.Color[1]=0.02f;clear.Color[2]=0.02f;clear.Color[3]=1;
    const auto default_heap=heap(D3D12_HEAP_TYPE_DEFAULT);ComPtr<ID3D12Resource> target;check(device->CreateCommittedResource(&default_heap,D3D12_HEAP_FLAG_NONE,&tex,D3D12_RESOURCE_STATE_RENDER_TARGET,&clear,IID_PPV_ARGS(&target)),"Create Vega render target");
    D3D12_DESCRIPTOR_HEAP_DESC rhd{};rhd.Type=D3D12_DESCRIPTOR_HEAP_TYPE_RTV;rhd.NumDescriptors=1;ComPtr<ID3D12DescriptorHeap> rtv_heap;check(device->CreateDescriptorHeap(&rhd,IID_PPV_ARGS(&rtv_heap)),"Create RTV heap");
    const auto rtv=rtv_heap->GetCPUDescriptorHandleForHeapStart();device->CreateRenderTargetView(target.Get(),nullptr,rtv);
    D3D12_PLACED_SUBRESOURCE_FOOTPRINT footprint{};UINT rows=0;UINT64 row_size=0,pixel_readback_bytes=0;device->GetCopyableFootprints(&tex,0,1,0,&footprint,&rows,&row_size,&pixel_readback_bytes);
    auto rb_flags=readback_buffer(device.Get(),flags_bytes),rb_visible=readback_buffer(device.Get(),visible_bytes),rb_count=readback_buffer(device.Get(),4);
    auto rb_vb=readback_buffer(device.Get(),out_vb_bytes),rb_ib=readback_buffer(device.Get(),out_ib_bytes),rb_args=readback_buffer(device.Get(),sizeof(DrawArgsCpu)),rb_pixels=readback_buffer(device.Get(),pixel_readback_bytes),rb_queries=readback_buffer(device.Get(),48);
    ComPtr<ID3D12QueryHeap> queries;D3D12_QUERY_HEAP_DESC qhd{};qhd.Type=D3D12_QUERY_HEAP_TYPE_TIMESTAMP;qhd.Count=6;check(device->CreateQueryHeap(&qhd,IID_PPV_ARGS(&queries)),"Create timestamp query heap");
    ComPtr<ID3D12CommandAllocator> allocator;check(device->CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT,IID_PPV_ARGS(&allocator)),"Create direct allocator");
    ComPtr<ID3D12GraphicsCommandList> list;check(device->CreateCommandList(0,D3D12_COMMAND_LIST_TYPE_DIRECT,allocator.Get(),nullptr,IID_PPV_ARGS(&list)),"Create direct command list");

    list->EndQuery(queries.Get(),D3D12_QUERY_TYPE_TIMESTAMP,0);
    list->SetComputeRootSignature(cull_root.Get());list->SetPipelineState(classify_pso.Get());
    list->SetComputeRootConstantBufferView(0,cb0->GetGPUVirtualAddress());list->SetComputeRootConstantBufferView(1,cb1->GetGPUVirtualAddress());list->SetComputeRootConstantBufferView(2,cb2->GetGPUVirtualAddress());
    ID3D12Resource* input_srvs[]={vb.Get(),mb.Get(),uib.Get(),pib.Get(),cdb.Get()};for(UINT i=0;i<5;i++)list->SetComputeRootShaderResourceView(3+i,input_srvs[i]->GetGPUVirtualAddress());
    list->SetComputeRootUnorderedAccessView(8,flags->GetGPUVirtualAddress());list->SetComputeRootUnorderedAccessView(9,visible->GetGPUVirtualAddress());list->SetComputeRootUnorderedAccessView(10,visible_count->GetGPUVirtualAddress());
    list->Dispatch((inputs.info.meshlet_count+63)/64,1,1);
    D3D12_RESOURCE_BARRIER flag_barrier{};flag_barrier.Type=D3D12_RESOURCE_BARRIER_TYPE_UAV;flag_barrier.UAV.pResource=flags.Get();list->ResourceBarrier(1,&flag_barrier);
    list->SetPipelineState(compact_pso.Get());list->Dispatch(1,1,1);
    list->EndQuery(queries.Get(),D3D12_QUERY_TYPE_TIMESTAMP,1);
    std::array<D3D12_RESOURCE_BARRIER,2> compact_barriers{};for(size_t i=0;i<2;i++){compact_barriers[i].Type=D3D12_RESOURCE_BARRIER_TYPE_UAV;compact_barriers[i].UAV.pResource=i?visible_count.Get():visible.Get();}list->ResourceBarrier(2,compact_barriers.data());
    std::array<D3D12_RESOURCE_BARRIER,2> visible_transitions{};ID3D12Resource* visible_inputs[]={visible.Get(),visible_count.Get()};
    for(size_t i=0;i<2;i++){visible_transitions[i].Type=D3D12_RESOURCE_BARRIER_TYPE_TRANSITION;visible_transitions[i].Transition.pResource=visible_inputs[i];visible_transitions[i].Transition.Subresource=D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES;visible_transitions[i].Transition.StateBefore=D3D12_RESOURCE_STATE_UNORDERED_ACCESS;visible_transitions[i].Transition.StateAfter=D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;}list->ResourceBarrier(2,visible_transitions.data());

    list->EndQuery(queries.Get(),D3D12_QUERY_TYPE_TIMESTAMP,2);
    list->SetComputeRootSignature(geometry_root.Get());
    list->SetComputeRootConstantBufferView(0,cb0->GetGPUVirtualAddress());list->SetComputeRootConstantBufferView(1,cb1->GetGPUVirtualAddress());list->SetComputeRootConstantBufferView(2,cb2->GetGPUVirtualAddress());
    for(UINT i=0;i<5;i++)list->SetComputeRootShaderResourceView(3+i,input_srvs[i]->GetGPUVirtualAddress());
    list->SetComputeRootShaderResourceView(8,visible->GetGPUVirtualAddress());list->SetComputeRootShaderResourceView(9,visible_count->GetGPUVirtualAddress());
    list->SetComputeRootUnorderedAccessView(10,meshlet_offsets->GetGPUVirtualAddress());list->SetComputeRootUnorderedAccessView(11,block_offsets->GetGPUVirtualAddress());
    list->SetComputeRootUnorderedAccessView(12,generated_vb->GetGPUVirtualAddress());list->SetComputeRootUnorderedAccessView(13,generated_ib->GetGPUVirtualAddress());list->SetComputeRootUnorderedAccessView(14,draw_args->GetGPUVirtualAddress());
    if(geometry_mode==L"serial"){
        list->SetPipelineState(geometry_serial_pso.Get());list->Dispatch(1,1,1);
    }else{
        if(inputs.info.meshlet_count){
            list->SetPipelineState(geometry_count_pso.Get());list->Dispatch((inputs.info.meshlet_count+63)/64,1,1);
            D3D12_RESOURCE_BARRIER meta_barrier{};meta_barrier.Type=D3D12_RESOURCE_BARRIER_TYPE_UAV;meta_barrier.UAV.pResource=meshlet_offsets.Get();list->ResourceBarrier(1,&meta_barrier);
            list->SetPipelineState(geometry_scan_pso.Get());list->Dispatch((inputs.info.meshlet_count+255)/256,1,1);
            std::array<D3D12_RESOURCE_BARRIER,2> scan_barriers{};scan_barriers[0].Type=D3D12_RESOURCE_BARRIER_TYPE_UAV;scan_barriers[0].UAV.pResource=meshlet_offsets.Get();scan_barriers[1].Type=D3D12_RESOURCE_BARRIER_TYPE_UAV;scan_barriers[1].UAV.pResource=block_offsets.Get();list->ResourceBarrier(2,scan_barriers.data());
        }
        list->SetPipelineState(geometry_blocks_pso.Get());list->Dispatch(1,1,1);
        std::array<D3D12_RESOURCE_BARRIER,2> block_barriers{};block_barriers[0].Type=D3D12_RESOURCE_BARRIER_TYPE_UAV;block_barriers[0].UAV.pResource=block_offsets.Get();block_barriers[1].Type=D3D12_RESOURCE_BARRIER_TYPE_UAV;block_barriers[1].UAV.pResource=draw_args.Get();list->ResourceBarrier(2,block_barriers.data());
        if(inputs.info.meshlet_count){list->SetPipelineState(geometry_scatter_pso.Get());list->Dispatch((inputs.info.meshlet_count+63)/64,1,1);}
    }
    std::array<D3D12_RESOURCE_BARRIER,3> generated_uav{};ID3D12Resource* generated[]={generated_vb.Get(),generated_ib.Get(),draw_args.Get()};
    for(size_t i=0;i<3;i++){generated_uav[i].Type=D3D12_RESOURCE_BARRIER_TYPE_UAV;generated_uav[i].UAV.pResource=generated[i];}list->ResourceBarrier(3,generated_uav.data());list->EndQuery(queries.Get(),D3D12_QUERY_TYPE_TIMESTAMP,3);
    std::array<D3D12_RESOURCE_BARRIER,3> generated_transitions{};const D3D12_RESOURCE_STATES after[]={D3D12_RESOURCE_STATE_VERTEX_AND_CONSTANT_BUFFER,D3D12_RESOURCE_STATE_INDEX_BUFFER,D3D12_RESOURCE_STATE_INDIRECT_ARGUMENT};
    for(size_t i=0;i<3;i++){generated_transitions[i].Type=D3D12_RESOURCE_BARRIER_TYPE_TRANSITION;generated_transitions[i].Transition.pResource=generated[i];generated_transitions[i].Transition.Subresource=D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES;generated_transitions[i].Transition.StateBefore=D3D12_RESOURCE_STATE_UNORDERED_ACCESS;generated_transitions[i].Transition.StateAfter=after[i];}list->ResourceBarrier(3,generated_transitions.data());

    D3D12_VIEWPORT viewport{0,0,64,64,0,1};D3D12_RECT scissor{0,0,64,64};list->RSSetViewports(1,&viewport);list->RSSetScissorRects(1,&scissor);list->OMSetRenderTargets(1,&rtv,FALSE,nullptr);
    const float clear_color[4]={0.02f,0.02f,0.02f,1};list->ClearRenderTargetView(rtv,clear_color,0,nullptr);
    list->SetGraphicsRootSignature(graphics_root.Get());list->SetPipelineState(graphics_pso.Get());
    list->SetGraphicsRootConstantBufferView(0,cb0->GetGPUVirtualAddress());list->SetGraphicsRootConstantBufferView(1,cb1->GetGPUVirtualAddress());list->SetGraphicsRootConstantBufferView(2,cb2->GetGPUVirtualAddress());for(UINT i=0;i<5;i++)list->SetGraphicsRootShaderResourceView(3+i,input_srvs[i]->GetGPUVirtualAddress());
    D3D12_VERTEX_BUFFER_VIEW vertex_view{generated_vb->GetGPUVirtualAddress(),static_cast<UINT>(out_vb_bytes),sizeof(GeneratedVertexCpu)};D3D12_INDEX_BUFFER_VIEW index_view{generated_ib->GetGPUVirtualAddress(),static_cast<UINT>(out_ib_bytes),DXGI_FORMAT_R32_UINT};
    list->IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);list->IASetVertexBuffers(0,1,&vertex_view);list->IASetIndexBuffer(&index_view);
    list->EndQuery(queries.Get(),D3D12_QUERY_TYPE_TIMESTAMP,4);list->ExecuteIndirect(command_signature.Get(),1,draw_args.Get(),0,nullptr,0);list->EndQuery(queries.Get(),D3D12_QUERY_TYPE_TIMESTAMP,5);

    std::array<D3D12_RESOURCE_BARRIER,7> copy_transitions{};ID3D12Resource* copy_sources[]={flags.Get(),visible.Get(),visible_count.Get(),generated_vb.Get(),generated_ib.Get(),draw_args.Get(),target.Get()};
    const D3D12_RESOURCE_STATES before[]={D3D12_RESOURCE_STATE_UNORDERED_ACCESS,D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,D3D12_RESOURCE_STATE_VERTEX_AND_CONSTANT_BUFFER,D3D12_RESOURCE_STATE_INDEX_BUFFER,D3D12_RESOURCE_STATE_INDIRECT_ARGUMENT,D3D12_RESOURCE_STATE_RENDER_TARGET};
    for(size_t i=0;i<7;i++){copy_transitions[i].Type=D3D12_RESOURCE_BARRIER_TYPE_TRANSITION;copy_transitions[i].Transition.pResource=copy_sources[i];copy_transitions[i].Transition.Subresource=D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES;copy_transitions[i].Transition.StateBefore=before[i];copy_transitions[i].Transition.StateAfter=D3D12_RESOURCE_STATE_COPY_SOURCE;}list->ResourceBarrier(7,copy_transitions.data());
    list->CopyBufferRegion(rb_flags.Get(),0,flags.Get(),0,flags_bytes);list->CopyBufferRegion(rb_visible.Get(),0,visible.Get(),0,visible_bytes);list->CopyBufferRegion(rb_count.Get(),0,visible_count.Get(),0,4);
    list->CopyBufferRegion(rb_vb.Get(),0,generated_vb.Get(),0,out_vb_bytes);list->CopyBufferRegion(rb_ib.Get(),0,generated_ib.Get(),0,out_ib_bytes);list->CopyBufferRegion(rb_args.Get(),0,draw_args.Get(),0,sizeof(DrawArgsCpu));
    D3D12_TEXTURE_COPY_LOCATION dst{};dst.pResource=rb_pixels.Get();dst.Type=D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;dst.PlacedFootprint=footprint;D3D12_TEXTURE_COPY_LOCATION src{};src.pResource=target.Get();src.Type=D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;list->CopyTextureRegion(&dst,0,0,0,&src,nullptr);
    list->ResolveQueryData(queries.Get(),D3D12_QUERY_TYPE_TIMESTAMP,0,6,rb_queries.Get(),0);
    check(list->Close(),"Close end-to-end command list");ComPtr<ID3D12Fence> fence;check(device->CreateFence(0,D3D12_FENCE_FLAG_NONE,IID_PPV_ARGS(&fence)),"Create fence");HANDLE event=CreateEventW(nullptr,FALSE,FALSE,nullptr);if(!event)throw std::runtime_error("CreateEvent failed");
    const auto cpu_begin=Clock::now();ID3D12CommandList* command_lists[]={list.Get()};queue->ExecuteCommandLists(1,command_lists);const auto cpu_submit_end=Clock::now();check(queue->Signal(fence.Get(),1),"Signal fence");sample_pool.note_submission(fence.Get(),1);check(fence->SetEventOnCompletion(1,event),"SetEventOnCompletion");if(WaitForSingleObject(event,INFINITE)!=WAIT_OBJECT_0)throw std::runtime_error("GPU completion wait failed");const auto cpu_done=Clock::now();CloseHandle(event);
    // The sample's pooled resources all transition to COPY_SOURCE before the
    // fence. Mark those tracked states and re-acquire after completion; the
    // same D3D12 objects must be returned without growing the pool.
    for(const char* key:{"visibility-flags","visible-meshlets","visible-count","meshlet-offsets","block-offsets","generated-vertices","generated-indices","indirect-arguments"})sample_pool.set_state(key,D3D12_RESOURCE_STATE_COPY_SOURCE);
    for(const auto& item:std::array<std::pair<const char*,ID3D12Resource*>,8>{{
        {"visibility-flags",flags.Get()},{"visible-meshlets",visible.Get()},{"visible-count",visible_count.Get()},
        {"meshlet-offsets",meshlet_offsets.Get()},{"block-offsets",block_offsets.Get()},
        {"generated-vertices",generated_vb.Get()},{"generated-indices",generated_ib.Get()},
        {"indirect-arguments",draw_args.Get()}}}){
        auto reused=sample_pool.acquire(item.first,4,uav,D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
        if(reused.resource.Get()!=item.second||reused.state!=D3D12_RESOURCE_STATE_COPY_SOURCE)throw std::runtime_error("completed-fence buffer-pool reuse invariant failed");
    }
    DeviceBufferPool growth_probe(device.Get());
    auto small_probe=growth_probe.acquire("growth",16,uav,D3D12_RESOURCE_STATE_COMMON);
    growth_probe.note_submission(fence.Get(),1);
    auto reused_probe=growth_probe.acquire("growth",16,uav,D3D12_RESOURCE_STATE_COMMON);
    auto grown_probe=growth_probe.acquire("growth",4096,uav,D3D12_RESOURCE_STATE_COMMON);
    if(reused_probe.resource.Get()!=small_probe.resource.Get()||grown_probe.resource.Get()==small_probe.resource.Get()||grown_probe.capacity<4096||growth_probe.growths()!=2)
        throw std::runtime_error("completed-fence buffer-pool capacity-growth invariant failed");

    const auto gpu_flags_bytes=map_bytes(rb_flags.Get(),flags_bytes),gpu_visible_bytes=map_bytes(rb_visible.Get(),visible_bytes),gpu_count_bytes=map_bytes(rb_count.Get(),4);
    std::vector<uint32_t> gpu_flags(inputs.info.meshlet_count),gpu_visible_ids(inputs.info.meshlet_count);uint32_t gpu_visible_count=0;
    if(inputs.info.meshlet_count){std::memcpy(gpu_flags.data(),gpu_flags_bytes.data(),inputs.info.meshlet_count*4);std::memcpy(gpu_visible_ids.data(),gpu_visible_bytes.data(),inputs.info.meshlet_count*4);}std::memcpy(&gpu_visible_count,gpu_count_bytes.data(),4);
    if(gpu_visible_count>inputs.info.meshlet_count)throw std::runtime_error("GPU visibility count exceeded capacity");gpu_visible_ids.resize(gpu_visible_count);
    std::vector<uint32_t> expected_flags(inputs.info.meshlet_count);for(uint32_t id:cpu_ids)expected_flags.at(id)=1;
    if(gpu_flags!=expected_flags||gpu_visible_ids!=cpu_ids||gpu_visible_ids!=warp_ids)throw std::runtime_error("GPU visibility flags/list differ from CPU and WARP fixture references: flags="+list_string(gpu_flags)+" ids="+list_string(gpu_visible_ids)+" count="+std::to_string(gpu_visible_count));
    const auto gpu_vb_bytes=map_bytes(rb_vb.Get(),out_vb_bytes),gpu_ib_bytes=map_bytes(rb_ib.Get(),out_ib_bytes),gpu_arg_bytes=map_bytes(rb_args.Get(),sizeof(DrawArgsCpu)),gpu_pixels_pitched=map_bytes(rb_pixels.Get(),pixel_readback_bytes),query_bytes=map_bytes(rb_queries.Get(),48);
    std::vector<uint8_t> gpu_pixels(64*64*4);for(UINT y=0;y<64;y++)std::memcpy(gpu_pixels.data()+y*64*4,gpu_pixels_pitched.data()+footprint.Offset+y*footprint.Footprint.RowPitch,64*4);
    if(gpu_vb_bytes.size()<cpu_vertices.size()*sizeof(GeneratedVertexCpu)||gpu_ib_bytes.size()<cpu_index_data.size()*4)throw std::runtime_error("GPU readback buffers are shorter than the CPU reference");
    const auto* gpu_vertices=reinterpret_cast<const GeneratedVertexCpu*>(gpu_vb_bytes.data());double max_vertex_error=0;size_t vertex_component_mismatches=0;
    for(size_t i=0;i<cpu_vertices.size();i++){
        for(size_t k=0;k<4;k++){const double d=std::abs(double(gpu_vertices[i].position_hs[k])-cpu_vertices[i].position_hs[k]);max_vertex_error=std::max(max_vertex_error,d);if(d>1e-6)vertex_component_mismatches++;}
        for(size_t k=0;k<3;k++){const double a=std::abs(double(gpu_vertices[i].position_vs[k])-cpu_vertices[i].position_vs[k]);const double b=std::abs(double(gpu_vertices[i].normal[k])-cpu_vertices[i].normal[k]);max_vertex_error=std::max({max_vertex_error,a,b});if(a>1e-6)vertex_component_mismatches++;if(b>1e-6)vertex_component_mismatches++;}
        if(gpu_vertices[i].meshlet_index!=cpu_vertices[i].meshlet_index)throw std::runtime_error("GPU-generated meshlet vertex attribute differs from CPU reference");
    }
    std::vector<uint32_t> gpu_indices(cpu_index_data.size());if(!gpu_indices.empty())std::memcpy(gpu_indices.data(),gpu_ib_bytes.data(),gpu_indices.size()*4);
    if(gpu_indices!=cpu_index_data)throw std::runtime_error("GPU-generated primitive indices differ from CPU reference");
    DrawArgsCpu gpu_args{};std::memcpy(&gpu_args,gpu_arg_bytes.data(),sizeof(gpu_args));
    if(std::memcmp(&gpu_args,&expected_args,sizeof(gpu_args))!=0)throw std::runtime_error("GPU indirect arguments differ from CPU reference");
    if(vertex_component_mismatches)throw std::runtime_error("GPU-generated vertex attributes exceed the CPU tolerance of 1e-6: max absolute error="+std::to_string(max_vertex_error)+", differing components="+std::to_string(vertex_component_mismatches));
    uint8_t max_pixel_delta=0;size_t changed_channels=0,channels_over_tolerance=0;
    for(size_t i=0;i<gpu_pixels.size();i++){const auto d=static_cast<uint8_t>(std::abs(int(gpu_pixels[i])-int(warp_pixels[i])));max_pixel_delta=std::max(max_pixel_delta,d);if(d)changed_channels++;if(d>1)channels_over_tolerance++;}
    write_file(output_dir/L"vega.rgba",gpu_pixels);
    if(max_pixel_delta>1)throw std::runtime_error("Vega rendering differs from native WARP: max channel delta="+std::to_string(max_pixel_delta)+", changed channels="+std::to_string(changed_channels)+", over 1/255="+std::to_string(channels_over_tolerance));

    std::vector<uint64_t> timestamps(6);std::memcpy(timestamps.data(),query_bytes.data(),48);UINT64 frequency=0;check(queue->GetTimestampFrequency(&frequency),"GetTimestampFrequency");
    const double cull_us=double(timestamps[1]-timestamps[0])*1.0e6/double(frequency),geometry_us=double(timestamps[3]-timestamps[2])*1.0e6/double(frequency),draw_us=double(timestamps[5]-timestamps[4])*1.0e6/double(frequency);
    const double submit_us=std::chrono::duration<double,std::micro>(cpu_submit_end-cpu_begin).count(),wait_us=std::chrono::duration<double,std::micro>(cpu_done-cpu_submit_end).count();
    size_t logical_payload=sizeof(inputs.constants)+sizeof(inputs.info)+sizeof(inputs.instance)+inputs.vertices.size()*sizeof(Vertex)+inputs.meshlets.size()*sizeof(Meshlet)+inputs.unique_indices.size()*4+inputs.primitive_indices.size()*4+inputs.cull_data.size()*sizeof(CullData)+flags_bytes+visible_bytes+4+meta_bytes+block_bytes+out_vb_bytes+out_ib_bytes+sizeof(DrawArgsCpu)+pixel_readback_bytes;
    UINT64 committed_bytes=0;for(ID3D12Resource* r:{cb0.Get(),cb1.Get(),cb2.Get(),vb.Get(),mb.Get(),uib.Get(),pib.Get(),cdb.Get(),flags.Get(),visible.Get(),visible_count.Get(),meshlet_offsets.Get(),block_offsets.Get(),generated_vb.Get(),generated_ib.Get(),draw_args.Get(),target.Get(),rb_flags.Get(),rb_visible.Get(),rb_count.Get(),rb_vb.Get(),rb_ib.Get(),rb_args.Get(),rb_pixels.Get(),rb_queries.Get()})committed_bytes+=allocation_size(device.Get(),r->GetDesc());
    write_file(output_dir/L"vega_generated_vertices.bin",std::vector<uint8_t>(gpu_vb_bytes.begin(),gpu_vb_bytes.begin()+cpu_vertices.size()*sizeof(GeneratedVertexCpu)));
    write_file(output_dir/L"vega_generated_indices.bin",gpu_indices);write_file(output_dir/L"vega_indirect_args.bin",std::vector<uint8_t>(gpu_arg_bytes.begin(),gpu_arg_bytes.begin()+sizeof(gpu_args)));
    write_file(output_dir/L"vega_visibility_flags.bin",gpu_flags);write_file(output_dir/L"vega_visible_meshlets.bin",gpu_visible_ids);
    std::ofstream out(output_dir/L"geometry_render_result.txt");out<<"adapter=AMD 1002:1638\nmesh_shader_tier=NOT_SUPPORTED\ngeometry_mode="<<narrow_ascii(geometry_mode)<<"\nvisible_meshlets="<<list_string(gpu_visible_ids)<<"\nvertices="<<cpu_vertices.size()<<"\nindices="<<gpu_indices.size()<<"\ntriangles="<<gpu_indices.size()/3<<"\nindirect_index_count="<<gpu_args.index_count<<"\nmax_vertex_abs_error="<<std::setprecision(9)<<max_vertex_error<<"\nvertex_tolerance=1e-6\npixel_max_delta="<<unsigned(max_pixel_delta)<<"\npixel_channels_changed="<<changed_channels<<"\npixel_channels_over_1_255="<<channels_over_tolerance<<"\ncull_gpu_us="<<cull_us<<"\ngeometry_gpu_us="<<geometry_us<<"\ndraw_gpu_us="<<draw_us<<"\ncpu_submit_us="<<submit_us<<"\ncpu_fence_wait_us="<<wait_us<<"\nlogical_payload_bytes="<<logical_payload<<"\ncommitted_resource_allocation_bytes="<<committed_bytes<<"\npool_capacity_bytes="<<sample_pool.capacity_bytes()<<"\npool_growths="<<sample_pool.growths()<<"\npool_reuses_after_fence="<<sample_pool.reuses()<<"\npool_growth_probe=pass\n";
    std::cout<<"Vega compute-to-draw rendered fixture: mode="<<narrow_ascii(geometry_mode)<<" vertices="<<cpu_vertices.size()<<" indices="<<gpu_indices.size()<<" max-pixel-delta="<<unsigned(max_pixel_delta)<<" GPU cull/geometry/draw us="<<cull_us<<"/"<<geometry_us<<"/"<<draw_us<<" payload/committed/pool bytes="<<logical_payload<<"/"<<committed_bytes<<"/"<<sample_pool.capacity_bytes()<<" pool reuse="<<sample_pool.reuses()<<" growths="<<sample_pool.growths()<<"\n";
    return 0;
} catch(const std::exception& e){runtime_error=e.what();std::cerr<<"FAIL: "<<e.what()<<"\n";return 1;}

#ifndef VICTORY_RUNTIME_BRIDGE
int wmain(int argc,wchar_t** argv) {
    if(argc<5||argc>6){std::wcerr<<L"usage: vega_draw.exe <dxc.exe> <shader-source-dir> <warp-capture-dir> <output-dir> [serial|parallel|adaptive]\n";return 2;}
    const std::wstring mode=argc==6?argv[5]:L"adaptive";
    return run_vega_draw(argv[1],argv[2],argv[3],argv[4],mode);
}
#else
extern "C" int victory_microsoft_sample_execute(ID3D12Device* device,
                                                  ID3D12CommandQueue* queue,
                                                  const wchar_t* dxc,
                                                  const wchar_t* source_dir,
                                                  const wchar_t* capture_dir,
                                                  const wchar_t* output_dir,
                                                  char* error,
                                                  size_t error_capacity) {
    const int result=run_vega_draw(dxc,source_dir,capture_dir,output_dir,L"parallel",device,queue);
    if(result!=0&&error&&error_capacity){const size_t n=std::min(error_capacity-1,runtime_error.size());std::memcpy(error,runtime_error.data(),n);error[n]=0;}
    return result;
}
#endif
