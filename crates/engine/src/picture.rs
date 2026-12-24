//! Scaling and JPEG encoding.

use base64::Engine as _;
use dp_core::geometry::{Rect, View};
use dp_core::platform::Frame;
use fast_image_resize::images::{Image, ImageRef};
use fast_image_resize::{FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer};
use jpeg_encoder::{ColorType, Encoder};

#[derive(Debug, thiserror::Error)]
#[error("cannot encode the screen image: {0}")]
pub struct PictureError(String);

fn fail(e: impl std::fmt::Display) -> PictureError {
    PictureError(e.to_string())
}

/// Paints areas black. `areas` are desktop coordinates.
pub fn black_out(frame: &mut Frame, areas: &[Rect]) {
    let b = frame.bounds;
    let stride = b.width() as usize * 4;
    for area in areas.iter().filter_map(|a| a.intersect(&b)) {
        let from = (area.left - b.left) as usize * 4;
        let to = (area.right - b.left) as usize * 4;
        for y in (area.top - b.top) as usize..(area.bottom - b.top) as usize {
            frame.pixels[y * stride + from..y * stride + to].fill(0);
        }
    }
}

/// Scales a frame to the size of `view` and returns it as a JPEG.
pub fn encode(frame: &Frame, view: &View, quality: u8) -> Result<Vec<u8>, PictureError> {
    let (w, h) = (frame.bounds.width() as u32, frame.bounds.height() as u32);
    let mut scaled = Image::new(view.width, view.height, PixelType::U8x4);
    let pixels: &[u8] = if (w, h) == (view.width, view.height) {
        &frame.pixels
    } else {
        let source = ImageRef::new(w, h, &frame.pixels, PixelType::U8x4).map_err(fail)?;
        // The fourth byte is unused, not transparency.
        let options = ResizeOptions::new()
            .resize_alg(ResizeAlg::Convolution(FilterType::Bilinear))
            .use_alpha(false);
        Resizer::new()
            .resize(&source, &mut scaled, &options)
            .map_err(fail)?;
        scaled.buffer()
    };
    encode_jpeg(pixels, view.width, view.height, quality.clamp(1, 100))
}

/// Strips encoded at the same time.
const STRIPS: usize = 4;
/// Tallest block row any subsampling uses.
const BLOCK: usize = 16;

/// Encodes horizontal strips in parallel and joins them with JPEG restart
/// markers, which exist for exactly this: each strip decodes on its own.
fn encode_jpeg(pixels: &[u8], w: u32, h: u32, quality: u8) -> Result<Vec<u8>, PictureError> {
    let row = w as usize * 4;
    let strip_height = (h as usize).div_ceil(STRIPS).next_multiple_of(BLOCK);
    let strips: Vec<Vec<u8>> = std::thread::scope(|scope| {
        let threads: Vec<_> = pixels
            .chunks(strip_height * row)
            .map(|part| scope.spawn(move || encode_strip(part, w, part.len() / row, quality)))
            .collect();
        threads
            .into_iter()
            .map(|t| t.join().unwrap_or_else(|_| Err(fail("encoder crashed"))))
            .collect::<Result<_, _>>()
    })?;
    if let [single] = strips.as_slice() {
        return Ok(single.clone());
    }
    let malformed = || fail("unexpected JPEG layout");
    let mut jpeg = Vec::with_capacity(strips.iter().map(Vec::len).sum());
    for (i, strip) in strips.iter().enumerate() {
        let layout = Layout::of(strip).ok_or_else(malformed)?;
        if i == 0 {
            // Restart after each strip, counted in blocks.
            let per_row = (w as usize).div_ceil(layout.block_width);
            let interval = per_row * strip_height / layout.block_height;
            let interval = u16::try_from(interval).map_err(fail)?.to_be_bytes();
            jpeg.extend_from_slice(&strip[..layout.scan_header]);
            // The frame header still says how tall the first strip is.
            let height = u16::try_from(h).map_err(fail)?.to_be_bytes();
            jpeg[layout.height..layout.height + 2].copy_from_slice(&height);
            jpeg.extend_from_slice(&[0xff, 0xdd, 0, 4, interval[0], interval[1]]);
            jpeg.extend_from_slice(&strip[layout.scan_header..layout.data]);
        } else {
            jpeg.extend_from_slice(&[0xff, 0xd0 + ((i - 1) % 8) as u8]);
        }
        jpeg.extend_from_slice(&strip[layout.data..strip.len() - 2]);
    }
    jpeg.extend_from_slice(&[0xff, 0xd9]);
    Ok(jpeg)
}

fn encode_strip(pixels: &[u8], w: u32, h: usize, quality: u8) -> Result<Vec<u8>, PictureError> {
    let mut jpeg = Vec::with_capacity(64 * 1024);
    let (w, h) = (
        u16::try_from(w).map_err(fail)?,
        u16::try_from(h).map_err(fail)?,
    );
    Encoder::new(&mut jpeg, quality)
        .encode(pixels, w, h, ColorType::Bgra)
        .map_err(fail)?;
    Ok(jpeg)
}

/// Positions inside a JPEG file.
struct Layout {
    /// Of the image height in the frame header.
    height: usize,
    block_width: usize,
    block_height: usize,
    /// Of the scan header marker.
    scan_header: usize,
    /// Of the compressed data.
    data: usize,
}

impl Layout {
    fn of(jpeg: &[u8]) -> Option<Self> {
        let mut at = 2; // after the start marker
        let mut frame = None;
        loop {
            let marker = *jpeg.get(at + 1)?;
            let len = usize::from(u16::from_be_bytes([*jpeg.get(at + 2)?, *jpeg.get(at + 3)?]));
            match marker {
                // Baseline frame: length, precision, height, width, count,
                // then id, sampling and table of the first component.
                0xc0 => frame = Some((at + 5, *jpeg.get(at + 11)?)),
                0xda => {
                    let (height, sampling) = frame?;
                    return Some(Self {
                        height,
                        block_width: usize::from(sampling >> 4) * 8,
                        block_height: usize::from(sampling & 15) * 8,
                        scan_header: at,
                        data: at + 2 + len,
                    });
                }
                _ => {}
            }
            at += 2 + len;
        }
    }
}

pub fn to_base64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn black_out_touches_only_the_area() {
        let mut frame = Frame {
            bounds: Rect::new(-10, 0, 0, 10),
            pixels: vec![255; 400],
        };
        black_out(&mut frame, &[Rect::new(-2, 8, 50, 50)]);
        let black = frame.pixels.chunks(4).filter(|p| p[0] == 0).count();
        assert_eq!(black, 4);
        assert_eq!(frame.pixels[(8 * 10 + 8) * 4], 0);
    }

    /// A picture with detail everywhere, so that misplaced strips show.
    fn pattern(w: usize, h: usize) -> Vec<u8> {
        (0..w * h)
            .flat_map(|i| {
                let (x, y) = (i % w, i / w);
                [(x * 2) as u8, (y * 3) as u8, ((x + y) / 2) as u8, 0]
            })
            .collect()
    }

    fn decode(jpeg: &[u8]) -> (u16, u16, Vec<u8>) {
        let mut decoder = jpeg_decoder::Decoder::new(jpeg);
        let pixels = decoder.decode().unwrap();
        let info = decoder.info().unwrap();
        (info.width, info.height, pixels)
    }

    #[test]
    fn joined_strips_decode_like_one_picture() {
        for (w, h) in [(200, 150), (1280, 720), (33, 65), (64, 9)] {
            let pixels = pattern(w, h);
            for quality in [75, 95] {
                let joined = encode_jpeg(&pixels, w as u32, h as u32, quality).unwrap();
                let whole = encode_strip(&pixels, w as u32, h, quality).unwrap();
                assert!(decode(&joined) == decode(&whole), "{w}x{h} at {quality}");
            }
        }
    }

    #[test]
    fn scales_to_the_view() {
        let bounds = Rect::new(0, 0, 640, 320);
        let frame = Frame {
            bounds,
            pixels: pattern(640, 320),
        };
        let jpeg = encode(&frame, &View::fit(bounds, 160), 75).unwrap();
        let (w, h, _) = decode(&jpeg);
        assert_eq!((w, h), (160, 80));
    }
}
