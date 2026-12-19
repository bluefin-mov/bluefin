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
pub(crate) fn room_pack(bytes: &[u8]) -> Option<RoomPack<'_>> {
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
