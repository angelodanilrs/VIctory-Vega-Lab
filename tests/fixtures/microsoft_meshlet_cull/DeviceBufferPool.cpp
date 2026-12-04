// Reusable per-device buffer pool used by the controlled Microsoft sample
// executor. The caller must report each queue submission fence and update
// tracked states after recording its transitions before acquiring for reuse.
#pragma once

#include <windows.h>
#include <d3d12.h>
#include <wrl/client.h>
#ifdef min
#undef min
#endif
#ifdef max
#undef max
#endif

#include <algorithm>
#include <cstdint>
#include <limits>
#include <stdexcept>
#include <string>
#include <unordered_map>

class DeviceBufferPool {
public:
    using Resource = Microsoft::WRL::ComPtr<ID3D12Resource>;
    struct Lease {
        Resource resource;
        UINT64 capacity = 0;
        D3D12_RESOURCE_STATES state = D3D12_RESOURCE_STATE_COMMON;
    };

    explicit DeviceBufferPool(ID3D12Device* device) : device_(device) {
        if (!device_) throw std::invalid_argument("buffer pool requires a D3D12 device");
    }

    Lease acquire(const std::string& key, UINT64 requested,
                  D3D12_RESOURCE_FLAGS flags,
                  D3D12_RESOURCE_STATES initial_state) {
        if (fence_ && fence_->GetCompletedValue() < fence_value_)
            throw std::runtime_error("buffer pool reuse refused before the previous device fence completed");
        auto& entry = entries_[key];
        const UINT64 needed = std::max<UINT64>(requested, 4);
        if (entry.resource && entry.capacity >= needed && entry.flags == flags) {
            ++reuses_;
            return {entry.resource, entry.capacity, entry.state};
        }
        UINT64 capacity = needed;
        if (entry.capacity) {
            if (entry.capacity > std::numeric_limits<UINT64>::max() / 2)
                throw std::overflow_error("buffer-pool capacity growth overflow");
            capacity = std::max(capacity, entry.capacity * 2);
        }
        D3D12_HEAP_PROPERTIES heap{};
        heap.Type = D3D12_HEAP_TYPE_DEFAULT;
        heap.CreationNodeMask = 1;
        heap.VisibleNodeMask = 1;
        D3D12_RESOURCE_DESC desc{};
        desc.Dimension = D3D12_RESOURCE_DIMENSION_BUFFER;
        desc.Width = capacity;
        desc.Height = 1;
        desc.DepthOrArraySize = 1;
        desc.MipLevels = 1;
        desc.SampleDesc.Count = 1;
        desc.Layout = D3D12_TEXTURE_LAYOUT_ROW_MAJOR;
        desc.Flags = flags;
        Resource resource;
        const HRESULT hr = device_->CreateCommittedResource(
            &heap, D3D12_HEAP_FLAG_NONE, &desc, initial_state, nullptr,
            IID_PPV_ARGS(&resource));
        if (FAILED(hr)) throw std::runtime_error("D3D12 buffer-pool allocation failed");
        entry.resource = resource;
        entry.capacity = capacity;
        entry.flags = flags;
        entry.state = initial_state;
        ++growths_;
        return {entry.resource, entry.capacity, entry.state};
    }

    void note_submission(ID3D12Fence* fence, UINT64 value) {
        if (!fence || value == 0) throw std::invalid_argument("buffer pool requires a real submission fence value");
        fence_ = fence;
        fence_value_ = value;
    }

    void set_state(const std::string& key, D3D12_RESOURCE_STATES state) {
        auto found = entries_.find(key);
        if (found == entries_.end()) throw std::out_of_range("buffer pool state key was not acquired");
        found->second.state = state;
    }

    UINT64 capacity_bytes() const {
        UINT64 bytes = 0;
        for (const auto& pair : entries_) bytes += pair.second.capacity;
        return bytes;
    }
    UINT32 growths() const { return growths_; }
    UINT32 reuses() const { return reuses_; }

private:
    struct Entry {
        Resource resource;
        UINT64 capacity = 0;
        D3D12_RESOURCE_FLAGS flags = D3D12_RESOURCE_FLAG_NONE;
        D3D12_RESOURCE_STATES state = D3D12_RESOURCE_STATE_COMMON;
    };
    Microsoft::WRL::ComPtr<ID3D12Device> device_;
    Microsoft::WRL::ComPtr<ID3D12Fence> fence_;
    UINT64 fence_value_ = 0;
    UINT32 growths_ = 0;
    UINT32 reuses_ = 0;
    std::unordered_map<std::string, Entry> entries_;
};
