//! Only the selected cabinet is requested. Native packages map read-only
//! assets from the executable. Browser hosts use fixed local routes.
use super::*;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Cabinet {
    Walnut,
    Amplifier,
    Heritage,
    Den,
    Parlor,
    Loft,
    Cinema,
    Nocturne,
    Auditorium,
}
#[derive(Default)]
pub(crate) struct Cabinets {
    images: [Option<Arc<gpui::Image>>; 9],
    #[cfg(target_family = "wasm")]
    requested: [bool; 9],
}

impl Cabinets {
    pub fn image(&self, cabinet: Cabinet) -> Option<Arc<gpui::Image>> {
        self.images[cabinet as usize].clone()
    }
    pub fn load(&mut self, cabinet: Cabinet, _cx: &mut Context<Bluefin>) {
        let i = cabinet as usize;
        if self.images[i].is_some() {
            return;
        }
        #[cfg(not(target_family = "wasm"))]
        {
            let bytes: &[u8] = match cabinet {
                Cabinet::Auditorium => {
                    let Some((screen, ..)) =
                        room_pack(include_bytes!("../assets/cabinets/furnishings.bin"))
                    else {
                        return;
                    };
                    screen
                }
                Cabinet::Walnut => include_bytes!("../assets/cabinets/walnut.webp"),
                Cabinet::Amplifier => include_bytes!("../assets/cabinets/amplifier.webp"),
                Cabinet::Den => include_bytes!("../assets/cabinets/den.webp"),
                Cabinet::Parlor => include_bytes!("../assets/cabinets/parlor.webp"),
                Cabinet::Loft => include_bytes!("../assets/cabinets/loft.webp"),
                Cabinet::Cinema => include_bytes!("../assets/cabinets/cinema.webp"),
                Cabinet::Nocturne => include_bytes!("../assets/cabinets/nocturne.webp"),
                Cabinet::Heritage => include_bytes!("../assets/cabinets/heritage.webp"),
            };
            self.images[i] = Some(Arc::new(gpui::Image::from_bytes(
                gpui::ImageFormat::Webp,
                bytes.to_vec(),
            )));
        }
        #[cfg(target_family = "wasm")]
        if !std::mem::replace(&mut self.requested[i], true) {
            _cx.spawn(async move |owner, cx| {
                if let Some(bytes) = read(cabinet).await {
                    let image = Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Webp, bytes));
                    let _ = owner.update(cx, |this, cx| {
                        this.cabinets.images[i] = Some(image);
                        cx.notify();
                    });
                }
            })
            .detach();
        }
    }
    #[cfg(target_family = "wasm")]
    pub fn allow_retry(&mut self) {
        self.requested = [false; 9];
    }
}

#[cfg(target_family = "wasm")]
async fn read(cabinet: Cabinet) -> Option<Vec<u8>> {
    let file = match cabinet {
        Cabinet::Auditorium => {
            let pack = resource("furnishings.bin").await?;
            return Some(room_pack(&pack)?.0.to_vec());
        }
        Cabinet::Walnut => "walnut.webp",
        Cabinet::Amplifier => "amplifier.webp",
        Cabinet::Heritage => "heritage.webp",
        Cabinet::Nocturne => "nocturne.webp",
        Cabinet::Den => "den.webp",
        Cabinet::Parlor => "parlor.webp",
        Cabinet::Loft => "loft.webp",
        Cabinet::Cinema => "cinema.webp",
    };
    let data = resource(file).await?;
    (data.starts_with(b"RIFF") && &data[8..12] == b"WEBP").then_some(data)
}

#[cfg(target_family = "wasm")]
pub(super) async fn model() -> Option<Vec<u8>> {
    resource("heritage.bin").await
}

#[cfg(target_family = "wasm")]
pub(super) async fn resource(file: &str) -> Option<Vec<u8>> {
    use wasm_bindgen_futures::JsFuture;
    #[cfg(feature = "static-site")]
    let buffer = {
        use wasm_bindgen::prelude::*;
        #[wasm_bindgen]
        extern "C" {
            #[wasm_bindgen(js_name = bluefinRoomAsset)]
            fn asset(name: &str) -> js_sys::Promise;
        }
        JsFuture::from(asset(file)).await.ok()?
    };
    #[cfg(not(feature = "static-site"))]
    let buffer = {
        use wasm_bindgen::JsCast;
        let window = web_sys::window()?;
        let path = format!("./{file}");
        let init = web_sys::RequestInit::new();
        init.set_credentials(web_sys::RequestCredentials::Omit);
        init.set_redirect(web_sys::RequestRedirect::Error);
        init.set_mode(web_sys::RequestMode::SameOrigin);
        let response = JsFuture::from(window.fetch_with_str_and_init(&path, &init))
            .await
            .ok()?
            .dyn_into::<web_sys::Response>()
            .ok()?;
        if !response.ok() {
            return None;
        }
        JsFuture::from(response.array_buffer().ok()?).await.ok()?
    };
    let bytes = js_sys::Uint8Array::new(&buffer);
    let maximum = if file == "furnishings.bin" {
        1048576
    } else {
        524288
    };
    if !(12..=maximum).contains(&bytes.length()) {
        return None;
    }
    let data = bytes.to_vec();
    Some(data)
}

// All optional room imagery travels together on the existing lazy route.
// Material textures and the Blender library precede the light transfer for six interiors.
type RoomPack<'a> = (
    &'a [u8],
    &'a [u8],
    &'a [u8],
    &'a [u8],
    &'a [u8],
    &'a [u8],
    &'a [u8],
    [&'a [u8]; 6],
);
pub(super) fn room_pack(bytes: &[u8]) -> Option<RoomPack<'_>> {
    let mut rest = bytes.strip_prefix(b"BFK8")?;
    let mut webp = || {
        let n = u32::from_le_bytes(rest.get(..4)?.try_into().ok()?) as usize;
        let (part, tail) = rest.get(4..)?.split_at_checked(n)?;
        rest = tail;
        (part.starts_with(b"RIFF") && part.get(8..12)? == b"WEBP").then_some(part)
    };
    let (screen, atlas, wood, hardware) = (webp()?, webp()?, webp()?, webp()?);
    let irradiance = webp()?;
    let weave = webp()?;
    let n = u32::from_le_bytes(rest.get(..4)?.try_into().ok()?) as usize;
    let (forms, mut rest) = rest.get(4..)?.split_at_checked(n)?;
    let mut lights = [&[][..]; 6];
    for samples in &mut lights {
        let count = u32::from_le_bytes(rest.get(..4)?.try_into().ok()?) as usize;
        if !(1..=270_336).contains(&count) {
            return None;
        }
        let (values, tail) = rest.get(4..)?.split_at_checked(count)?;
        *samples = values;
        rest = tail;
    }
    rest.is_empty().then_some((
        screen, atlas, wood, hardware, irradiance, weave, forms, lights,
    ))
}
#[test]
fn furnished_rooms_fit_the_lazy_route() {
    let b = include_bytes!("../assets/cabinets/furnishings.bin");
    assert!(b.len() <= 1_048_576);
    let (screen, atlas, wood, hardware, irradiance, weave, forms, lights) = room_pack(b).unwrap();
    for (bytes, size) in [
        (screen, (1536, 3456)),
        (wood, (512, 1536)),
        (hardware, (1152, 1536)),
        (irradiance, (1536, 1344)),
        (atlas, (1152, 384)),
        (weave, (384, 768)),
    ] {
        assert_eq!(
            image::ImageReader::with_format(std::io::Cursor::new(bytes), image::ImageFormat::WebP)
                .into_dimensions()
                .unwrap(),
            size
        );
    }
    assert_eq!(forms.len(), 77_037);
    assert!(atlas.starts_with(b"RIFF"));
    for samples in lights {
        let light =
            miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(samples, 65536 * 6 + 448)
                .unwrap();
        let count = (light.len() - 448) / 6;
        assert!((0..count).any(|i| light[i] > 0 && light[2 * count + i] > 0));
    }
    assert!(room_pack(&b[..b.len() - 1]).is_none());
    assert!(room_pack(&b[..screen.len()]).is_none());
    assert!(room_pack(b"BFK8\xff\xff\xff\xff").is_none());
}

#[test]
fn reference_textures_fit_the_host_limits() {
    for bytes in [
        &include_bytes!("../assets/cabinets/den-360.webp")[..],
        &include_bytes!("../assets/cabinets/parlor-360.webp")[..],
        &include_bytes!("../assets/cabinets/loft-360.webp")[..],
        &include_bytes!("../assets/cabinets/cinema-360.webp")[..],
        &include_bytes!("../assets/cabinets/oled-360.webp")[..],
    ] {
        assert!(bytes.len() <= 512 * 1024);
        let (w, h) =
            image::ImageReader::with_format(std::io::Cursor::new(bytes), image::ImageFormat::WebP)
                .into_dimensions()
                .unwrap();
        assert_eq!(w, 2 * h);
        assert!(w <= 2048);
    }
}

#[test]
fn waterfront_contains_the_filtered_material_pyramid() {
    let atlas = include_bytes!("../assets/cabinets/waterfront.webp");
    assert!(atlas.len() <= 256 * 1024);
    // One 1024×512 base level and two smaller levels to its right.
    let pixels = image::load_from_memory_with_format(atlas, image::ImageFormat::WebP).unwrap();
    assert_eq!((pixels.width(), pixels.height()), (1536, 512));
    let pixels = pixels.to_rgb8();
    for (left, top, width) in [(0, 0, 1024), (1024, 0, 512), (1024, 256, 256)] {
        for row in 0..4 {
            let y = top + row * width / 8;
            let layer = image::imageops::crop_imm(&pixels, left, y, width, width / 8).to_image();
            assert!(layer.pixels().any(|p| p.0.iter().any(|&c| c > 64)));
        }
    }
}

#[test]
fn theater_materials_fit_the_optional_image_route() {
    let atlas = include_bytes!("../assets/cabinets/auditorium-360.webp");
    assert!(atlas.len() <= 512 * 1024);
    let (w, h) =
        image::ImageReader::with_format(std::io::Cursor::new(atlas), image::ImageFormat::WebP)
            .into_dimensions()
            .unwrap();
    assert_eq!(w, h);
    assert!(w <= 2048);
}

#[test]
fn tabletop_detail_fits_the_optional_image_route() {
    let data = include_bytes!("../assets/cabinets/still-life.webp");
    assert!(data.len() <= 512 * 1024);
    let reader =
        image::ImageReader::with_format(std::io::Cursor::new(data), image::ImageFormat::WebP);
    assert_eq!(reader.into_dimensions().unwrap(), (2048, 1920));
    let image = image::load_from_memory_with_format(data, image::ImageFormat::WebP)
        .unwrap()
        .into_rgba8();
    let layers: Vec<_> = image.as_raw().chunks_exact(2048 * 640 * 4).collect();
    let mut seen = std::collections::HashSet::new();
    for k in 0..8 {
        let light =
            image::imageops::crop_imm(&image, 1408 + (k % 2) * 320, (k / 2) * 480, 320, 480)
                .to_image();
        assert!(light.pixels().any(|v| v[0] > 128));
        assert!(seen.insert(light.into_raw()));
    }
    let samples = |layer: &[u8]| layer.chunks_exact(4).filter(|v| v[0] > 64).count();
    for plane in &layers {
        assert!(samples(plane) > 1000);
    }
    assert_ne!(layers[0], layers[1]);
    assert!(samples(layers[2]) < samples(layers[0]));
    // The material mask stores reciprocal depth on the first layer only.
    assert!(layers[0].chunks_exact(4).any(|v| (1..255).contains(&v[3])));
    assert!(layers[1].chunks_exact(4).all(|v| v[3] == 255));
}

#[cfg(all(test, not(target_family = "wasm")))]
#[path = "space/scene_tests.rs"]
mod scene_tests;
