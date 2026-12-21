//! Only the selected cabinet is requested. Native packages map read-only
//! assets from the executable. Browser hosts use fixed local routes.
use super::*;

// Match the 3D silver imprint on the dark 2D receiver and TV trim, without
// depending on the platform font or loading the entire furnishings kit.
pub(super) fn badge(width: f32) -> impl IntoElement {
    static BADGE: std::sync::OnceLock<Arc<gpui::Image>> = std::sync::OnceLock::new();
    let image = BADGE.get_or_init(|| {
        Arc::new(gpui::Image::from_bytes(
            gpui::ImageFormat::Webp,
            include_bytes!("../assets/cabinets/bluefin-badge.webp").to_vec(),
        ))
    });
    img(image.clone())
        .w(px(width))
        .h(px(width * 96. / 360.))
        .object_fit(ObjectFit::Contain)
}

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

#[path = "space/pack.rs"]
mod pack;
pub(super) use pack::room_pack;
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
        (weave, (384, 384)),
    ] {
        assert_eq!(
            image::ImageReader::with_format(std::io::Cursor::new(bytes), image::ImageFormat::WebP)
                .into_dimensions()
                .unwrap(),
            size
        );
    }
    let encoded = forms.strip_prefix(b"ZFR1").unwrap();
    assert_eq!(
        miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(encoded, 77_037)
            .unwrap()
            .len(),
        77_037
    );
    let ink = image::load_from_memory_with_format(atlas, image::ImageFormat::WebP)
        .unwrap()
        .into_rgba8();
    for (left, text) in [(12, [162, 172, 176, 255]), (780, [7, 24, 40, 255])] {
        let contains = |rgba: [u8; 4]| {
            (144..240).any(|y| (left..left + 360).any(|x| ink.get_pixel(x, y).0 == rgba))
        };
        assert!(contains(text));
        assert!(contains([128, 136, 165, 255]));
        assert_eq!(ink.get_pixel(left, 144).0[3], 0);
    }
    for (room, samples) in lights.into_iter().enumerate() {
        let light =
            miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(samples, 65536 * 6 + 640)
                .unwrap();
        let count = (light.len() - 640) / 6;
        if room == 1 {
            assert!(light[..count].iter().any(|&gain| gain > 0));
            assert!(light[count..2 * count].iter().any(|&gain| gain > 0));
            assert!(light[2 * count..4 * count].iter().all(|&gain| gain == 0));
        } else {
            assert!((0..count).any(|i| light[i] > 0 && light[2 * count + i] > 0));
        }
    }
    assert!(room_pack(&b[..b.len() - 1]).is_none());
    assert!(room_pack(&b[..screen.len()]).is_none());
    assert!(room_pack(b"BFK9\xff\xff\xff\xff").is_none());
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
fn den_textiles_fit_the_loader_and_keep_separate_relief_maps() {
    let atlas = include_bytes!("../assets/cabinets/textiles.webp");
    assert!(atlas.len() <= 512 * 1024);
    let rgba = image::load_from_memory_with_format(atlas, image::ImageFormat::WebP)
        .unwrap()
        .into_rgba8();
    assert_eq!(rgba.dimensions(), (1024, 1024));
    for (x, y) in [(512, 0), (0, 512)] {
        let mut range = [false; 256];
        for j in y..y + 512 {
            for i in x..x + 512 {
                range[rgba.get_pixel(i, j).0[3] as usize] = true;
            }
        }
        assert!(range.into_iter().filter(|v| *v).count() >= 10);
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
    assert_eq!(reader.into_dimensions().unwrap(), (1952, 2048));
    let image = image::load_from_memory_with_format(data, image::ImageFormat::WebP)
        .unwrap()
        .into_rgba8();
    for (x, height) in [(0, 306), (976, 512)] {
        let mut unique = std::collections::HashSet::new();
        for layer in 0..4 {
            let light =
                image::imageops::crop_imm(&image, x, height * layer, 976, height).to_image();
            assert!(light.pixels().filter(|p| p[0] > 48).count() > 1000);
            if layer == 0 {
                assert!(light.pixels().filter(|p| (1..255).contains(&p[3])).count() > 50000);
                assert!(light.pixels().any(|p| p[3] == 0));
            } else {
                assert!(light.pixels().all(|p| p[3] == 255));
            }
            assert!(unique.insert(light.into_raw()));
        }
    }
}

#[cfg(all(test, not(target_family = "wasm")))]
#[path = "space/scene_tests.rs"]
mod scene_tests;
