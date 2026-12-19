use super::g;
pub(crate) fn texture(
    d: &g::Device,
    size: g::Extent3d,
    format: g::TextureFormat,
    usage: g::TextureUsages,
) -> g::Texture {
    d.create_texture(&g::TextureDescriptor {
        label: Some("Television"),
        size,
        format,
        usage,
        mip_level_count: 1,
        sample_count: 1,
        dimension: g::TextureDimension::D2,
        view_formats: &[],
    })
}
pub(crate) fn depth(d: &g::Device, t: &g::Texture) -> g::TextureView {
    texture(
        d,
        t.size(),
        g::TextureFormat::Depth24Plus,
        g::TextureUsages::RENDER_ATTACHMENT,
    )
    .create_view(&Default::default())
}
