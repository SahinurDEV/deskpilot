//! Direct3D helpers shared by the capture backends.

use crate::os_error;
use dp_core::geometry::Rect;
use dp_core::{Error, Result};
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BOX, D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAP_READ,
    D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT,
    D3D11_USAGE_STAGING, D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_OUTPUT_DESC, IDXGIAdapter1, IDXGIFactory1, IDXGIOutput,
};

pub struct Gpu {
    pub device: ID3D11Device,
    pub context: ID3D11DeviceContext,
    staging: ID3D11Texture2D,
}

/// The adapter and output that show the monitor at `bounds`.
pub fn find_output(bounds: Rect) -> Result<(IDXGIAdapter1, IDXGIOutput, DXGI_OUTPUT_DESC)> {
    // SAFETY: creates a COM object; no preconditions.
    let factory: IDXGIFactory1 =
        unsafe { CreateDXGIFactory1() }.map_err(os_error("CreateDXGIFactory1"))?;
    // SAFETY (all calls below): methods on live COM objects. Enumeration ends
    // with an error, which is also how a missing monitor shows up.
    for a in 0.. {
        // SAFETY: see above.
        let Ok(adapter) = (unsafe { factory.EnumAdapters1(a) }) else {
            break;
        };
        for o in 0.. {
            // SAFETY: see above.
            let Ok(output) = (unsafe { adapter.EnumOutputs(o) }) else {
                break;
            };
            // SAFETY: see above.
            let desc = unsafe { output.GetDesc() }.map_err(os_error("IDXGIOutput::GetDesc"))?;
            let r = desc.DesktopCoordinates;
            if Rect::new(r.left, r.top, r.right, r.bottom) == bounds {
                return Ok((adapter, output, desc));
            }
        }
    }
    Err(Error::Capture(
        "no graphics output shows this monitor".into(),
    ))
}

impl Gpu {
    pub fn new(adapter: &IDXGIAdapter1, bounds: Rect) -> Result<Self> {
        let (mut device, mut context) = (None, None);
        // SAFETY: the adapter is live; the out values live through the call.
        unsafe {
            D3D11CreateDevice(
                adapter,
                D3D_DRIVER_TYPE_UNKNOWN,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )
        }
        .map_err(os_error("D3D11CreateDevice"))?;
        let missing = || Error::Capture("Direct3D returned no device".into());
        let device = device.ok_or_else(missing)?;
        let context = context.ok_or_else(missing)?;
        let staging = texture(&device, bounds, true)?;
        Ok(Self {
            device,
            context,
            staging,
        })
    }

    /// Reads `area` of `texture`, whose origin is the origin of `bounds`.
    pub fn read(
        &self,
        texture: &ID3D11Texture2D,
        bounds: Rect,
        area: Rect,
        pixels: &mut Vec<u8>,
    ) -> Result<()> {
        let region = D3D11_BOX {
            left: (area.left - bounds.left) as u32,
            top: (area.top - bounds.top) as u32,
            front: 0,
            right: (area.right - bounds.left) as u32,
            bottom: (area.bottom - bounds.top) as u32,
            back: 1,
        };
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: both textures belong to this device and have the size of
        // `bounds`, which contains `area`. `mapped` lives through the call.
        unsafe {
            self.context.CopySubresourceRegion(
                &self.staging,
                0,
                0,
                0,
                0,
                texture,
                0,
                Some(&region),
            );
            self.context
                .Map(&self.staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
        }
        .map_err(os_error("ID3D11DeviceContext::Map"))?;
        let row = area.width() as usize * 4;
        pixels.clear();
        pixels.reserve(row * area.height() as usize);
        for y in 0..area.height() as usize {
            // SAFETY: the mapping covers at least `height` rows of `RowPitch`
            // bytes, each at least `row` bytes long, until Unmap below.
            let line = unsafe {
                let start = mapped.pData.cast::<u8>().add(y * mapped.RowPitch as usize);
                std::slice::from_raw_parts(start, row)
            };
            pixels.extend_from_slice(line);
        }
        // SAFETY: pairs with the successful Map above.
        unsafe { self.context.Unmap(&self.staging, 0) };
        Ok(())
    }
}

/// A texture of the size of `bounds`, readable by the CPU if `staging`.
pub fn texture(device: &ID3D11Device, bounds: Rect, staging: bool) -> Result<ID3D11Texture2D> {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: bounds.width() as u32,
        Height: bounds.height() as u32,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: if staging {
            D3D11_USAGE_STAGING
        } else {
            D3D11_USAGE_DEFAULT
        },
        CPUAccessFlags: if staging {
            D3D11_CPU_ACCESS_READ.0 as u32
        } else {
            0
        },
        ..Default::default()
    };
    let mut texture = None;
    // SAFETY: `desc` is complete and `texture` lives through the call.
    unsafe { device.CreateTexture2D(&desc, None, Some(&mut texture)) }
        .map_err(os_error("CreateTexture2D"))?;
    texture.ok_or_else(|| Error::Capture("Direct3D returned no texture".into()))
}
