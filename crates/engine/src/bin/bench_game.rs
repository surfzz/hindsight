use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;
use windows::core::{s, w, Interface, Result, PCSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::{
    D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST, D3D_DRIVER_TYPE_HARDWARE,
};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

const SHADER: &str = r#"
cbuffer C : register(b0) { float time; uint load; uint code; uint flash; float2 size; float2 pad; };
struct V { float4 p : SV_Position; float2 uv : TEXCOORD; };
V vs(uint id : SV_VertexID) {
    V o; o.uv = float2((id << 1) & 2, id & 2);
    o.p = float4(o.uv * float2(2, -2) + float2(-1, 1), 0, 1); return o;
}
float hash(float2 p) { return frac(sin(dot(p, float2(127.1, 311.7))) * 43758.5453); }
float noise(float2 p) {
    float2 i = floor(p), f = frac(p); f = f * f * (3 - 2 * f);
    return lerp(lerp(hash(i), hash(i + float2(1,0)), f.x),
                lerp(hash(i + float2(0,1)), hash(i + float2(1,1)), f.x), f.y);
}
float4 ps(V i) : SV_Target {
    float2 px = i.p.xy;
    // 24-bit clock along the top edge, most significant bit first, 24 px cells.
    if (px.y < 24 && px.x < 24 * 26) {
        uint cell = (uint)(px.x / 24);
        if (cell == 0) return float4(1,1,1,1);
        if (cell == 25) return float4(0,0,0,1);
        return ((code >> (24 - cell)) & 1) ? float4(1,1,1,1) : float4(0,0,0,1);
    }
    if (flash != 0 && px.y > size.y - 160 && px.x < 160) return float4(1,1,1,1);
    if (px.y > size.y - 160 && px.x < 160) return float4(0,0,0,1);
    float2 p = i.uv * float2(size.x / size.y, 1) * 6 + float2(time * 1.7, time * 0.6);
    float v = 0, a = 0.5;
    [loop] for (uint k = 0; k < load; k++) {
        v += a * noise(p + v * 0.7);
        p = p * 1.93 + float2(1.3, -0.7);
        if ((k & 7) == 7) { a = 0.5; p *= 0.02; } else a *= 0.5;
    }
    float3 c = 0.5 + 0.5 * cos(6.2831 * (v * 0.6 + float3(0.0, 0.18, 0.37)) + time);
    return float4(c, 1);
}
"#;

#[repr(C)]
#[derive(Clone, Copy)]
struct Constants {
    time: f32,
    load: u32,
    code: u32,
    flash: u32,
    size: [f32; 2],
    pad: [f32; 2],
}

struct Args {
    width: i32,
    height: i32,
    load: u32,
    seconds: f64,
    warmup: f64,
    tail: f64,
    beep: bool,
    vsync: u32,
    cap: f64,
    topmost: bool,
    json: Option<String>,
    cpu_threads: usize,
}

fn parse() -> Args {
    let mut a = Args {
        width: 1280,
        height: 720,
        load: 8,
        seconds: 10.0,
        warmup: 0.0,
        tail: 0.0,
        beep: false,
        vsync: 0,
        cap: 0.0,
        topmost: false,
        json: None,
        cpu_threads: 0,
    };
    let mut it = std::env::args().skip(1);
    while let Some(k) = it.next() {
        let mut v = || it.next().unwrap_or_default();
        match k.as_str() {
            "--width" => a.width = v().parse().unwrap_or(1280),
            "--height" => a.height = v().parse().unwrap_or(720),
            "--load" => a.load = v().parse().unwrap_or(8),
            "--seconds" => a.seconds = v().parse().unwrap_or(10.0),
            "--warmup" => a.warmup = v().parse().unwrap_or(0.0),
            "--tail" => a.tail = v().parse().unwrap_or(0.0),
            "--vsync" => a.vsync = v().parse().unwrap_or(0),
            "--cap" => a.cap = v().parse().unwrap_or(0.0),
            "--cpu" => a.cpu_threads = v().parse().unwrap_or(0),
            "--json" => a.json = Some(v()),
            "--beep" => a.beep = true,
            "--topmost" => a.topmost = true,
            _ => eprintln!("unknown option {k}"),
        }
    }
    a
}

unsafe extern "system" fn wndproc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if m == WM_DESTROY {
        PostQuitMessage(0);
        return LRESULT(0);
    }
    DefWindowProcW(h, m, w, l)
}

fn compile(entry: PCSTR, target: PCSTR) -> Vec<u8> {
    unsafe {
        let mut blob = None;
        let mut err = None;
        let r = D3DCompile(
            SHADER.as_ptr() as _,
            SHADER.len(),
            None,
            None,
            None,
            entry,
            target,
            0,
            0,
            &mut blob,
            Some(&mut err),
        );
        if r.is_err() {
            if let Some(e) = err {
                let text = std::slice::from_raw_parts(
                    e.GetBufferPointer() as *const u8,
                    e.GetBufferSize(),
                );
                panic!("{}", String::from_utf8_lossy(text));
            }
        }
        let b = blob.expect("shader");
        std::slice::from_raw_parts(b.GetBufferPointer() as *const u8, b.GetBufferSize()).to_vec()
    }
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let i = ((sorted.len() - 1) as f64 * p).round() as usize;
    sorted[i]
}

fn main() -> Result<()> {
    let args = parse();
    unsafe {
        let _ = windows::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(
            windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        );
        let instance = GetModuleHandleW(None)?;
        let class = w!("HindsightBenchGame");
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance.into(),
            lpszClassName: class,
            ..Default::default()
        });
        let mut ex = WS_EX_NOACTIVATE;
        if args.topmost {
            ex |= WS_EX_TOPMOST;
        }
        let hwnd = CreateWindowExW(
            ex,
            class,
            w!("Hindsight Bench Game"),
            WS_POPUP,
            0,
            0,
            args.width,
            args.height,
            None,
            None,
            Some(instance.into()),
            None,
        )?;
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        if !args.topmost {
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_BOTTOM),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }

        let factory: IDXGIFactory5 = CreateDXGIFactory1()?;
        let mut device = None;
        let mut context = None;
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            Default::default(),
            D3D11_CREATE_DEVICE_FLAG(0),
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )?;
        let device = device.expect("device");
        let context = context.expect("context");
        let swap = factory.CreateSwapChainForHwnd(
            &device,
            hwnd,
            &DXGI_SWAP_CHAIN_DESC1 {
                Width: args.width as u32,
                Height: args.height as u32,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 3,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                Flags: DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING.0 as u32,
                ..Default::default()
            },
            None,
            None,
        )?;
        let vsb = compile(s!("vs"), s!("vs_5_0"));
        let psb = compile(s!("ps"), s!("ps_5_0"));
        let mut vs = None;
        let mut ps = None;
        device.CreateVertexShader(&vsb, None, Some(&mut vs))?;
        device.CreatePixelShader(&psb, None, Some(&mut ps))?;
        let mut cb = None;
        device.CreateBuffer(
            &D3D11_BUFFER_DESC {
                ByteWidth: std::mem::size_of::<Constants>() as u32,
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                ..Default::default()
            },
            None,
            Some(&mut cb),
        )?;
        let back: ID3D11Texture2D = swap.GetBuffer(0)?;
        let mut rtv = None;
        device.CreateRenderTargetView(&back, None, Some(&mut rtv))?;
        let back1: IDXGISwapChain3 = swap.cast()?;

        let stop = Arc::new(AtomicBool::new(false));
        let start = hindsight_engine::clock::now();
        println!("READY hwnd={} pid={}", hwnd.0 as isize, std::process::id());
        let mut workers = Vec::new();
        if args.beep {
            let s = stop.clone();
            workers.push(std::thread::spawn(move || {
                if let Err(e) = beeper(start, &s) {
                    eprintln!("beep: {e}");
                }
            }));
        }
        for _ in 0..args.cpu_threads {
            let s = stop.clone();
            workers.push(std::thread::spawn(move || {
                let mut x = 1.0f64;
                while !s.load(Relaxed) {
                    for _ in 0..200_000 {
                        x = (x * 1.000001 + 0.3).sin() + 1.5;
                    }
                    std::hint::black_box(x);
                }
            }));
        }

        let mut times: Vec<f64> = Vec::with_capacity(1 << 20);
        let mut last = hindsight_engine::clock::now();
        let pacer = hindsight_engine::clock::HighResTimer::new()?;
        let mut next_frame = last;
        let mut msg = MSG::default();
        'run: loop {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT {
                    break 'run;
                }
                DispatchMessageW(&msg);
            }
            if args.cap > 0.0 {
                next_frame = (next_frame + (1e7 / args.cap) as i64).max(hindsight_engine::clock::now());
                pacer.sleep_until(next_frame);
            }
            let now = hindsight_engine::clock::now();
            let t = (now - start) as f64 / 1e7;
            if t > args.seconds + args.warmup + args.tail {
                break;
            }
            let ms = (t * 1000.0) as u32;
            let flash = args.beep && ms % 2000 < 100 && ms >= 1000;
            let c = Constants {
                time: t as f32,
                load: args.load,
                code: ms & 0xFF_FFFF,
                flash: flash as u32,
                size: [args.width as f32, args.height as f32],
                pad: [0.0; 2],
            };
            if let Some(cb) = &cb {
                context.UpdateSubresource(cb, 0, None, &c as *const _ as _, 0, 0);
            }
            context.OMSetRenderTargets(Some(&[rtv.clone()]), None);
            context.RSSetViewports(Some(&[D3D11_VIEWPORT {
                Width: args.width as f32,
                Height: args.height as f32,
                MaxDepth: 1.0,
                ..Default::default()
            }]));
            context.IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            context.VSSetShader(vs.as_ref(), None);
            context.PSSetShader(ps.as_ref(), None);
            context.PSSetConstantBuffers(0, Some(&[cb.clone()]));
            context.Draw(3, 0);
            let flags = if args.vsync == 0 {
                DXGI_PRESENT_ALLOW_TEARING
            } else {
                DXGI_PRESENT(0)
            };
            let _ = back1.Present(args.vsync, flags);
            let done = hindsight_engine::clock::now();
            if t >= args.warmup && t <= args.warmup + args.seconds {
                times.push((done - last) as f64 / 10_000.0);
            }
            last = done;
        }
        stop.store(true, Relaxed);
        for w in workers {
            let _ = w.join();
        }
        let mut r = RECT::default();
        let _ = GetWindowRect(hwnd, &mut r);
        let mut sorted = times.clone();
        sorted.sort_by(|a, b| a.total_cmp(b));
        let total: f64 = times.iter().sum();
        let avg = times.len() as f64 / (total / 1000.0);
        let worst = |share: f64| {
            let n = ((sorted.len() as f64 * share).ceil() as usize).max(1);
            let tail = &sorted[sorted.len().saturating_sub(n)..];
            1000.0 / (tail.iter().sum::<f64>() / tail.len().max(1) as f64)
        };
        let json = format!(
            "{{\"frames\":{},\"avgFps\":{:.2},\"low1Fps\":{:.2},\"low01Fps\":{:.2},\"p50Ms\":{:.3},\"p99Ms\":{:.3},\"p999Ms\":{:.3},\"maxMs\":{:.3}}}",
            times.len(),
            avg,
            worst(0.01),
            worst(0.001),
            percentile(&sorted, 0.5),
            percentile(&sorted, 0.99),
            percentile(&sorted, 0.999),
            sorted.last().copied().unwrap_or(0.0)
        );
        println!("{json}");
        if let Some(p) = args.json {
            let _ = std::fs::write(p, json);
        }
    }
    Ok(())
}

fn beeper(start: i64, stop: &AtomicBool) -> Result<()> {
    use windows::Win32::Media::Audio::*;
    use windows::Win32::Media::Multimedia::WAVE_FORMAT_IEEE_FLOAT;
    use windows::Win32::System::Com::*;
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let d = e.GetDefaultAudioEndpoint(eRender, eConsole)?;
        let c: IAudioClient = d.Activate(CLSCTX_ALL, None)?;
        let fmt = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_IEEE_FLOAT as u16,
            nChannels: 2,
            nSamplesPerSec: 48_000,
            nAvgBytesPerSec: 48_000 * 8,
            nBlockAlign: 8,
            wBitsPerSample: 32,
            cbSize: 0,
        };
        c.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
            2_000_000,
            0,
            &fmt,
            None,
        )?;
        let size = c.GetBufferSize()?;
        let render: IAudioRenderClient = c.GetService()?;
        let clock: IAudioClock = c.GetService()?;
        let freq = clock.GetFrequency()? as f64;
        let mut written: u64 = 0;
        c.Start()?;
        while !stop.load(Relaxed) {
            let free = size - c.GetCurrentPadding()?;
            if free > 0 {
                let mut pos = 0u64;
                let mut qpc = 0u64;
                clock.GetPosition(&mut pos, Some(&mut qpc))?;
                let played = pos as f64 / freq * 48_000.0;
                let p = render.GetBuffer(free)? as *mut [f32; 2];
                for i in 0..free as u64 {
                    let ahead = (written + i) as f64 - played;
                    let at = qpc as f64 + ahead / 48_000.0 * 1e7;
                    let ms = (at - start as f64) / 10_000.0;
                    let on = ms >= 1000.0 && qpc != 0 && (ms % 2000.0) < 100.0;
                    let v = if on {
                        ((ms / 1000.0) * 1000.0 * std::f64::consts::TAU).sin() as f32 * 0.03
                    } else {
                        0.0
                    };
                    *p.add(i as usize) = [v, v];
                }
                render.ReleaseBuffer(free, 0)?;
                written += free as u64;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        c.Stop()?;
    }
    Ok(())
}
