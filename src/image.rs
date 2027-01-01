//! Reads the dimensions of images, turns uploads into WebP without metadata, and makes the
//! smaller copies that visitors load.
use std::io::Cursor;

use libwebp_sys as webp;

/// The widths copies come in: phones, laptops, and large or sharp screens. The kit knows them too.
pub(crate) const WIDTHS: [u32; 3] = [640, 1600, 2400];

/// JPEGs that keep the whole picture in memory while they are read take about 7 bytes a pixel.
const MAX_BUFFERED_PIXELS: u64 = 25_000_000;
/// Bounds the time that other images take, since a small file can claim any size.
const MAX_PIXELS: u64 = 100_000_000;

/// Larger uploads are made smaller. It keeps the memory for one image near 200 MB.
const MAX_STORED_PIXELS: u64 = 25_000_000;
/// Lossless WebP takes about 25 bytes a pixel to write, so it stops at the size of a 4K screen.
const MAX_LOSSLESS_PIXELS: usize = 3840 * 2160;
/// The most that WebP can hold in one direction.
const MAX_SIDE: u32 = 16_383;

/// For copies, which nothing is made of again.
const COPY_QUALITY: f32 = 75.0;
/// For what the library keeps in place of the upload: the first that makes a smaller file. The
/// first looks the same as the upload even enlarged, and copies are made of it. JPEGs that were
/// saved for the web are often smaller than that already.
const STORED_QUALITIES: [f32; 2] = [90.0, 80.0];

/// Width and height as browsers show the image, so after the rotation a camera asked for.
/// Needs only the start of a file, but a JPEG can have much before its size.
pub(crate) fn dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.starts_with(b"\xff\xd8") {
        return JpegHeader::parse(bytes).map(|header| header.shown());
    }
    let size = imagesize::blob_size(bytes).ok()?;
    let (width, height) = (size.width.try_into().ok()?, size.height.try_into().ok()?);
    (width > 0 && height > 0).then_some((width, height))
}

/// What the library keeps of an uploaded image: a PNG or JPEG as WebP, and anything that cannot
/// be one, or would be larger, as it is. Neither has the metadata of the upload, except that
/// GIF and AVIF files are not changed at all.
pub(crate) fn stored(bytes: &[u8]) -> Vec<u8> {
    let picture = match bytes {
        [0xff, 0xd8, ..] => from_jpeg(bytes, stored_size),
        [0x89, b'P', b'N', b'G', ..] => from_png(bytes, stored_size),
        _ => None,
    };
    picture
        .and_then(|picture| {
            // Text and flat colors stay exact in a lossless file, which is often the smaller
            // one too. Of a photo it is many times larger.
            let exact = (bytes.starts_with(b"\x89PNG")
                && picture.width * picture.height <= MAX_LOSSLESS_PIXELS)
                .then(|| encode(&picture, None))
                .flatten();
            STORED_QUALITIES.into_iter().find_map(|quality| {
                let file = encode(&picture, Some(quality))?;
                let file = match &exact {
                    Some(exact) if exact.len() <= file.len() * 2 => exact.clone(),
                    _ => file,
                };
                with_profile(file, &picture).filter(|file| file.len() < bytes.len())
            })
        })
        .unwrap_or_else(|| without_metadata(bytes))
}

/// A WebP copy of a PNG, JPEG or WebP, at most `width` pixels wide. None when visitors are
/// better off with the file itself: other formats, animations, damaged or huge images, and
/// copies that would not be smaller.
pub(crate) fn smaller(bytes: &[u8], width: u32) -> Option<Vec<u8>> {
    let size = |from| fit(from, width);
    let picture = match bytes {
        [0xff, 0xd8, ..] => from_jpeg(bytes, size)?,
        [0x89, b'P', b'N', b'G', ..] => from_png(bytes, size)?,
        [b'R', b'I', b'F', b'F', ..] => from_webp(bytes, size)?,
        _ => return None,
    };
    let copy = with_profile(encode(&picture, Some(COPY_QUALITY))?, &picture)?;
    (copy.len() < bytes.len()).then_some(copy)
}

struct Picture {
    width: usize,
    height: usize,
    /// 3 for RGB, 4 with alpha.
    channels: usize,
    pixels: Vec<u8>,
    /// The ICC profile that says what the colors mean. Empty for sRGB.
    profile: Vec<u8>,
}

/// The size of a copy that is at most `width` wide.
fn fit((from_width, from_height): (u32, u32), width: u32) -> (usize, usize) {
    let to = width.min(from_width);
    let height = (u64::from(from_height) * u64::from(to) + u64::from(from_width) / 2)
        / u64::from(from_width);
    (to as usize, height.max(1) as usize)
}

/// The size that the library keeps an image in: its own, unless that is too large.
fn stored_size((width, height): (u32, u32)) -> (usize, usize) {
    let pixels = f64::from(width) * f64::from(height);
    let scale = (MAX_STORED_PIXELS as f64 / pixels)
        .sqrt()
        .min(f64::from(MAX_SIDE) / f64::from(width.max(height)));
    if scale >= 1.0 {
        return (width as usize, height as usize);
    }
    let side = |from: u32| ((f64::from(from) * scale) as usize).max(1);
    (side(width), side(height))
}

/// A profile for gray or CMYK pixels does not fit the RGB of a copy.
fn rgb_profile(profile: &[u8]) -> Vec<u8> {
    match profile.get(16..20) {
        Some(b"RGB ") => profile.to_vec(),
        _ => Vec::new(),
    }
}

/// The next part of a JPEG from `at` on: its marker, and all its bytes. Like the decoders in
/// browsers, it skips what is not a part and reads a length that is too small as empty, so
/// that no part they get past is missed. None when the file ends before the part does.
fn next_jpeg_part<'a>(bytes: &'a [u8], at: &mut usize) -> Option<(u8, &'a [u8])> {
    loop {
        let start = *at + bytes.get(*at..)?.iter().position(|&byte| byte == 0xff)?;
        let marker = *bytes.get(start + 1)?;
        let end = match marker {
            // Filler before a marker.
            0xff => {
                *at = start + 1;
                continue;
            }
            // Not a marker, but 0xff in a picture.
            0 => {
                *at = start + 2;
                continue;
            }
            // Markers without a segment.
            0x01 | 0xd0..=0xd9 => start + 2,
            _ => {
                let length = u16::from_be_bytes(*bytes.get(start + 2..)?.first_chunk()?);
                start + 2 + usize::from(length.max(2))
            }
        };
        let part = bytes.get(start..end)?;
        *at = end;
        return Some((marker, part));
    }
}

struct JpegHeader {
    width: u32,
    height: u32,
    /// The EXIF orientation, 1 to 8.
    orientation: u16,
    profile: Vec<u8>,
    /// Progressive, or with its colors in separate scans: decoding holds the whole picture.
    buffered: bool,
}

impl JpegHeader {
    fn parse(bytes: &[u8]) -> Option<Self> {
        let mut header = Self {
            width: 0,
            height: 0,
            orientation: 1,
            profile: Vec::new(),
            buffered: false,
        };
        let mut colors = 0;
        let mut at = 2;
        loop {
            // The start of a scan can be the last thing a caller has read.
            let (marker, part) = next_jpeg_part(bytes, &mut at)?;
            let segment = part.get(4..).unwrap_or_default();
            match marker {
                0xe1 if segment.starts_with(b"Exif\0\0") => {
                    header.orientation = orientation(&segment[6..]).unwrap_or(1);
                }
                // Profiles over 64 KB come in numbered parts, which writers put in order.
                0xe2 if segment.starts_with(b"ICC_PROFILE\0")
                    && metadata_inside(segment).is_none() =>
                {
                    header.profile.extend_from_slice(segment.get(14..)?);
                }
                0xc0..=0xcf if !matches!(marker, 0xc4 | 0xc8 | 0xcc) => {
                    let size = segment.get(1..6)?;
                    header.height = u32::from(u16::from_be_bytes([size[0], size[1]]));
                    header.width = u32::from(u16::from_be_bytes([size[2], size[3]]));
                    colors = size[4];
                    header.buffered = matches!(marker, 0xc2 | 0xc6 | 0xca | 0xce);
                    if header.width == 0 || header.height == 0 {
                        return None;
                    }
                }
                0xda => {
                    header.buffered |= *segment.first()? < colors;
                    return (header.width > 0).then_some(header);
                }
                0xd9 => return None,
                _ => {}
            }
        }
    }

    fn turned(&self) -> bool {
        self.orientation >= 5
    }

    fn shown(&self) -> (u32, u32) {
        if self.turned() {
            (self.height, self.width)
        } else {
            (self.width, self.height)
        }
    }
}

/// The orientation tag in the first directory of `tiff`, the body of an EXIF segment.
fn orientation(tiff: &[u8]) -> Option<u16> {
    let little = match tiff.get(..2)? {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let short = |at: usize| {
        let pair = [*tiff.get(at)?, *tiff.get(at.checked_add(1)?)?];
        Some(if little {
            u16::from_le_bytes(pair)
        } else {
            u16::from_be_bytes(pair)
        })
    };
    let (first, second) = (usize::from(short(4)?), usize::from(short(6)?));
    let directory = if little {
        second << 16 | first
    } else {
        first << 16 | second
    };
    (0..usize::from(short(directory)?))
        .map(|entry| directory + 2 + entry * 12)
        // The count can claim far more entries than there are, in each part of a file.
        .take_while(|&at| at < tiff.len())
        .find(|&at| short(at) == Some(0x0112))
        .and_then(|at| short(at + 8))
        .filter(|value| (1..=8).contains(value))
}

/// The part of libjpeg-turbo's TurboJPEG API that decoding needs. It returns -1 on an error,
/// where libjpeg's own API would jump through Rust frames.
mod turbojpeg {
    use std::ffi::{c_int, c_uchar, c_ulong, c_void};

    // Links the library.
    use mozjpeg_sys as _;

    pub const RGB: c_int = 0;
    /// Gives up on files with over 500 scans, which exist to waste time.
    pub const LIMIT_SCANS: c_int = 32768;

    unsafe extern "C" {
        pub fn tjInitDecompress() -> *mut c_void;
        pub fn tjDecompress2(
            handle: *mut c_void,
            jpeg: *const c_uchar,
            jpeg_size: c_ulong,
            pixels: *mut c_uchar,
            width: c_int,
            pitch: c_int,
            height: c_int,
            format: c_int,
            flags: c_int,
        ) -> c_int;
        pub fn tjDestroy(handle: *mut c_void) -> c_int;
    }
}

fn from_jpeg(bytes: &[u8], size: impl Fn((u32, u32)) -> (usize, usize)) -> Option<Picture> {
    let header = JpegHeader::parse(bytes)?;
    let limit = if header.buffered {
        MAX_BUFFERED_PIXELS
    } else {
        MAX_PIXELS
    };
    if u64::from(header.width) * u64::from(header.height) > limit {
        return None;
    }
    let (shown_width, shown_height) = size(header.shown());
    let (to_width, to_height) = if header.turned() {
        (shown_height, shown_width)
    } else {
        (shown_width, shown_height)
    };
    // The decoder can skip detail and give eighths of the full size, which saves most of the
    // time and memory. Take the smallest that still has a pixel for each one of the copy.
    let (full_width, full_height) = (header.width as usize, header.height as usize);
    let (from_width, from_height) = (1..=8)
        .map(|n| ((full_width * n).div_ceil(8), (full_height * n).div_ceil(8)))
        .find(|&(w, h)| w >= to_width && h >= to_height)?;
    let mut decoded = vec![0; from_width * from_height * 3];
    let (length, columns, rows) = (
        bytes.len().try_into().ok()?,
        from_width.try_into().ok()?,
        from_height.try_into().ok()?,
    );
    // SAFETY: `bytes` and `decoded` outlive the calls, and `decoded` has the size that this
    // width, height and format take when the pitch is 0.
    let answer = unsafe {
        let handle = turbojpeg::tjInitDecompress();
        if handle.is_null() {
            return None;
        }
        let answer = turbojpeg::tjDecompress2(
            handle,
            bytes.as_ptr(),
            length,
            decoded.as_mut_ptr(),
            columns,
            0,
            rows,
            turbojpeg::RGB,
            turbojpeg::LIMIT_SCANS,
        );
        turbojpeg::tjDestroy(handle);
        answer
    };
    if answer != 0 {
        return None;
    }
    if (from_width, from_height) != (to_width, to_height) {
        let mut shrink = Shrink::new((from_width, from_height), (to_width, to_height), 3);
        for row in decoded.chunks_exact(from_width * 3) {
            shrink.row(row);
        }
        decoded = shrink.pixels;
    }
    Some(Picture {
        width: shown_width,
        height: shown_height,
        channels: 3,
        pixels: turn(decoded, (to_width, to_height), header.orientation),
        profile: rgb_profile(&header.profile),
    })
}

/// RGB `pixels` of `width` by `height`, turned and mirrored the way EXIF `orientation` says.
fn turn(pixels: Vec<u8>, (width, height): (usize, usize), orientation: u16) -> Vec<u8> {
    if orientation == 1 {
        return pixels;
    }
    let (right, bottom) = (width - 1, height - 1);
    let (shown_width, shown_height) = if orientation >= 5 {
        (height, width)
    } else {
        (width, height)
    };
    let mut turned = Vec::with_capacity(pixels.len());
    for y in 0..shown_height {
        for x in 0..shown_width {
            let (from_x, from_y) = match orientation {
                2 => (right - x, y),
                3 => (right - x, bottom - y),
                4 => (x, bottom - y),
                5 => (y, x),
                6 => (y, bottom - x),
                7 => (right - y, bottom - x),
                _ => (right - y, x),
            };
            let at = (from_y * width + from_x) * 3;
            turned.extend_from_slice(&pixels[at..at + 3]);
        }
    }
    turned
}

fn from_png(bytes: &[u8], size: impl Fn((u32, u32)) -> (usize, usize)) -> Option<Picture> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().ok()?;
    let info = reader.info();
    let interlaced = info.interlaced;
    let limit = if interlaced {
        MAX_BUFFERED_PIXELS
    } else {
        MAX_PIXELS
    };
    if info.animation_control.is_some() || u64::from(info.width) * u64::from(info.height) > limit {
        return None;
    }
    let from = info.size();
    let profile = rgb_profile(info.icc_profile.as_deref().unwrap_or_default());
    let samples = reader.output_color_type().0.samples();
    let gray = samples <= 2;
    let channels = if samples.is_multiple_of(2) { 4 } else { 3 };
    let to = size(from);
    let mut shrink = Shrink::new((from.0 as usize, from.1 as usize), to, channels);
    let mut colored = Vec::new();
    let mut take = |row: &[u8]| {
        if gray {
            colored.clear();
            for pixel in row.chunks_exact(samples) {
                colored.extend_from_slice(&[pixel[0]; 3]);
                colored.extend_from_slice(&pixel[1..]);
            }
            shrink.row(&colored);
        } else {
            shrink.row(row);
        }
    };
    if interlaced {
        // Its rows are spread over the file, so the whole picture has to be in memory.
        let mut whole = vec![0; reader.output_buffer_size()?];
        reader.next_frame(&mut whole).ok()?;
        whole
            .chunks_exact(from.0 as usize * samples)
            .for_each(&mut take);
    } else {
        while let Some(row) = reader.next_row().ok()? {
            take(row.data());
        }
    }
    Some(Picture {
        width: to.0,
        height: to.1,
        channels,
        pixels: shrink.pixels,
        profile,
    })
}

fn from_webp(bytes: &[u8], size: impl Fn((u32, u32)) -> (usize, usize)) -> Option<Picture> {
    let mut config = webp::WebPDecoderConfig::new().ok()?;
    // SAFETY: it reads at most `bytes.len()` bytes.
    let known = unsafe { webp::WebPGetFeatures(bytes.as_ptr(), bytes.len(), &mut config.input) };
    let input = config.input;
    if known != webp::VP8StatusCode::VP8_STATUS_OK || input.has_animation != 0 {
        return None;
    }
    let from = (input.width.try_into().ok()?, input.height.try_into().ok()?);
    // Only a lossy file without alpha is read a few rows at a time.
    let limit = if input.format == 1 && input.has_alpha == 0 {
        MAX_PIXELS
    } else {
        MAX_BUFFERED_PIXELS
    };
    if u64::from(from.0) * u64::from(from.1) > limit {
        return None;
    }
    let (width, height) = size(from);
    let (channels, colors) = if input.has_alpha == 0 {
        (3, webp::WEBP_CSP_MODE::MODE_RGB)
    } else {
        (4, webp::WEBP_CSP_MODE::MODE_RGBA)
    };
    let mut pixels = vec![0; width * height * channels];
    config.options.use_scaling = 1;
    config.options.scaled_width = width.try_into().ok()?;
    config.options.scaled_height = height.try_into().ok()?;
    config.output.colorspace = colors;
    config.output.is_external_memory = 1;
    config.output.u.RGBA = webp::WebPRGBABuffer {
        rgba: pixels.as_mut_ptr(),
        stride: (width * channels).try_into().ok()?,
        size: pixels.len(),
    };
    // SAFETY: `bytes` and `pixels` outlive the call, and libwebp checks the size of `pixels`
    // against the scaled width and height before it writes.
    let answer = unsafe { webp::WebPDecode(bytes.as_ptr(), bytes.len(), &mut config) };
    if answer != webp::VP8StatusCode::VP8_STATUS_OK {
        return None;
    }
    let profile = webp_chunks(bytes)
        .find(|(name, _)| *name == b"ICCP")
        .map_or(&[][..], |(_, chunk)| &chunk[8..]);
    Some(Picture {
        width,
        height,
        channels,
        pixels,
        profile: rgb_profile(profile),
    })
}

/// The name of each part of a WebP file, and the part with its 8-byte header and padding.
/// Stops at a part that is cut off.
fn webp_chunks(file: &[u8]) -> impl Iterator<Item = (&[u8; 4], &[u8])> {
    let mut rest = file.get(12..).unwrap_or_default();
    std::iter::from_fn(move || {
        let name = rest.first_chunk::<4>()?;
        let length = u32::from_le_bytes(*rest.get(4..)?.first_chunk()?) as usize;
        let (chunk, after) = rest.split_at_checked(8 + length.next_multiple_of(2))?;
        rest = after;
        Some((name, chunk))
    })
}

/// `bytes` without what cameras and editing programs write beside the picture. The picture,
/// its color profile and its rotation stay. Of a damaged file, only what may be the picture does.
fn without_metadata(bytes: &[u8]) -> Vec<u8> {
    match bytes {
        [0xff, 0xd8, ..] => jpeg_without_metadata(bytes),
        [0x89, b'P', b'N', b'G', ..] => png_without_metadata(bytes),
        [b'R', b'I', b'F', b'F', ..] => webp_without_metadata(bytes),
        _ => bytes.to_vec(),
    }
}

/// Where metadata starts inside `part`, which should have none. A part with a damaged length
/// or type can hold the parts after it, and with them the place that a photo was taken.
fn metadata_inside(part: &[u8]) -> Option<usize> {
    const STARTS: [&[u8]; 11] = [
        // EXIF, in either byte order.
        b"Exif\0\0",
        b"MM\0\x2a\0\0\0\x08",
        b"II\x2a\0\x08\0\0\0",
        // XMP: its headers in a JPEG and a PNG, and the text itself.
        b"http://ns.adobe.com/",
        b"XML:com.adobe.xmp",
        b"<?xpacket",
        b"<x:xmpmeta",
        b"<rdf:RDF",
        b"Photoshop 3.0",
        b"Raw profile type ",
        b"c2pa.assertions",
    ];
    // Most bytes cannot start any of them, so the search skips those quickly.
    let mut first = [false; 256];
    for start in STARTS {
        first[usize::from(start[0])] = true;
    }
    (0..part.len()).find(|&at| {
        first[usize::from(part[at])] && STARTS.iter().any(|start| part[at..].starts_with(start))
    })
}

fn jpeg_without_metadata(bytes: &[u8]) -> Vec<u8> {
    let mut kept = bytes[..2].to_vec();
    let orientation = JpegHeader::parse(bytes).map_or(1, |header| header.orientation);
    if orientation != 1 {
        // An EXIF segment with the orientation as its only tag.
        kept.extend(b"\xff\xe1\0\x22Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01");
        kept.extend(orientation.to_be_bytes());
        kept.extend([0; 6]);
    }
    let mut at = 2;
    while let Some((marker, part)) = next_jpeg_part(bytes, &mut at) {
        let keep = match marker {
            // Phones put more pictures after the end, with metadata of their own.
            0xd9 => break,
            // The picture, and how to decode it.
            0xc0..=0xdf => true,
            // Says that this is a JPEG. A longer one also has a small picture.
            0xe0 => part.len() == 18,
            0xe2 => part[4..].starts_with(b"ICC_PROFILE\0"),
            // Says how the colors are stored.
            0xee => true,
            _ => false,
        };
        let start = at - part.len();
        if marker == 0xda {
            // The picture itself goes on to the next marker. In it, 0xff comes before 0 or a
            // restart marker, and before a number that no marker has where it is damaged.
            let length = bytes[at..]
                .windows(2)
                .position(|pair| pair[0] == 0xff && !matches!(pair[1], 0..=0xbf | 0xd0..=0xd7))
                .unwrap_or(bytes.len() - at);
            at += length;
        }
        let part = &bytes[start..at];
        match metadata_inside(part) {
            None if keep => kept.extend(part),
            // The picture up to there can still be shown.
            Some(end) if marker == 0xda => kept.extend(&part[..end]),
            _ => {}
        }
    }
    kept.extend([0xff, 0xd9]);
    kept
}

/// What to keep of `damaged`, the last part of a file, which is cut off or claims to be: the
/// picture, up to where the metadata after it starts.
fn cut_off<'a>(damaged: &'a [u8], metadata: &[&[u8; 4]]) -> &'a [u8] {
    let end = damaged
        .windows(4)
        .position(|name| metadata.iter().any(|metadata| *metadata == name));
    &damaged[..end.unwrap_or(damaged.len())]
}

fn png_without_metadata(bytes: &[u8]) -> Vec<u8> {
    let is_picture = |name: &[u8]| {
        matches!(
            name,
            b"IHDR" | b"PLTE" | b"IDAT" | b"IEND" | b"tRNS" | b"acTL" | b"fcTL" | b"fdAT"
            // How to show it: colors, brightness, background and pixel shape.
            | b"iCCP" | b"sRGB" | b"cICP" | b"gAMA" | b"cHRM" | b"sBIT" | b"mDCV" | b"cLLI"
            | b"bKGD" | b"pHYs"
        )
    };
    let (signature, mut rest) = bytes.split_at(8.min(bytes.len()));
    let mut kept = signature.to_vec();
    while let Some(length) = rest.first_chunk() {
        let length = u32::from_be_bytes(*length) as usize;
        let Some((chunk, after)) = rest.split_at_checked(length + 12) else {
            break;
        };
        let name = &chunk[4..8];
        if is_picture(name) {
            kept.extend(&chunk[..metadata_inside(chunk).unwrap_or(chunk.len())]);
        }
        if name == b"IEND" {
            return kept;
        }
        rest = after;
    }
    if rest.get(4..8).is_some_and(is_picture) {
        let metadata = [b"eXIf", b"tEXt", b"zTXt", b"iTXt", b"tIME", b"caBX"];
        kept.extend(cut_off(rest, &metadata));
    }
    kept
}

fn webp_without_metadata(bytes: &[u8]) -> Vec<u8> {
    const EXIF_AND_XMP: u8 = 0x08 | 0x04;
    let is_picture = |name: &[u8]| {
        matches!(
            name,
            b"VP8X" | b"VP8 " | b"VP8L" | b"ALPH" | b"ANIM" | b"ANMF" | b"ICCP"
        )
    };
    let whole: usize = webp_chunks(bytes).map(|(_, chunk)| chunk.len()).sum();
    let damaged = bytes.get(12 + whole..).unwrap_or_default();
    let picture = match damaged.get(..4) {
        Some(name) if is_picture(name) => cut_off(damaged, &[b"EXIF", b"XMP ", b"C2PA"]),
        _ => &[],
    };
    if picture.len() == damaged.len()
        && webp_chunks(bytes)
            .all(|(name, chunk)| is_picture(name) && metadata_inside(chunk).is_none())
    {
        return bytes.to_vec();
    }
    let mut body = b"WEBP".to_vec();
    for (name, chunk) in webp_chunks(bytes).filter(|(name, _)| is_picture(*name)) {
        let start = body.len();
        body.extend(chunk);
        if let Some(end) = metadata_inside(chunk) {
            // Without the header of that metadata, and with a length that fits again.
            let end = (end.max(16) - 8) / 2 * 2;
            body.truncate(start + end);
            body[start + 4..start + 8].copy_from_slice(&(end as u32 - 8).to_le_bytes());
        }
        if name == b"VP8X"
            && let Some(flags) = body.get_mut(start + 8)
        {
            *flags &= !EXIF_AND_XMP;
        }
    }
    body.extend(picture);
    let mut kept = b"RIFF".to_vec();
    kept.extend((body.len() as u32).to_le_bytes());
    kept.extend(body);
    kept
}

/// Averages the pixels that each pixel of a smaller picture covers. It takes one row at a
/// time, so the full picture never has to be in memory.
struct Shrink {
    from_height: usize,
    height: usize,
    channels: usize,
    /// For each column: the first pixel it covers, and how much of that and the next ones.
    columns: Vec<(usize, Vec<f32>)>,
    /// Rows taken so far.
    taken: usize,
    line: Vec<f32>,
    sum: Vec<f32>,
    pixels: Vec<u8>,
}

/// How much of pixel `index` lies between `start` and `end`, as a part of that span.
fn cover(index: usize, start: f64, end: f64) -> f32 {
    let index = index as f64;
    ((end.min(index + 1.0) - start.max(index)).max(0.0) / (end - start)) as f32
}

impl Shrink {
    fn new(from: (usize, usize), (width, height): (usize, usize), channels: usize) -> Self {
        let scale = from.0 as f64 / width as f64;
        let columns = (0..width)
            .map(|x| {
                let (start, end) = (x as f64 * scale, (x + 1) as f64 * scale);
                let pixels = start as usize..(end.ceil() as usize).min(from.0);
                (pixels.start, pixels.map(|i| cover(i, start, end)).collect())
            })
            .collect();
        Self {
            from_height: from.1,
            height,
            channels,
            columns,
            taken: 0,
            line: vec![0.0; width * channels],
            sum: vec![0.0; width * channels],
            pixels: Vec::with_capacity(width * height * channels),
        }
    }

    fn row(&mut self, row: &[u8]) {
        let channels = self.channels;
        for ((first, parts), out) in self
            .columns
            .iter()
            .zip(self.line.chunks_exact_mut(channels))
        {
            out.fill(0.0);
            for (pixel, part) in row[first * channels..].chunks_exact(channels).zip(parts) {
                // A clear pixel has a color too, which must not show at the edges.
                let weight = match pixel.get(3) {
                    Some(&alpha) => {
                        out[3] += part * f32::from(alpha);
                        part * f32::from(alpha) / 255.0
                    }
                    None => *part,
                };
                for (sum, value) in out[..3].iter_mut().zip(pixel) {
                    *sum += weight * f32::from(*value);
                }
            }
        }
        let scale = self.from_height as f64 / self.height as f64;
        let row = self.taken;
        self.taken += 1;
        loop {
            let y = self.pixels.len() / self.sum.len();
            if y == self.height {
                return;
            }
            let (start, end) = (y as f64 * scale, (y + 1) as f64 * scale);
            let part = cover(row, start, end);
            for (sum, value) in self.sum.iter_mut().zip(&self.line) {
                *sum += part * value;
            }
            // Rounding must not leave the last row waiting for more.
            if end > self.taken as f64 && self.taken < self.from_height {
                return;
            }
            for pixel in self.sum.chunks_exact(channels) {
                let alpha = pixel.get(3).map_or(255.0, |alpha| alpha.max(f32::EPSILON));
                let color = pixel[..3]
                    .iter()
                    .map(|sum| (sum * 255.0 / alpha + 0.5) as u8);
                self.pixels.extend(color);
                self.pixels
                    .extend(pixel.get(3).map(|alpha| (alpha + 0.5) as u8));
            }
            self.sum.fill(0.0);
        }
    }
}

/// `picture` as a WebP file of that quality, or without a quality as an exact one.
fn encode(picture: &Picture, quality: Option<f32>) -> Option<Vec<u8>> {
    let (width, height) = (
        picture.width.try_into().ok()?,
        picture.height.try_into().ok()?,
    );
    let stride = (picture.width * picture.channels).try_into().ok()?;
    let mut written = std::ptr::null_mut();
    let pixels = picture.pixels.as_ptr();
    assert_eq!(
        picture.pixels.len(),
        picture.width * picture.height * picture.channels
    );
    // SAFETY: `pixels` holds `height` rows of `stride` bytes, checked above. libwebp gives
    // `size` bytes at `written`, which are copied before they are freed. It returns 0 when it
    // fails, as for more than 16,383 pixels in one direction.
    unsafe {
        let out = &mut written;
        let size = match (picture.channels, quality) {
            (4, Some(q)) => webp::WebPEncodeRGBA(pixels, width, height, stride, q, out),
            (4, None) => webp::WebPEncodeLosslessRGBA(pixels, width, height, stride, out),
            (_, Some(q)) => webp::WebPEncodeRGB(pixels, width, height, stride, q, out),
            (_, None) => webp::WebPEncodeLosslessRGB(pixels, width, height, stride, out),
        };
        let copy = (size > 0).then(|| std::slice::from_raw_parts(written, size).to_vec());
        webp::WebPFree(written.cast());
        copy
    }
}

/// `file`, as libwebp wrote it, with the profile of `picture`. Without it, photos from phones
/// and cameras with wide colors look pale.
fn with_profile(file: Vec<u8>, picture: &Picture) -> Option<Vec<u8>> {
    const ICC: u8 = 0x20;
    const ALPHA: u8 = 0x10;
    if picture.profile.is_empty() {
        return Some(file);
    }
    // libwebp starts a file with alpha with a header of its own, 18 bytes long.
    let images = match file.get(12..16)? {
        b"VP8X" => file.get(30..)?,
        _ => file.get(12..)?,
    };
    let mut body = b"WEBPVP8X\x0a\0\0\0".to_vec();
    body.extend([ICC | if picture.channels == 4 { ALPHA } else { 0 }, 0, 0, 0]);
    for side in [picture.width, picture.height] {
        body.extend(&(u32::try_from(side).ok()? - 1).to_le_bytes()[..3]);
    }
    body.extend(b"ICCP");
    body.extend(u32::try_from(picture.profile.len()).ok()?.to_le_bytes());
    body.extend(&picture.profile);
    if !picture.profile.len().is_multiple_of(2) {
        body.push(0);
    }
    body.extend(images);
    let mut whole = b"RIFF".to_vec();
    whole.extend(u32::try_from(body.len()).ok()?.to_le_bytes());
    whole.extend(body);
    Some(whole)
}
