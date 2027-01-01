import SwiftUI

/// Semantic colors shared by the native library and playback views.
enum BluefinStyle {
    static let navy: UInt32 = 0x071828
    static let silver: UInt32 = 0xA2ACB0
    // Median sRGB of the four reference wordmarks, excluding anti-aliased edges.
    static let periwinkle: UInt32 = 0x8088A5

    static let deepNavy = Color(uiColor: uiColor(navy))
    static let moonSilver = Color(uiColor: uiColor(silver))
    static let background = adaptive(light: silver, dark: navy)
    // A tvOS list draws focus behind the row. Opaque row fills would hide it.
    #if os(tvOS)
    static let listSurface = Color.clear
    #else
    static let listSurface = background
    #endif
    static let secondaryBackground = background
    static let hover = background
    static let text = adaptive(light: navy, dark: silver)
    static let secondaryText = text.opacity(0.75)
    static let brand = Color(uiColor: uiColor(periwinkle))
    static let accent = brand
    static let controlBorder = text.opacity(0.38)
    static let decorativeLine = brand.opacity(0.40)
    static let primaryFill = accent
    static let onPrimary = deepNavy
    static let artworkRadius: CGFloat = 12
    static let contentWidth: CGFloat = 1200

    static func uiColor(_ hex: UInt32) -> UIColor {
        UIColor(red: CGFloat((hex >> 16) & 255) / 255,
                green: CGFloat((hex >> 8) & 255) / 255,
                blue: CGFloat(hex & 255) / 255, alpha: 1)
    }

    private static func adaptiveUIColor(light: UInt32, dark: UInt32) -> UIColor {
        UIColor { traits in
            uiColor(traits.userInterfaceStyle == .dark ? dark : light)
        }
    }

    private static func adaptive(light: UInt32, dark: UInt32) -> Color {
        Color(uiColor: adaptiveUIColor(light: light, dark: dark))
    }

    @MainActor static func configureChrome() {
        let foreground = adaptiveUIColor(light: navy, dark: silver)
        UIView.appearance(whenContainedInInstancesOf: [UIAlertController.self]).tintColor = foreground
        #if os(tvOS)
        let label = uiColor(navy)
        let segmented = UISegmentedControl.appearance()
        segmented.selectedSegmentTintColor = uiColor(periwinkle)
        segmented.setTitleTextAttributes([.foregroundColor: foreground], for: .normal)
        segmented.setTitleTextAttributes([.foregroundColor: label], for: .selected)
        #endif
        #if os(iOS)
        let background = adaptiveUIColor(light: silver, dark: navy)
        let accent = uiColor(periwinkle)
        UITableView.appearance().backgroundColor = background
        UITableViewCell.appearance().backgroundColor = background
        UICollectionView.appearance().backgroundColor = background
        UISwitch.appearance().thumbTintColor = foreground
        UISwitch.appearance().onTintColor = accent
        UITabBar.appearance().unselectedItemTintColor = foreground
        UISlider.appearance().thumbTintColor = accent
        UISlider.appearance().minimumTrackTintColor = accent
        UISlider.appearance().maximumTrackTintColor = foreground.withAlphaComponent(0.22)
        UINavigationBar.appearance().titleTextAttributes = [.foregroundColor: foreground]
        UINavigationBar.appearance().largeTitleTextAttributes = [.foregroundColor: foreground]
        #endif
    }

}

/// The three static materials are generated once for all Bluefin renderers.
/// Keep image pixels aligned with backing pixels even on 2x/3x displays.
enum BluefinGrain {
    static let navy = UIImage(named: "bluefin_navy") ?? UIImage()
    static let silver = UIImage(named: "bluefin_silver") ?? UIImage()
    static let accent = UIImage(named: "bluefin_periwinkle") ?? UIImage()

    // Compensate only for the calibrated tint of the native glass interior.
    // Never filter, repeat at point scale, or re-synthesize the grain.
    #if os(iOS)
    static let lightLens = lifted(1)
    static let darkLens = lifted(1, green: 0)
    #else
    static let lightLens = lifted(2)
    static let darkLens = accent
    #endif

    private static func lifted(_ lift: UInt8, green: UInt8? = nil) -> UIImage {
        guard let image = accent.cgImage,
              let context = CGContext(data: nil, width: image.width, height: image.height,
                  bitsPerComponent: 8, bytesPerRow: image.width * 4,
                  space: CGColorSpace(name: CGColorSpace.sRGB)!,
                  bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue | CGBitmapInfo.byteOrder32Big.rawValue),
              let data = context.data else { return accent }
        context.draw(image, in: CGRect(x: 0, y: 0, width: image.width, height: image.height))
        let pixels = data.assumingMemoryBound(to: UInt8.self)
        for i in stride(from: 0, to: context.bytesPerRow * image.height, by: 4) {
            pixels[i] += lift
            pixels[i + 1] += green ?? lift
            pixels[i + 2] += lift
        }
        return context.makeImage().map { UIImage(cgImage: $0) } ?? accent
    }

    static func paint(_ image: UIImage, scale: CGFloat) -> ImagePaint {
        ImagePaint(image: Image(uiImage: image).interpolation(.none),
                   scale: image.scale / max(scale, 1))
    }
}

struct BluefinMaterial: View {
    let tile: UIImage
    @Environment(\.displayScale) private var scale

    var body: some View {
        Rectangle().fill(BluefinGrain.paint(tile, scale: scale))
            .accessibilityHidden(true).allowsHitTesting(false)
    }
}

struct BluefinBackground: View {
    @Environment(\.colorScheme) private var scheme
    @Environment(\.colorSchemeContrast) private var contrast
    var body: some View {
        BluefinStyle.background.overlay {
            if contrast == .standard {
                BluefinMaterial(tile: scheme == .dark ? BluefinGrain.navy : BluefinGrain.silver)
            }
        }.ignoresSafeArea()
    }
}

struct BluefinForm<Content: View>: View {
    @ViewBuilder let content: () -> Content

    var body: some View {
        Form {
            Group(content: content)
                .listRowBackground(BluefinStyle.listSurface)
        }
        .bluefinScreenSurface()
    }
}

enum BluefinNavigationLayout {
    static func usesSidebar(width: CGFloat, height: CGFloat, television: Bool = false) -> Bool {
        television || (height > 0 && width > height)
    }
}

extension View {
    @ViewBuilder func bluefinScreenSurface() -> some View {
        #if os(tvOS)
        background(BluefinBackground())
        #else
        if #available(iOS 16.0, macCatalyst 16.0, *) {
            scrollContentBackground(.hidden).background(BluefinBackground())
        } else {
            background(BluefinBackground())
        }
        #endif
    }
}

/// The system material owns Clear/Tinted, contrast, transparency, and motion preferences.
struct BluefinGlassSurface: ViewModifier {
    var enabled = true
    var cornerRadius: CGFloat = 24
    var sidebar = false
    var overArtwork = false
    @Environment(\.accessibilityReduceTransparency) private var reduceTransparency
    @Environment(\.colorSchemeContrast) private var contrast

    @ViewBuilder func body(content: Content) -> some View {
        let shape = RoundedRectangle(cornerRadius: cornerRadius, style: .continuous)
        if !enabled { content }
        else {
            #if !os(visionOS)
            if #available(iOS 26.0, tvOS 26.0, macOS 26.0, watchOS 26.0, *) {
                // Native glass adapts to all supported system settings. Reduce Motion
                // must not be interpreted as a request to turn transparency off.
                if overArtwork {
                    // Keep glyphs above a locally tinted lens even over bright artwork.
                    content.foregroundStyle(.white)
                        .shadow(color: .black.opacity(0.7), radius: 1.5, y: 1)
                        .glassEffect(.regular.tint(BluefinStyle.deepNavy.opacity(contrast == .increased ? 0.85 : 0.56)), in: shape)
                } else if sidebar {
                    content.glassEffect(.regular.tint(BluefinStyle.background.opacity(0.38)), in: shape)
                } else {
                    content.glassEffect(.regular, in: shape)
                }
            } else {
                fallback(content, shape: shape)
            }
            #else
            fallback(content, shape: shape)
            #endif
        }
    }

    @ViewBuilder private func fallback(_ content: Content, shape: RoundedRectangle) -> some View {
        if overArtwork {
            content.foregroundStyle(.white)
                .background(BluefinStyle.deepNavy.opacity(reduceTransparency || contrast == .increased ? 1 : 0.64), in: shape)
                .background(.ultraThinMaterial, in: shape)
        } else if reduceTransparency {
            content.background(BluefinStyle.secondaryBackground, in: shape)
                .overlay(shape.strokeBorder(BluefinStyle.controlBorder,
                                            lineWidth: contrast == .increased ? 2 : 0.5))
        } else {
            content.background(.ultraThinMaterial, in: shape)
                .overlay(shape.strokeBorder(contrast == .increased ? BluefinStyle.controlBorder : .clear,
                                            lineWidth: 2))
        }
    }
}

/// Playback can sit on a white video frame even when the app is in dark mode.
/// Tint only the backdrop so labels, artwork and icons stay independent of it.
enum PlayerPalette {
    static let slate = Color(uiColor: BluefinStyle.uiColor(0x111825))
    static let focus = BluefinStyle.brand.opacity(0.44)
    static let selected = BluefinStyle.brand.opacity(0.22)
    static let edge = BluefinStyle.brand.opacity(0.9)
}

struct BluefinPlayerGlass: ViewModifier {
    let cornerRadius: CGFloat
    var opaque = false
    @Environment(\.accessibilityReduceTransparency) private var reduced
    @Environment(\.colorSchemeContrast) private var contrast

    func body(content: Content) -> some View {
        let shape = RoundedRectangle(cornerRadius: cornerRadius, style: .continuous)
        let solid = opaque || reduced || contrast == .increased
        return content
            .foregroundStyle(.white)
            .background {
                ZStack {
                    if !solid {
                        #if !os(visionOS)
                        if #available(iOS 26, tvOS 26, macOS 26, watchOS 26, *) {
                            Color.clear.glassEffect(.clear, in: shape)
                        } else {
                            shape.fill(.ultraThinMaterial)
                        }
                        #else
                        shape.fill(.ultraThinMaterial)
                        #endif
                    }
                    // One smoked layer over clear glass. Stacking another
                    // regular material here obscures the scene under the menu.
                    if solid {
                        shape.fill(PlayerPalette.slate)
                    } else {
                        shape.fill(LinearGradient(colors: [Color.black.opacity(0.62), .black.opacity(0.64)],
                                                  startPoint: .topLeading, endPoint: .bottomTrailing))
                    }
                }.allowsHitTesting(false)
            }
            .overlay {
                shape.strokeBorder(.white.opacity(solid ? 0.52 : 0.23), lineWidth: solid ? 2 : 1)
                    .allowsHitTesting(false)
            }
    }
}

/// Touch and native focus feedback for controls which don't use the manual TV cursor.
struct PlayerButtonStyle: ButtonStyle {
    @Environment(\.isFocused) private var focused
    @Environment(\.isEnabled) private var enabled
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .background(focused || configuration.isPressed ? PlayerPalette.focus : .clear, in: Capsule())
            .opacity(enabled ? 1 : 0.48)
    }
}

/// Tint the actual system lens. The texture stabilizes its center against
/// bright artwork and dark content while leaving the perimeter responsive.
struct BluefinSelection<S: InsettableShape>: View {
    let shape: S
    @Environment(\.accessibilityReduceTransparency) private var reduced
    @Environment(\.colorSchemeContrast) private var contrast
    @Environment(\.colorScheme) private var scheme
    private var grain: some View {
        BluefinMaterial(tile: BluefinGrain.accent)
    }
    @ViewBuilder private var surface: some View {
        if contrast == .increased || reduced {
            BluefinStyle.brand.clipShape(shape)
        } else {
            #if !os(visionOS)
            if #available(iOS 26, tvOS 26, macOS 26, watchOS 26, *) {
                Color.clear.glassEffect(.regular.tint(BluefinStyle.brand), in: shape)
                    .overlay {
                        BluefinMaterial(tile: scheme == .light ? BluefinGrain.lightLens : BluefinGrain.darkLens)
                            .mask { shape.inset(by: 1.5).fill(.primary).blur(radius: 1.4) }
                            .opacity(0.84)
                    }
            } else {
                grain.clipShape(shape)
            }
            #else
            grain.clipShape(shape)
            #endif
        }
    }
    var body: some View {
        surface.allowsHitTesting(false).accessibilityHidden(true)
    }
}

private struct BluefinPrimaryButton: ButtonStyle {
    @Environment(\.isEnabled) private var enabled
    func makeBody(configuration: Configuration) -> some View {
        configuration.label.font(.body.weight(.semibold))
            .padding(.horizontal, 18).frame(minHeight: 44)
            .foregroundStyle(BluefinStyle.onPrimary)
            .background { BluefinSelection(shape: Capsule()) }
            .contentShape(Capsule())
            .scaleEffect(configuration.isPressed ? 0.97 : 1)
            .opacity(enabled ? 1 : 0.45)
    }
}

#if os(tvOS)
struct TVActionStyle: ButtonStyle {
    var primary = false
    var bar = false
    func makeBody(configuration: Configuration) -> some View {
        Face(configuration: configuration, primary: primary, bar: bar)
    }
    private struct Face: View {
        let configuration: ButtonStyleConfiguration
        let primary: Bool
        let bar: Bool
        @Environment(\.isFocused) var focused
        @Environment(\.isEnabled) var enabled
        var body: some View {
            configuration.label
                .lineLimit(1)
                .padding(.horizontal, bar ? 26 : 28)
                .frame(minHeight: bar ? 64 : 72)
                .foregroundStyle(focused || (primary && !bar) ? BluefinStyle.deepNavy : BluefinStyle.text)
                .background {
                    if focused || (primary && !bar) {
                        BluefinSelection(shape: Capsule())
                    } else {
                        Capsule().fill(BluefinStyle.brand.opacity(primary ? 0.24 : bar ? 0 : 0.15))
                    }
                }
                .overlay {
                    if primary && bar && !focused { Capsule().strokeBorder(BluefinStyle.brand, lineWidth: 2) }
                }
                .scaleEffect(focused ? 1.045 : 1)
                .contentShape(Capsule())
                .opacity(enabled ? (configuration.isPressed ? 0.72 : 1) : 0.45)
        }
    }
}

struct TVSearchField: View {
    let prompt: String
    @Binding var text: String
    @FocusState private var focused: Bool
    var body: some View {
        TextField(prompt, text: $text)
            .autocorrectionDisabled().submitLabel(.search)
            .focused($focused)
            .frame(minHeight: 78)
            .overlay {
                if focused {
                    HStack {
                        Image(systemName: "magnifyingglass")
                        Text(text.isEmpty ? prompt : text).lineLimit(1)
                        Spacer()
                    }
                    .font(.body.weight(.medium))
                    .foregroundStyle(BluefinStyle.deepNavy)
                    .padding(.horizontal, 30).frame(maxWidth: .infinity, maxHeight: .infinity)
                    .background { BluefinSelection(shape: Capsule()) }
                    .accessibilityHidden(true).allowsHitTesting(false)
                }
            }.clipShape(Capsule())
    }
}

enum BluefinTVLayout {
    static let contentInset: CGFloat = 36
    static let sectionSpacing: CGFloat = 38
    static let controlSpacing: CGFloat = 20
}

struct BluefinTVBrandHeading: View {
    var body: some View {
        HStack(spacing: 14) {
            BluefinMark().frame(width: 56, height: 56)
            Text("bluefin")
                .font(.title2.weight(.semibold))
                .accessibilityAddTraits(.isHeader)
                .accessibilityIdentifier("homeHeading")
        }
        .padding(.horizontal, BluefinTVLayout.contentInset)
    }
}

extension View {
    func bluefinTVChoice(selected: Bool) -> some View {
        bluefinActionStyle(primary: selected)
            .accessibilityAddTraits(selected ? .isSelected : [])
    }
}
#endif

extension View {
    @ViewBuilder func bluefinActionStyle(primary: Bool = false) -> some View {
        #if os(tvOS)
        buttonStyle(TVActionStyle(primary: primary))
        #else
        if primary { buttonStyle(BluefinPrimaryButton()) }
        else { buttonStyle(.bordered) }
        #endif
    }
}

/// Allocate the actual bar height before laying out every navigation destination.
/// This also accounts for Dynamic Type and a second row of playback controls.
struct BluefinBottomChromeLayout<Content: View, Chrome: View>: View {
    private let content: Content
    private let chrome: Chrome
    private let spacing: CGFloat

    init(spacing: CGFloat = 12, @ViewBuilder content: () -> Content,
         @ViewBuilder chrome: () -> Chrome) {
        self.spacing = spacing
        self.content = content()
        self.chrome = chrome()
    }

    var body: some View {
        VStack(spacing: spacing) {
            content.frame(maxWidth: .infinity, maxHeight: .infinity).clipped()
            chrome.fixedSize(horizontal: false, vertical: true)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

struct BluefinMark: View {
    var body: some View {
        BluefinVectorArtwork()
    }
}


private struct BluefinCategoryActiveKey: EnvironmentKey { static let defaultValue = true }
extension EnvironmentValues {
    var bluefinCategoryIsActive: Bool {
        get { self[BluefinCategoryActiveKey.self] }
        set { self[BluefinCategoryActiveKey.self] = newValue }
    }
}

#if os(iOS) || os(tvOS)
/// Follow the window's display, including when it moves to an external screen.
/// This is a timing hint; the system retains thermal and power management.
@MainActor enum BluefinDisplayRefresh {
    static func range(maximumFramesPerSecond: Int) -> CAFrameRateRange {
        guard maximumFramesPerSecond > 0 else { return .default }
        let maximum = Float(maximumFramesPerSecond)
        return CAFrameRateRange(minimum: min(60, maximum), maximum: maximum, preferred: maximum)
    }

    static func configure(_ link: CADisplayLink, screen: UIScreen?) {
        let desired = range(maximumFramesPerSecond: screen?.maximumFramesPerSecond ?? 0)
        let current = link.preferredFrameRateRange
        if current.minimum != desired.minimum || current.maximum != desired.maximum || current.preferred != desired.preferred {
            link.preferredFrameRateRange = desired
        }
    }
}
#endif
