// Torque Bench Rig, D3D11 backend. Status: WRITTEN (needs the Windows SDK;
// never compiled or run by the builder). Renders a deterministic synthetic
// scene from a SceneSpec so A/B Proof and Bottleneck Radar can be
// calibrated without any game:
//   * draw_calls_per_frame   -> number of small instanced quads drawn
//   * fragment_cost_units    -> loop iterations in the pixel shader
//   * vram_footprint_mib     -> textures allocated and sampled
//   * cpu_work_microseconds  -> CPU spin per frame (spend_cpu)
// Frame pacing is measured externally with PresentMon, like a game.
#include "torque/bench/cpu_work.hpp"
#include "torque/bench/scene_spec.hpp"

#include <d3d11.h>
#include <d3dcompiler.h>
#include <dxgi1_2.h>
#include <windows.h>
#include <wrl/client.h>

#include <cstdint>
#include <cstdio>
#include <string>
#include <vector>

using Microsoft::WRL::ComPtr;

namespace {

constexpr char kShader[] = R"(
cbuffer Params : register(b0) { uint cost; uint seed; float2 pad; };
Texture2D tex : register(t0);
SamplerState smp : register(s0);
struct VsOut { float4 pos : SV_Position; float2 uv : TEXCOORD0; };
VsOut vs(uint id : SV_VertexID, uint inst : SV_InstanceID) {
    float2 uv = float2((id << 1) & 2, id & 2);
    float2 offset = float2((inst % 32) / 32.0, (inst / 32 % 32) / 32.0) * 2.0 - 1.0;
    VsOut o; o.uv = uv; o.pos = float4(offset + uv * (2.0 / 32.0), 0, 1); return o;
}
float4 ps(VsOut i) : SV_Target {
    float acc = tex.Sample(smp, i.uv).r;
    [loop] for (uint k = 0; k < cost; ++k) { acc = frac(sin(acc * 12.9898 + k) * 43758.5453); }
    return float4(acc, acc * 0.5, 1 - acc, 1);
}
)";

LRESULT CALLBACK WndProc(HWND h, UINT m, WPARAM w, LPARAM l) {
    if (m == WM_DESTROY) { PostQuitMessage(0); return 0; }
    return DefWindowProcW(h, m, w, l);
}

bool Check(HRESULT hr, const char* what) {
    if (FAILED(hr)) { std::fprintf(stderr, "%s failed: 0x%08lx\n", what, static_cast<unsigned long>(hr)); return false; }
    return true;
}

}  // namespace

int RunD3D11Scene(const torque::bench::SceneSpec& spec) {
    if (!torque::bench::validate(spec).empty()) { std::fprintf(stderr, "invalid scene spec\n"); return 2; }
    const HINSTANCE inst = GetModuleHandleW(nullptr);
    WNDCLASSW wc{}; wc.lpfnWndProc = WndProc; wc.hInstance = inst; wc.lpszClassName = L"TorqueBenchRig";
    RegisterClassW(&wc);
    HWND hwnd = CreateWindowW(wc.lpszClassName, L"Torque Bench Rig", WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                              CW_USEDEFAULT, CW_USEDEFAULT, 1280, 720, nullptr, nullptr, inst, nullptr);
    if (hwnd == nullptr) return 3;

    DXGI_SWAP_CHAIN_DESC sd{};
    sd.BufferCount = 2; sd.BufferDesc.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
    sd.BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT; sd.OutputWindow = hwnd; sd.SampleDesc.Count = 1;
    sd.Windowed = TRUE; sd.SwapEffect = DXGI_SWAP_EFFECT_FLIP_DISCARD;
    ComPtr<ID3D11Device> dev; ComPtr<ID3D11DeviceContext> ctx; ComPtr<IDXGISwapChain> swap;
    if (!Check(D3D11CreateDeviceAndSwapChain(nullptr, D3D_DRIVER_TYPE_HARDWARE, nullptr, 0, nullptr, 0,
                                             D3D11_SDK_VERSION, &sd, &swap, &dev, nullptr, &ctx), "device")) return 4;

    ComPtr<ID3DBlob> vsb, psb, err;
    if (!Check(D3DCompile(kShader, sizeof(kShader) - 1, "bench", nullptr, nullptr, "vs", "vs_5_0", 0, 0, &vsb, &err), "vs compile")) return 5;
    if (!Check(D3DCompile(kShader, sizeof(kShader) - 1, "bench", nullptr, nullptr, "ps", "ps_5_0", 0, 0, &psb, &err), "ps compile")) return 5;
    ComPtr<ID3D11VertexShader> vs; ComPtr<ID3D11PixelShader> ps;
    dev->CreateVertexShader(vsb->GetBufferPointer(), vsb->GetBufferSize(), nullptr, &vs);
    dev->CreatePixelShader(psb->GetBufferPointer(), psb->GetBufferSize(), nullptr, &ps);

    struct Params { std::uint32_t cost; std::uint32_t seed; float pad[2]; } params{spec.fragment_cost_units,
        static_cast<std::uint32_t>(spec.seed), {0, 0}};
    D3D11_BUFFER_DESC cbd{sizeof(Params), D3D11_USAGE_DEFAULT, D3D11_BIND_CONSTANT_BUFFER, 0, 0, 0};
    D3D11_SUBRESOURCE_DATA cbi{&params, 0, 0};
    ComPtr<ID3D11Buffer> cb;
    if (!Check(dev->CreateBuffer(&cbd, &cbi, &cb), "constant buffer")) return 6;

    // VRAM footprint: 4 MiB RGBA8 textures (1024x1024), the first one sampled.
    std::vector<ComPtr<ID3D11Texture2D>> textures;
    std::vector<std::uint32_t> texels(1024 * 1024);
    torque::bench::SplitMix64 rng(spec.seed);
    for (auto& t : texels) t = static_cast<std::uint32_t>(rng.next());
    const std::uint32_t count = spec.vram_footprint_mib / 4 + 1;
    for (std::uint32_t i = 0; i < count; ++i) {
        D3D11_TEXTURE2D_DESC td{1024, 1024, 1, 1, DXGI_FORMAT_R8G8B8A8_UNORM, {1, 0}, D3D11_USAGE_DEFAULT,
                                D3D11_BIND_SHADER_RESOURCE, 0, 0};
        D3D11_SUBRESOURCE_DATA ti{texels.data(), 1024 * 4, 0};
        ComPtr<ID3D11Texture2D> tex;
        if (!Check(dev->CreateTexture2D(&td, &ti, &tex), "texture")) return 7;
        textures.push_back(tex);
    }
    ComPtr<ID3D11ShaderResourceView> srv;
    dev->CreateShaderResourceView(textures[0].Get(), nullptr, &srv);
    D3D11_SAMPLER_DESC smd{}; smd.Filter = D3D11_FILTER_MIN_MAG_MIP_LINEAR;
    smd.AddressU = smd.AddressV = smd.AddressW = D3D11_TEXTURE_ADDRESS_WRAP; smd.MaxLOD = D3D11_FLOAT32_MAX;
    ComPtr<ID3D11SamplerState> smp; dev->CreateSamplerState(&smd, &smp);

    ComPtr<ID3D11Texture2D> back; swap->GetBuffer(0, IID_PPV_ARGS(&back));
    ComPtr<ID3D11RenderTargetView> rtv; dev->CreateRenderTargetView(back.Get(), nullptr, &rtv);
    const D3D11_VIEWPORT vp{0, 0, 1280, 720, 0, 1};

    std::uint64_t sink = 0;
    for (std::uint32_t frame = 0; frame < spec.frames_to_render; ++frame) {
        MSG msg;
        while (PeekMessageW(&msg, nullptr, 0, 0, PM_REMOVE)) {
            if (msg.message == WM_QUIT) return 0;
            DispatchMessageW(&msg);
        }
        sink ^= torque::bench::spend_cpu(spec.cpu_work_microseconds_per_frame, frame);
        const float clear[4] = {0, 0, 0, 1};
        ctx->OMSetRenderTargets(1, rtv.GetAddressOf(), nullptr);
        ctx->ClearRenderTargetView(rtv.Get(), clear);
        ctx->RSSetViewports(1, &vp);
        ctx->IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        ctx->VSSetShader(vs.Get(), nullptr, 0);
        ctx->PSSetShader(ps.Get(), nullptr, 0);
        ctx->PSSetConstantBuffers(0, 1, cb.GetAddressOf());
        ctx->PSSetShaderResources(0, 1, srv.GetAddressOf());
        ctx->PSSetSamplers(0, 1, smp.GetAddressOf());
        for (std::uint32_t d = 0; d < spec.draw_calls_per_frame; ++d) ctx->DrawInstanced(3, 1, 0, d % 1024);
        if (!Check(swap->Present(0, 0), "Present")) return 8;
    }
    std::printf("done %llu\n", static_cast<unsigned long long>(sink & 1));
    return 0;
}

int wmain(int argc, wchar_t** argv) {
    // Usage: torque_bench_d3d11 <scene-name>; scenes are the presets below.
    torque::bench::SceneSpec s;
    const std::wstring name = argc > 1 ? argv[1] : L"gpu-bound";
    s.name = "gpu-bound"; s.intent = torque::bench::SceneIntent::GpuBound;
    s.draw_calls_per_frame = 200; s.fragment_cost_units = 256; s.vram_footprint_mib = 256;
    s.cpu_work_microseconds_per_frame = 500; s.frames_to_render = 3000; s.seed = 1;
    if (name == L"cpu-bound") {
        s.name = "cpu-bound"; s.intent = torque::bench::SceneIntent::CpuBound;
        s.fragment_cost_units = 4; s.cpu_work_microseconds_per_frame = 12000;
    } else if (name == L"memory-bound") {
        s.name = "memory-bound"; s.intent = torque::bench::SceneIntent::MemoryBound;
        s.fragment_cost_units = 16; s.vram_footprint_mib = 12288;
    } else if (name == L"mixed") {
        s.name = "mixed"; s.intent = torque::bench::SceneIntent::Mixed;
        s.fragment_cost_units = 96; s.cpu_work_microseconds_per_frame = 6000;
    }
    return RunD3D11Scene(s);
}
