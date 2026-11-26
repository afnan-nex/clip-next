use std::mem::ManuallyDrop;

use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_RENDER_TARGET, D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
    D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC,
    D3D11_USAGE_DEFAULT, D3D11_USAGE_STAGING, D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
    D3D11_VIDEO_PROCESSOR_COLOR_SPACE, D3D11_VIDEO_PROCESSOR_CONTENT_DESC,
    D3D11_VIDEO_PROCESSOR_FORMAT_SUPPORT_OUTPUT, D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC,
    D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0, D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC,
    D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0, D3D11_VIDEO_PROCESSOR_STREAM,
    D3D11_VIDEO_USAGE_PLAYBACK_NORMAL, D3D11_VPIV_DIMENSION_TEXTURE2D,
    D3D11_VPOV_DIMENSION_TEXTURE2D, D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext,
    ID3D11Texture2D, ID3D11VideoContext, ID3D11VideoContext1, ID3D11VideoDevice,
    ID3D11VideoProcessor, ID3D11VideoProcessorEnumerator, ID3D11VideoProcessorInputView,
    ID3D11VideoProcessorOutputView,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709, DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709,
    DXGI_FORMAT_NV12, DXGI_RATIONAL, DXGI_SAMPLE_DESC,
};
use windows::core::Interface;

use crate::recorder::pacer::ensure_even_dimension;

/// Target dimensions for GPU BGRA-to-NV12 conversion (always even-aligned).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GpuConvertTarget {
    pub width: u32,
    pub height: u32,
}

impl GpuConvertTarget {
    /// Creates an even-aligned `GpuConvertTarget` from `(width, height)`.
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width: ensure_even_dimension(width),
            height: ensure_even_dimension(height),
        }
    }
}

/// Copies a mapped D3D11 staging texture (`DXGI_FORMAT_NV12`) into a tightly packed
/// `width * height * 3 / 2` NV12 buffer (Y plane followed by interleaved UV plane),
/// validating pointers, even dimensions, `RowPitch`, and checked arithmetic.
///
/// # Safety
///
/// `data` must point to a valid mapped `D3D11_MAPPED_SUBRESOURCE::pData` buffer readable for at
/// least `height * row_pitch + (height / 2 - 1) * row_pitch + width` bytes for the duration of
/// this call.
pub unsafe fn copy_d3d11_staging_nv12(
    data: *const u8,
    row_pitch: u32,
    width: u32,
    height: u32,
) -> Result<Vec<u8>, &'static str> {
    if data.is_null() {
        return Err("D3D11 mapped NV12 staging pointer is null");
    }
    if width == 0 || height == 0 {
        return Err("NV12 capture dimensions must be positive");
    }
    if !width.is_multiple_of(2) || !height.is_multiple_of(2) {
        return Err("NV12 capture dimensions must be even");
    }

    let w = width as usize;
    let h = height as usize;
    let pitch = row_pitch as usize;

    if pitch < w {
        return Err("D3D11 NV12 RowPitch is smaller than width");
    }

    let y_bytes = w
        .checked_mul(h)
        .ok_or("NV12 Y plane byte size overflowed usize")?;
    let uv_rows = h / 2;
    let uv_bytes = w
        .checked_mul(uv_rows)
        .ok_or("NV12 UV plane byte size overflowed usize")?;
    let total_bytes = y_bytes
        .checked_add(uv_bytes)
        .ok_or("NV12 total byte size overflowed usize")?;

    let _y_plane_span = (h - 1)
        .checked_mul(pitch)
        .and_then(|offset| offset.checked_add(w))
        .ok_or("D3D11 NV12 Y plane span overflowed usize")?;
    let uv_start = h
        .checked_mul(pitch)
        .ok_or("D3D11 NV12 UV start offset overflowed usize")?;
    let total_mapped = (uv_rows - 1)
        .checked_mul(pitch)
        .and_then(|offset| uv_start.checked_add(offset))
        .and_then(|offset| offset.checked_add(w))
        .ok_or("D3D11 NV12 mapped buffer span overflowed usize")?;

    // SAFETY: Caller guarantees `data` is valid for `total_mapped` bytes while mapped.
    let src = unsafe { std::slice::from_raw_parts(data, total_mapped) };
    let mut dst = Vec::with_capacity(total_bytes);

    if pitch == w {
        dst.extend_from_slice(&src[..total_bytes]);
    } else {
        for y in 0..h {
            let start = y * pitch;
            dst.extend_from_slice(&src[start..start + w]);
        }
        for row in 0..uv_rows {
            let start = uv_start + row * pitch;
            dst.extend_from_slice(&src[start..start + w]);
        }
    }

    Ok(dst)
}

/// Deterministic CPU fallback converting a tightly packed BGRA32 frame (`src_w x src_h`)
/// to studio-range BT.709 NV12 (`dst_w x dst_h`, even dimensions) when `VideoProcessorBlt`
/// fails mid-session (`D-02`).
pub fn bgra_to_nv12_bt709(
    bgra: &[u8],
    src_w: u32,
    src_h: u32,
    dst_w: u32,
    dst_h: u32,
) -> Result<Vec<u8>, &'static str> {
    if src_w == 0 || src_h == 0 || dst_w == 0 || dst_h == 0 {
        return Err("Source and destination dimensions must be positive");
    }
    if !dst_w.is_multiple_of(2) || !dst_h.is_multiple_of(2) {
        return Err("NV12 destination dimensions must be even");
    }

    let sw = src_w as usize;
    let sh = src_h as usize;
    let dw = dst_w as usize;
    let dh = dst_h as usize;

    let expected_src = sw
        .checked_mul(sh)
        .and_then(|px| px.checked_mul(4))
        .ok_or("BGRA source byte size overflowed usize")?;
    if bgra.len() < expected_src {
        return Err("BGRA input slice is smaller than src_w * src_h * 4");
    }

    let y_len = dw
        .checked_mul(dh)
        .ok_or("NV12 Y plane byte size overflowed usize")?;
    let uv_len = dw
        .checked_mul(dh / 2)
        .ok_or("NV12 UV plane byte size overflowed usize")?;
    let total_len = y_len
        .checked_add(uv_len)
        .ok_or("NV12 total byte size overflowed usize")?;

    let mut nv12 = vec![0u8; total_len];
    let (y_plane, uv_plane) = nv12.split_at_mut(y_len);

    // Precompute nearest-neighbor source coordinate maps to avoid per-pixel divisions.
    let x_map: Vec<usize> = (0..dw).map(|dx| (dx * sw) / dw).collect();
    let y_map: Vec<usize> = (0..dh).map(|dy| (dy * sh) / dh).collect();

    for (dy, &sy) in y_map.iter().enumerate() {
        let src_row = sy * sw * 4;
        let y_row = dy * dw;
        for (dx, &sx) in x_map.iter().enumerate() {
            let p = src_row + sx * 4;
            let b = bgra[p] as f32;
            let g = bgra[p + 1] as f32;
            let r = bgra[p + 2] as f32;
            let y = (16.0 + 0.182_586 * r + 0.614_231 * g + 0.062_007 * b)
                .round()
                .clamp(16.0, 235.0) as u8;
            y_plane[y_row + dx] = y;
        }
    }

    for by in 0..(dh / 2) {
        let sy0 = y_map[by * 2];
        let sy1 = y_map[by * 2 + 1];
        let uv_row = by * dw;
        for bx in 0..(dw / 2) {
            let sx0 = x_map[bx * 2];
            let sx1 = x_map[bx * 2 + 1];

            let p00 = (sy0 * sw + sx0) * 4;
            let p10 = (sy0 * sw + sx1) * 4;
            let p01 = (sy1 * sw + sx0) * 4;
            let p11 = (sy1 * sw + sx1) * 4;

            let b = (bgra[p00] as f32
                + bgra[p10] as f32
                + bgra[p01] as f32
                + bgra[p11] as f32)
                * 0.25;
            let g = (bgra[p00 + 1] as f32
                + bgra[p10 + 1] as f32
                + bgra[p01 + 1] as f32
                + bgra[p11 + 1] as f32)
                * 0.25;
            let r = (bgra[p00 + 2] as f32
                + bgra[p10 + 2] as f32
                + bgra[p01 + 2] as f32
                + bgra[p11 + 2] as f32)
                * 0.25;

            let u = (128.0 - 0.100_644 * r - 0.338_572 * g + 0.439_216 * b)
                .round()
                .clamp(16.0, 240.0) as u8;
            let v = (128.0 + 0.439_216 * r - 0.398_942 * g - 0.040_274 * b)
                .round()
                .clamp(16.0, 240.0) as u8;

            uv_plane[uv_row + bx * 2] = u;
            uv_plane[uv_row + bx * 2 + 1] = v;
        }
    }

    Ok(nv12)
}

struct CachedProcessorPipeline {
    src_w: u32,
    src_h: u32,
    dst_w: u32,
    dst_h: u32,
    enumerator: ID3D11VideoProcessorEnumerator,
    processor: ID3D11VideoProcessor,
    nv12_rt: ID3D11Texture2D,
    output_view: ID3D11VideoProcessorOutputView,
    nv12_staging: ID3D11Texture2D,
}

/// GPU-assisted BGRA -> NV12 converter & scaler using D3D11 Video Processor
/// (`ID3D11VideoDevice` / `ID3D11VideoContext::VideoProcessorBlt`).
pub struct D3D11VideoConverter {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    video_device: ID3D11VideoDevice,
    video_context: ID3D11VideoContext,
    pipeline: Option<CachedProcessorPipeline>,
}

impl D3D11VideoConverter {
    /// Creates a new `D3D11VideoConverter` bound to an existing capture `ID3D11Device` and
    /// `ID3D11DeviceContext`.
    pub fn new(device: ID3D11Device, context: ID3D11DeviceContext) -> Result<Self, String> {
        let video_device: ID3D11VideoDevice = device
            .cast()
            .map_err(|e| format!("ID3D11VideoDevice not supported on capture device: {e}"))?;
        let video_context: ID3D11VideoContext = context
            .cast()
            .map_err(|e| format!("ID3D11VideoContext not supported on capture context: {e}"))?;

        Ok(Self {
            device,
            context,
            video_device,
            video_context,
            pipeline: None,
        })
    }

    /// Converts a GPU-resident BGRA `ID3D11Texture2D` (`src_w x src_h`) into tightly packed
    /// BT.709 NV12 bytes at even `(dst_w, dst_h)`.
    pub fn convert_bgra_texture_to_nv12(
        &mut self,
        src_tex: &ID3D11Texture2D,
        src_w: u32,
        src_h: u32,
        dst_w: u32,
        dst_h: u32,
    ) -> Result<Vec<u8>, String> {
        if src_w == 0 || src_h == 0 {
            return Err("Source texture dimensions must be positive".to_string());
        }
        let dst_w = ensure_even_dimension(dst_w);
        let dst_h = ensure_even_dimension(dst_h);
        if dst_w == 0 || dst_h == 0 {
            return Err("Destination NV12 dimensions must be positive".to_string());
        }

        self.ensure_pipeline(src_w, src_h, dst_w, dst_h)?;
        let pipeline = self
            .pipeline
            .as_ref()
            .ok_or_else(|| "D3D11VideoConverter pipeline was not initialized".to_string())?;

        let input_desc = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
            FourCC: 0,
            ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 {
                Texture2D: windows::Win32::Graphics::Direct3D11::D3D11_TEX2D_VPIV {
                    MipSlice: 0,
                    ArraySlice: 0,
                },
            },
        };

        let mut input_view: Option<ID3D11VideoProcessorInputView> = None;
        unsafe {
            self.video_device
                .CreateVideoProcessorInputView(
                    src_tex,
                    &pipeline.enumerator,
                    &input_desc,
                    Some(&mut input_view),
                )
                .map_err(|e| format!("CreateVideoProcessorInputView failed: {e}"))?;
        }

        let mut stream = D3D11_VIDEO_PROCESSOR_STREAM {
            Enable: true.into(),
            pInputSurface: ManuallyDrop::new(input_view),
            ..Default::default()
        };

        let blt_res = unsafe {
            self.video_context.VideoProcessorBlt(
                &pipeline.processor,
                &pipeline.output_view,
                0,
                std::slice::from_ref(&stream),
            )
        };

        // Unconditionally release the input view COM reference even if VideoProcessorBlt fails
        // to prevent per-frame VRAM/RAM leaks (T-08-02).
        unsafe {
            ManuallyDrop::drop(&mut stream.pInputSurface);
        }

        blt_res.map_err(|e| format!("VideoProcessorBlt failed: {e}"))?;

        unsafe {
            self.context
                .CopyResource(&pipeline.nv12_staging, &pipeline.nv12_rt);
        }

        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        unsafe {
            self.context
                .Map(&pipeline.nv12_staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                .map_err(|e| format!("Map NV12 staging texture failed: {e}"))?;
        }

        let copy_res = unsafe {
            copy_d3d11_staging_nv12(
                mapped.pData.cast::<u8>(),
                mapped.RowPitch,
                dst_w,
                dst_h,
            )
        };

        unsafe {
            self.context.Unmap(&pipeline.nv12_staging, 0);
        }

        copy_res.map_err(|e| e.to_string())
    }

    fn ensure_pipeline(
        &mut self,
        src_w: u32,
        src_h: u32,
        dst_w: u32,
        dst_h: u32,
    ) -> Result<(), String> {
        if let Some(p) = &self.pipeline
            && p.src_w == src_w
            && p.src_h == src_h
            && p.dst_w == dst_w
            && p.dst_h == dst_h
        {
            return Ok(());
        }

        let content_desc = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
            InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            InputFrameRate: DXGI_RATIONAL {
                Numerator: 60,
                Denominator: 1,
            },
            InputWidth: src_w,
            InputHeight: src_h,
            OutputFrameRate: DXGI_RATIONAL {
                Numerator: 60,
                Denominator: 1,
            },
            OutputWidth: dst_w,
            OutputHeight: dst_h,
            Usage: D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
        };

        let enumerator = unsafe {
            self.video_device
                .CreateVideoProcessorEnumerator(&content_desc)
                .map_err(|e| format!("CreateVideoProcessorEnumerator failed: {e}"))?
        };

        let flags = unsafe {
            enumerator
                .CheckVideoProcessorFormat(DXGI_FORMAT_NV12)
                .map_err(|e| format!("CheckVideoProcessorFormat(NV12) failed: {e}"))?
        };
        if (flags & D3D11_VIDEO_PROCESSOR_FORMAT_SUPPORT_OUTPUT.0 as u32) == 0 {
            return Err("Adapter does not support DXGI_FORMAT_NV12 VideoProcessor output".to_string());
        }

        let processor = unsafe {
            self.video_device
                .CreateVideoProcessor(&enumerator, 0)
                .map_err(|e| format!("CreateVideoProcessor failed: {e}"))?
        };

        configure_bt709_and_rects(
            &self.video_context,
            &processor,
            src_w,
            src_h,
            dst_w,
            dst_h,
        );

        let rt_desc = D3D11_TEXTURE2D_DESC {
            Width: dst_w,
            Height: dst_h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_NV12,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let mut nv12_rt: Option<ID3D11Texture2D> = None;
        unsafe {
            self.device
                .CreateTexture2D(&rt_desc, None, Some(&mut nv12_rt))
                .map_err(|e| format!("CreateTexture2D (NV12 RT) failed: {e}"))?;
        }
        let nv12_rt = nv12_rt.ok_or_else(|| "CreateTexture2D returned null NV12 RT".to_string())?;

        let output_desc = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
            ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 {
                Texture2D: windows::Win32::Graphics::Direct3D11::D3D11_TEX2D_VPOV { MipSlice: 0 },
            },
        };
        let mut output_view: Option<ID3D11VideoProcessorOutputView> = None;
        unsafe {
            self.video_device
                .CreateVideoProcessorOutputView(
                    &nv12_rt,
                    &enumerator,
                    &output_desc,
                    Some(&mut output_view),
                )
                .map_err(|e| format!("CreateVideoProcessorOutputView failed: {e}"))?;
        }
        let output_view =
            output_view.ok_or_else(|| "CreateVideoProcessorOutputView returned null".to_string())?;

        let staging_desc = D3D11_TEXTURE2D_DESC {
            Width: dst_w,
            Height: dst_h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_NV12,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            MiscFlags: 0,
        };
        let mut nv12_staging: Option<ID3D11Texture2D> = None;
        unsafe {
            self.device
                .CreateTexture2D(&staging_desc, None, Some(&mut nv12_staging))
                .map_err(|e| format!("CreateTexture2D (NV12 staging) failed: {e}"))?;
        }
        let nv12_staging =
            nv12_staging.ok_or_else(|| "CreateTexture2D returned null NV12 staging".to_string())?;

        self.pipeline = Some(CachedProcessorPipeline {
            src_w,
            src_h,
            dst_w,
            dst_h,
            enumerator,
            processor,
            nv12_rt,
            output_view,
            nv12_staging,
        });
        Ok(())
    }
}

fn configure_bt709_and_rects(
    video_context: &ID3D11VideoContext,
    processor: &ID3D11VideoProcessor,
    src_w: u32,
    src_h: u32,
    dst_w: u32,
    dst_h: u32,
) {
    if let Ok(vc1) = video_context.cast::<ID3D11VideoContext1>() {
        unsafe {
            vc1.VideoProcessorSetStreamColorSpace1(
                processor,
                0,
                DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709,
            );
            vc1.VideoProcessorSetOutputColorSpace1(
                processor,
                DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709,
            );
        }
    } else {
        // Legacy D3D11.0 fallback:
        // Bit 0: Usage (0 = Playback), Bit 1: RGB_Range (0 = Full 0-255),
        // Bit 2: YCbCr_Matrix (1 = BT.709), Bit 3: YCbCr_xvYCC (0), Bits 4-5: Nominal_Range (1 = 16-235).
        let stream_rgb_full = D3D11_VIDEO_PROCESSOR_COLOR_SPACE { _bitfield: 0x00 };
        let output_bt709_studio = D3D11_VIDEO_PROCESSOR_COLOR_SPACE {
            _bitfield: (1 << 2) | (1 << 4),
        };
        unsafe {
            video_context.VideoProcessorSetStreamColorSpace(processor, 0, &stream_rgb_full);
            video_context.VideoProcessorSetOutputColorSpace(processor, &output_bt709_studio);
        }
    }

    let src_rect = RECT {
        left: 0,
        top: 0,
        right: src_w as i32,
        bottom: src_h as i32,
    };
    let dst_rect = RECT {
        left: 0,
        top: 0,
        right: dst_w as i32,
        bottom: dst_h as i32,
    };
    unsafe {
        video_context.VideoProcessorSetStreamSourceRect(processor, 0, true, Some(&src_rect));
        video_context.VideoProcessorSetStreamDestRect(processor, 0, true, Some(&dst_rect));
        video_context.VideoProcessorSetOutputTargetRect(processor, true, Some(&dst_rect));
    }
}

/// Probes whether the primary hardware D3D11 adapter supports `ID3D11VideoDevice` with
/// `DXGI_FORMAT_NV12` video processor output (`D-02`). Returns `false` cleanly on unsupported
/// adapters or headless/VM environments.
pub fn probe_nv12_video_processor_support() -> bool {
    let feature_levels = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0];
    let mut device: Option<ID3D11Device> = None;
    let mut context: Option<ID3D11DeviceContext> = None;

    let hr = unsafe {
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            Default::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&feature_levels),
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )
    };
    if hr.is_err() {
        return false;
    }

    let Some(device) = device else {
        return false;
    };
    let Ok(video_device) = device.cast::<ID3D11VideoDevice>() else {
        return false;
    };

    let desc = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
        InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
        InputFrameRate: DXGI_RATIONAL {
            Numerator: 60,
            Denominator: 1,
        },
        InputWidth: 1920,
        InputHeight: 1080,
        OutputFrameRate: DXGI_RATIONAL {
            Numerator: 60,
            Denominator: 1,
        },
        OutputWidth: 1920,
        OutputHeight: 1080,
        Usage: D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
    };

    let Ok(enumerator) = (unsafe { video_device.CreateVideoProcessorEnumerator(&desc) }) else {
        return false;
    };
    let Ok(flags) = (unsafe { enumerator.CheckVideoProcessorFormat(DXGI_FORMAT_NV12) }) else {
        return false;
    };

    (flags & D3D11_VIDEO_PROCESSOR_FORMAT_SUPPORT_OUTPUT.0 as u32) != 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Graphics::Direct3D11::D3D11_SUBRESOURCE_DATA;
    use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;

    #[test]
    fn copy_staging_nv12_handles_padded_row_pitch() {
        // 4x2 NV12 image with RowPitch = 8 (4 bytes pixel data + 4 bytes padding per row)
        // Y has 2 rows of pitch 8 (16 bytes), UV starts at offset 16 and has 1 row of pitch 8.
        let mut mapped = [0u8; 24];
        mapped[0..4].copy_from_slice(&[16, 17, 18, 19]);
        mapped[8..12].copy_from_slice(&[20, 21, 22, 23]);
        mapped[16..20].copy_from_slice(&[128, 129, 130, 131]);

        let out = unsafe { copy_d3d11_staging_nv12(mapped.as_ptr(), 8, 4, 2) }
            .expect("valid padded NV12 staging copy should succeed");

        assert_eq!(out, vec![16, 17, 18, 19, 20, 21, 22, 23, 128, 129, 130, 131]);
    }

    #[test]
    fn copy_staging_nv12_rejects_invalid_and_odd_inputs() {
        let dummy = [0u8; 64];
        assert!(unsafe { copy_d3d11_staging_nv12(std::ptr::null(), 4, 4, 2) }.is_err());
        assert!(unsafe { copy_d3d11_staging_nv12(dummy.as_ptr(), 4, 0, 2) }.is_err());
        assert!(unsafe { copy_d3d11_staging_nv12(dummy.as_ptr(), 4, 4, 0) }.is_err());
        assert!(unsafe { copy_d3d11_staging_nv12(dummy.as_ptr(), 4, 3, 2) }.is_err());
        assert!(unsafe { copy_d3d11_staging_nv12(dummy.as_ptr(), 4, 4, 3) }.is_err());
        assert!(unsafe { copy_d3d11_staging_nv12(dummy.as_ptr(), 2, 4, 2) }.is_err());
    }

    #[test]
    fn bgra_to_nv12_bt709_produces_expected_luma_and_chroma() {
        // 2x2 solid white BGRA -> Y=235, U=128, V=128
        let white_bgra = [255u8; 2 * 2 * 4];
        let white_nv12 = bgra_to_nv12_bt709(&white_bgra, 2, 2, 2, 2).expect("white nv12");
        assert_eq!(white_nv12.len(), 6);
        assert_eq!(&white_nv12[..4], &[235, 235, 235, 235]);
        assert!((white_nv12[4] as i32 - 128).abs() <= 1);
        assert!((white_nv12[5] as i32 - 128).abs() <= 1);

        // 2x2 solid black BGRA -> Y=16, U=128, V=128
        let black_bgra = [0u8, 0, 0, 255].repeat(4);
        let black_nv12 = bgra_to_nv12_bt709(&black_bgra, 2, 2, 4, 4).expect("scaled black nv12");
        assert_eq!(black_nv12.len(), 4 * 4 * 3 / 2);
        assert!(black_nv12[..16].iter().all(|&y| y == 16));
        assert!(black_nv12[16..].iter().all(|&uv| uv == 128));
    }

    #[test]
    fn d3d11_video_processor_probe_and_smoke_convert() {
        let supported = probe_nv12_video_processor_support();
        if !supported {
            return;
        }

        let feature_levels = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0];
        let mut device: Option<ID3D11Device> = None;
        let mut context: Option<ID3D11DeviceContext> = None;
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                Default::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&feature_levels),
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )
            .expect("D3D11CreateDevice");
        }
        let device = device.expect("device");
        let context = context.expect("context");
        let mut converter =
            D3D11VideoConverter::new(device.clone(), context).expect("D3D11VideoConverter::new");

        let src_w = 64u32;
        let src_h = 64u32;
        let dst_w = 32u32;
        let dst_h = 32u32;
        let bgra_data = [200u8, 100, 50, 255].repeat((src_w * src_h) as usize);

        let desc = D3D11_TEXTURE2D_DESC {
            Width: src_w,
            Height: src_h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: 0,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let init = D3D11_SUBRESOURCE_DATA {
            pSysMem: bgra_data.as_ptr().cast(),
            SysMemPitch: src_w * 4,
            SysMemSlicePitch: 0,
        };
        let mut src_tex: Option<ID3D11Texture2D> = None;
        unsafe {
            device
                .CreateTexture2D(&desc, Some(&init), Some(&mut src_tex))
                .expect("CreateTexture2D");
        }
        let src_tex = src_tex.expect("src_tex");

        let nv12 = converter
            .convert_bgra_texture_to_nv12(&src_tex, src_w, src_h, dst_w, dst_h)
            .expect("convert_bgra_texture_to_nv12");
        assert_eq!(nv12.len(), (dst_w * dst_h * 3 / 2) as usize);
    }
}
