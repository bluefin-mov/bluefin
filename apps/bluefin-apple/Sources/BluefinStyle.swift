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

/// A seamless, static grain. Adjacent samples differ by about half a code
/// value, with larger variations across 4, 16 and 64 pixels. No per-frame noise.
enum BluefinGrain {
    static let navy = tile(BluefinStyle.navy)
    static let silver = tile(BluefinStyle.silver)
    static let accent = tile(BluefinStyle.periwinkle)
    // Compensate for the underlying native lens using sRGB interior samples.
    // Leave specular edges and accessibility overrides to the system.
    #if os(iOS)
    static let lightLens = tile(BluefinStyle.periwinkle, lift: 1)
    static let darkLens = tile(BluefinStyle.periwinkle, lift: 1, greenLift: 0)
    #else
    static let lightLens = tile(BluefinStyle.periwinkle, lift: 2)
    static let darkLens = accent
    #endif

    private static func tile(_ color: UInt32, lift: Int = 0, greenLift: Int? = nil) -> UIImage {
        let side = 256
        var pixels = [UInt8](repeating: 255, count: side * side * 4)
        var field = [Double](repeating: 0, count: side * side)
        var seed: UInt32 = 0xd31f7a6b
        let accent = color == BluefinStyle.periwinkle
        let octaves = accent ? [(1, 0.96), (4, 1.32), (8, 0.74), (32, 0.32)]
                              : [(1, 0.52), (4, 0.66), (16, 0.55), (64, 0.35)]
        for (size, amplitude) in octaves {
            let n = side / size
            let values = (0..<(n*n)).map { _ -> Double in
                seed = 1664525 &* seed &+ 1013904223
                return (Double(seed) / Double(UInt32.max) * 2 - 1) * amplitude
            }
            for y in 0..<side {
                let v = Double(y % size) / Double(size)
                let a = (y / size) * n
                let b = (a + n) % (n * n)
                for x in 0..<side {
                    let u = Double(x % size) / Double(size)
                    let i = x / size, j = (i + 1) % n
                    let left = values[a+i] * (1-v) + values[b+i] * v
                    let right = values[a+j] * (1-v) + values[b+j] * v
                    field[y*side+x] += left * (1-u) + right * u
                }
            }
        }
        let components = [Int(color >> 16), Int((color >> 8) & 255), Int(color & 255)]
        // Keep the three channels correlated. The blue channel varies less in the reference.
        let gain = accent ? [1.1, 1.0, 0.78] : [1.0, 1.0, 1.0]
        let center = field.reduce(0, +) / Double(field.count)
        for (i, offset) in field.enumerated() {
            for c in 0..<3 {
                pixels[i*4+c] = UInt8(clamping: components[c] + (c == 1 ? (greenLift ?? lift) : lift) + Int(((offset-center) * gain[c]).rounded()))
            }
        }
        guard let provider = CGDataProvider(data: Data(pixels) as CFData),
              let image = CGImage(width: side, height: side, bitsPerComponent: 8, bitsPerPixel: 32,
                 bytesPerRow: side*4, space: CGColorSpace(name: CGColorSpace.sRGB)!,
                 bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.noneSkipLast.rawValue),
                 provider: provider, decode: nil, shouldInterpolate: true, intent: .defaultIntent) else { return UIImage() }
        // Grain is defined in reference pixels. On a Retina screen its
        // features should remain fine, even on a small sidebar selection.
        #if os(tvOS)
        let density: CGFloat = 1
        #else
        let density: CGFloat = accent ? 3 : 2
        #endif
        return UIImage(cgImage: image, scale: density, orientation: .up)
    }
}

struct BluefinBackground: View {
    @Environment(\.colorScheme) private var scheme
    @Environment(\.colorSchemeContrast) private var contrast
    var body: some View {
        BluefinStyle.background.overlay {
            if contrast == .standard {
                Image(uiImage: scheme == .dark ? BluefinGrain.navy : BluefinGrain.silver)
                    .resizable(resizingMode: .tile).allowsHitTesting(false).accessibilityHidden(true)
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
                if sidebar {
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
        if reduceTransparency {
            content.background(BluefinStyle.secondaryBackground, in: shape)
                .overlay(shape.strokeBorder(BluefinStyle.controlBorder,
                                            lineWidth: contrast == .increased ? 2 : 0.5))
        } else {
            content.background(BluefinStyle.secondaryBackground, in: shape)
                .overlay(shape.strokeBorder(contrast == .increased ? BluefinStyle.controlBorder : .clear,
                                            lineWidth: 2))
        }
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
        Image(uiImage: BluefinGrain.accent).resizable(resizingMode: .tile)
    }
    @ViewBuilder private var surface: some View {
        if contrast == .increased || reduced {
            BluefinStyle.brand.clipShape(shape)
        } else {
            #if !os(visionOS)
            if #available(iOS 26, tvOS 26, macOS 26, watchOS 26, *) {
                Color.clear.glassEffect(.regular.tint(BluefinStyle.brand), in: shape)
                    .overlay {
                        Image(uiImage: scheme == .light ? BluefinGrain.lightLens : BluefinGrain.darkLens)
                            .resizable(resizingMode: .tile)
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
            Text("Bluefin")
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
