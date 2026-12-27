import SwiftUI
#if os(iOS)
import UIKit
#endif

/// iOS content labels keep native text colors instead of inheriting link tint.
struct MusicContentLinkStyle: ViewModifier {
    @ViewBuilder func body(content: Content) -> some View {
        content.bluefinMediaCardStyle()
    }
}

struct MusicCover: View {
    let item: MediaItem
    var radius: CGFloat = BluefinStyle.artworkRadius
    var body: some View {
        Artwork(item: item)
            .aspectRatio(1, contentMode: .fit)
            .clipShape(RoundedRectangle(cornerRadius: radius, style: .continuous))
            .overlay(RoundedRectangle(cornerRadius: radius).strokeBorder(.primary.opacity(0.06)))
    }
}

struct MusicShelfCard: View {
    let item: MediaItem
    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            MusicCover(item: item)
            Text(item.title).font(.headline).lineLimit(2)
            if !item.subtitle.isEmpty { Text(item.subtitle).font(.subheadline).foregroundStyle(.secondary).lineLimit(2) }
        }.accessibilityElement(children: .combine)
    }
}

struct MusicEmptyState: View {
    let title: String
    let message: String
    var body: some View {
        VStack(spacing: 14) {
            Image(systemName: "music.note.house").font(.largeTitle).foregroundStyle(.secondary).accessibilityHidden(true)
            Text(title).font(.title2.bold())
            Text(message).foregroundStyle(.secondary).multilineTextAlignment(.center)
        }.frame(maxWidth: .infinity).padding(.vertical, 48).padding(.horizontal)
    }
}

struct MusicRow: View {
    let item: MediaItem
    var trackNumber: Int? = nil
    var freeLibrary: FreeLibraryItem? = nil
    var body: some View {
        HStack(spacing: 14) {
            if let trackNumber {
                Text(String(trackNumber)).font(.subheadline.monospacedDigit()).foregroundStyle(.secondary).frame(minWidth: 24)
            } else if let freeLibrary {
                FreeLibraryArtwork(item: freeLibrary).frame(width: 52, height: 52)
                    .clipShape(RoundedRectangle(cornerRadius: 6))
            } else { MusicCover(item: item, radius: 6).frame(width: 52, height: 52) }
            VStack(alignment: .leading, spacing: 4) {
                Text(item.title).font(.body.weight(.medium)).foregroundStyle(.primary).fixedSize(horizontal: false, vertical: true)
                if trackNumber == nil && !item.subtitle.isEmpty { Text(item.subtitle).font(.subheadline).foregroundStyle(.secondary).lineLimit(2) }
            }
            Spacer(minLength: 8)
            if item.UserData?.IsFavorite == true { Image(systemName: "star.fill").font(.caption).foregroundStyle(BluefinStyle.accent).accessibilityLabel("Favorite") }
            if let ticks = item.RunTimeTicks, item.Type == "Audio" {
                Text(musicTime(Double(ticks) / 10_000_000)).font(.caption.monospacedDigit()).foregroundStyle(.secondary)
            }
        }.padding(.vertical, 8).frame(minHeight: 44).contentShape(Rectangle()).accessibilityElement(children: .combine)
    }
}

struct MusicCollectionFeature<Cover: View, Actions: View>: View {
    let title: String
    let subtitle: String
    @ViewBuilder var cover: (CGFloat) -> Cover
    @ViewBuilder var actions: () -> Actions
    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        Group {
            if #available(iOS 16.0, tvOS 16.0, *) {
                ViewThatFits(in: .horizontal) {
                    if !typeSize.isAccessibilitySize {
                        HStack(alignment: .center, spacing: 24) {
                            cover(192).accessibilityHidden(true)
                            details.frame(width: 280, alignment: .leading)
                        }.fixedSize(horizontal: true, vertical: false)
                    }
                    stacked
                }
            } else { stacked }
        }
        .frame(maxWidth: .infinity)
        .padding(.vertical, 18)
    }

    private var stacked: some View {
        VStack(alignment: .center, spacing: 18) {
            cover(224).accessibilityHidden(true)
            details
        }.frame(maxWidth: 480)
    }

    private var details: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text(title).font(.title2.bold()).accessibilityAddTraits(.isHeader)
            if !subtitle.isEmpty { Text(subtitle).font(.subheadline).foregroundStyle(.secondary) }
            actions().padding(.top, 4)
        }.frame(maxWidth: .infinity, alignment: .leading)
    }
}

struct MusicPlayActions: View {
    var pageOnly: Bool
    var songCount: Int
    var disabled: Bool
    let play: (Bool) -> Void
    @Environment(\.dynamicTypeSize) private var typeSize

    private var songLabel: String { "\(songCount) \(songCount == 1 ? "song" : "songs")" }

    var body: some View {
        Group {
            if typeSize.isAccessibilitySize {
                VStack(spacing: 8) { playButton; shuffleButton }
            } else {
                HStack(spacing: 12) { playButton; shuffleButton }
            }
        }.disabled(disabled)
    }

    @ViewBuilder private var playButton: some View {
        let button = Button { play(false) } label: {
            Label(pageOnly ? "Play \(songLabel)" : "Play", systemImage: "play.fill")
                .frame(maxWidth: .infinity, minHeight: 44)
        }
        #if os(visionOS)
        button.buttonStyle(.borderedProminent).tint(BluefinStyle.primaryFill)
        #else
        if #available(iOS 26, tvOS 26, macCatalyst 26, macOS 26, watchOS 26, *) {
            button.buttonStyle(.glassProminent).tint(BluefinStyle.primaryFill)
        } else {
            button.buttonStyle(.borderedProminent).tint(BluefinStyle.primaryFill)
        }
        #endif
    }

    @ViewBuilder private var shuffleButton: some View {
        let button = Button { play(true) } label: {
            Label("Shuffle", systemImage: "shuffle")
                .frame(maxWidth: .infinity, minHeight: 44)
        }
        Group {
            #if os(visionOS)
            button.buttonStyle(.bordered).tint(BluefinStyle.accent)
            #else
            if #available(iOS 26, tvOS 26, macCatalyst 26, macOS 26, watchOS 26, *) {
                button.buttonStyle(.glass).tint(BluefinStyle.accent)
            } else {
                button.buttonStyle(.bordered).tint(BluefinStyle.accent)
            }
            #endif
        }.accessibilityHint(pageOnly ? "Shuffles the \(songLabel) currently loaded" : "")
    }
}

struct MusicSearch: ViewModifier {
    @Binding var text: String
    var enabled: Bool
    var prompt: String
    @ViewBuilder func body(content: Content) -> some View {
        if enabled {
            #if os(iOS)
            // Automatic search placement can put the field under the floating
            // tab bar on iOS 26. Reserve a real inset above the collection.
            content.safeAreaInset(edge: .top, spacing: 0) {
                HStack(spacing: 10) {
                    Image(systemName: "magnifyingglass").foregroundStyle(.secondary)
                    TextField(prompt, text: $text).submitLabel(.search)
                        .accessibilityIdentifier("musicCollectionFilter")
                    if !text.isEmpty {
                        Button { text = "" } label: { Image(systemName: "xmark.circle.fill") }
                            .buttonStyle(.plain).accessibilityLabel("Clear search")
                    }
                }
                .padding(.horizontal, 16)
                .frame(minHeight: 44)
                .background(.regularMaterial, in: Capsule())
                .padding(.horizontal, 16).padding(.vertical, 6)
            }
            #else
            content.searchable(text: $text, prompt: Text(prompt))
            #endif
        } else { content }
    }
}

struct MusicNavigationTitle: ViewModifier {
    var large: Bool
    @ViewBuilder func body(content: Content) -> some View {
        #if os(iOS)
        content.navigationBarTitleDisplayMode(large ? .large : .inline)
        #else
        content
        #endif
    }
}

/// Shared sizing for library, Apple Music and on-device playback.
struct NowPlayingLayout {
    let viewport: CGSize
    let largeText: Bool

    var wide: Bool {
        !largeText && viewport.width >= 550 && viewport.width > viewport.height
    }

    var coverSize: CGFloat {
        if wide {
            return max(1, min(viewport.width * 0.37, viewport.height - 104, 410))
        }
        return max(1, min(viewport.width - 48, max(158, viewport.height * 0.48), 410))
    }
}

#if !os(tvOS)
/// The header is outside this viewport. Measure transport and metadata first
/// and give the artwork the remaining space. A large type size or error text
/// can still make the content scroll, without moving the dismiss button.
struct NowPlayingFit: Layout {
    let viewport: CGSize
    let largeText: Bool

    struct Frames {
        let cover: CGRect
        let controls: CGRect
        var height: CGFloat { max(cover.maxY, controls.maxY) }
    }

    var wide: Bool { NowPlayingLayout(viewport: viewport, largeText: largeText).wide }
    var gap: CGFloat { wide ? 24 : (viewport.height < 640 ? 10 : 20) }
    var artLimit: CGFloat {
        if wide { return max(1, min(410, viewport.width * 0.39, viewport.height, viewport.width - 288 - gap)) }
        return max(1, min(410, viewport.width))
    }
    var controlsWidth: CGFloat {
        max(1, min(520, viewport.width - (wide ? artLimit + gap : 0)))
    }
    func frames(controlsHeight: CGFloat) -> Frames {
        let h = max(0, controlsHeight)
        let side = wide ? artLimit : min(artLimit, max(largeText ? 96 : 72, viewport.height - gap - h))
        let left = max(0, (viewport.width - (wide ? side + gap + controlsWidth : side)) / 2)
        let y = max(0, (viewport.height - (wide ? side : side + gap + h)) / 2)
        let cover = CGRect(x: left, y: y, width: side, height: side)
        return Frames(cover: cover, controls: CGRect(
            x: wide ? cover.maxX + gap : (viewport.width - controlsWidth) / 2,
            y: wide ? max(0, (viewport.height - h) / 2) : cover.maxY + gap,
            width: controlsWidth, height: h))
    }

    private func measure(_ subviews: Subviews) -> Frames {
        frames(controlsHeight: subviews[1].sizeThatFits(.init(width: controlsWidth, height: nil)).height)
    }
    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        CGSize(width: viewport.width, height: max(viewport.height, measure(subviews).height))
    }
    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        let fitted = measure(subviews)
        for (view, frame) in zip(subviews, [fitted.cover, fitted.controls]) {
            view.place(at: CGPoint(x: bounds.minX + frame.midX, y: bounds.minY + frame.midY),
                       anchor: .center, proposal: ProposedViewSize(frame.size))
        }
    }
}

struct FittedMusicPage<Artwork: View, Controls: View>: View {
    @State private var needsScrolling = false
    @Environment(\.dismiss) private var dismiss
    @Environment(\.dynamicTypeSize) private var typeSize
    @ViewBuilder let artwork: () -> Artwork
    @ViewBuilder let controls: () -> Controls

    var body: some View {
        GeometryReader { region in
            ScrollView {
                NowPlayingFit(viewport: region.size, largeText: typeSize.isAccessibilitySize) {
                    artwork().frame(maxWidth: .infinity, maxHeight: .infinity)
                    controls().frame(maxWidth: .infinity)
                }
                .onGeometryChange(for: Bool.self) { content in
                    content.size.height > region.size.height + 1
                } action: { needsScrolling = $0 }
            }
            .scrollBounceBehavior(.basedOnSize)
            .accessibilityIdentifier("nowPlayingViewport")
            #if os(iOS)
            // Measure against the full region above. The inset belongs to the
            // scroll view so adding the button cannot itself create overflow.
            .safeAreaInset(edge: .bottom, spacing: 0) {
                if needsScrolling { NowPlayingMinimize { dismiss() } }
            }
            #endif
        }.padding(.horizontal, 18).padding(.vertical, 6)
    }
}
#endif

extension View {
    @ViewBuilder func collapseNowPlayingOnSwipe(scrollablePanel: Bool = false, perform collapse: @escaping () -> Void) -> some View {
        #if os(iOS)
        safeAreaInset(edge: .bottom, spacing: 0) {
            if scrollablePanel { NowPlayingMinimize(action: collapse) }
        }
        .background(NowPlayingCollapsePan(collapse: collapse))
        #else
        self
        #endif
    }
}

#if os(iOS)
private struct NowPlayingMinimize: View {
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Image(systemName: "chevron.down")
                .font(.body.weight(.semibold))
                .frame(width: 90, height: 36)
                .modifier(BluefinGlassSurface(cornerRadius: 18))
                .frame(minHeight: 44)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel("Minimize player")
        .accessibilityIdentifier("minimizeFromBottom")
    }
}

enum NowPlayingSwipe {
    /// Decide at touch-down. UIKit may already have moved a short distance by
    /// the time gestureRecognizerShouldBegin runs. A return to the top belongs
    /// to the scroll view for that entire drag, including its overscroll.
    static func allowsPull(from touched: UIView?, through root: UIView?) -> Bool {
        var view = touched
        while let current = view {
            if let scroll = current as? UIScrollView, scroll.isScrollEnabled {
                let inset = scroll.adjustedContentInset
                if scroll.contentSize.height + inset.top + inset.bottom > scroll.bounds.height + 1,
                   scroll.contentOffset.y + inset.top > 0.5 {
                    return false
                }
            }
            if current === root { break }
            view = current.superview
        }
        return true
    }

    static func shouldCollapse(_ displacement: CGSize, verticalVelocity: CGFloat = 0) -> Bool {
        let threshold: CGFloat = verticalVelocity >= 400 ? 16 : 48
        return displacement.height >= max(threshold, 1.5 * abs(displacement.width))
    }
}

private struct NowPlayingCollapsePan: UIViewRepresentable {
    let collapse: () -> Void

    func makeCoordinator() -> Coordinator { Coordinator(collapse: collapse) }

    func makeUIView(context: Context) -> Marker {
        let marker = Marker()
        marker.isUserInteractionEnabled = false
        marker.backgroundColor = .clear
        marker.attach = { [weak coordinator = context.coordinator] marker in
            coordinator?.attach(to: marker)
        }
        return marker
    }

    func updateUIView(_ marker: Marker, context: Context) {
        context.coordinator.collapse = collapse
        context.coordinator.attach(to: marker)
    }

    static func dismantleUIView(_ marker: Marker, coordinator: Coordinator) {
        marker.attach = nil
        coordinator.detach()
    }

    final class Marker: UIView {
        var attach: ((Marker) -> Void)?

        override func didMoveToWindow() {
            super.didMoveToWindow()
            attach?(self)
        }

        override func layoutSubviews() {
            super.layoutSubviews()
            attach?(self)
        }
    }

    final class Coordinator: NSObject, UIGestureRecognizerDelegate {
        var collapse: () -> Void
        private weak var marker: Marker?
        private let pan = UIPanGestureRecognizer()
        private var collapsed = false

        init(collapse: @escaping () -> Void) {
            self.collapse = collapse
            super.init()
            pan.maximumNumberOfTouches = 1
            pan.cancelsTouchesInView = false
            pan.delegate = self
            pan.addTarget(self, action: #selector(dragged))
        }

        func attach(to marker: Marker) {
            self.marker = marker
            guard marker.window != nil else { detach(); return }
            var responder: UIResponder? = marker
            while let current = responder {
                if let controller = current as? UIViewController {
                    // An ancestor recognizer sees artwork, SwiftUI controls and
                    // scroll content throughout this player presentation.
                    if pan.view !== controller.view { controller.view.addGestureRecognizer(pan) }
                    return
                }
                responder = current.next
            }
        }

        func detach() {
            pan.view?.removeGestureRecognizer(pan)
            marker = nil
        }

        @objc private func dragged() {
            if pan.state == .began { collapsed = false }
            guard !collapsed, pan.state == .changed || pan.state == .ended else { return }
            let offset = pan.translation(in: pan.view)
            if NowPlayingSwipe.shouldCollapse(CGSize(width: offset.x, height: offset.y),
                                             verticalVelocity: pan.velocity(in: pan.view).y) {
                collapsed = true
                collapse()
            }
        }

        func gestureRecognizer(_ recognizer: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
            guard let marker, marker.window != nil else { return false }
            return marker.bounds.contains(touch.location(in: marker))
                && NowPlayingSwipe.allowsPull(from: touch.view, through: recognizer.view)
        }

        func gestureRecognizerShouldBegin(_ recognizer: UIGestureRecognizer) -> Bool {
            guard let pan = recognizer as? UIPanGestureRecognizer else { return false }
            let velocity = pan.velocity(in: pan.view)
            let direction = velocity == .zero ? pan.translation(in: pan.view) : velocity
            return direction.y > 1.5 * abs(direction.x)
        }

        func gestureRecognizer(_ recognizer: UIGestureRecognizer,
                               shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer) -> Bool {
            true
        }
    }
}

#endif

/// Only a displayed cover may supply atmosphere. No image loading or sampling occurs here.
struct DisplayedMusicArtwork {
    let identity: String
    let image: Image
}

struct DisplayedMusicArtworkKey: PreferenceKey {
    static var defaultValue: DisplayedMusicArtwork? { nil }
    static func reduce(value: inout DisplayedMusicArtwork?, nextValue: () -> DisplayedMusicArtwork?) {
        if let next = nextValue() { value = next }
    }
}

/// Keep the artwork itself in full color while the player uses the Bluefin palette.
struct NowPlayingAtmosphere: View {
    let playing: Bool
    var artwork: Image? = nil
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.accessibilityReduceTransparency) private var reduceTransparency
    @Environment(\.scenePhase) private var scenePhase

    var body: some View {
        ZStack {
            BluefinStyle.background
            if !reduceTransparency {
                TimelineView(.animation(minimumInterval: 1 / 24, paused: reduceMotion || !playing || scenePhase != .active)) { frame in
                    let time = reduceMotion ? 0 : frame.date.timeIntervalSinceReferenceDate.truncatingRemainder(dividingBy: 96)
                    let turn = time * .pi / 48
                    ZStack {
                        RadialGradient(colors: [BluefinStyle.brand.opacity(0.30), .clear],
                                       center: UnitPoint(x: 0.29 + 0.23 * sin(turn), y: 0.24 + 0.21 * cos(turn)),
                                       startRadius: 0, endRadius: 520)
                        RadialGradient(colors: [BluefinStyle.brand.opacity(0.15), .clear],
                                       center: UnitPoint(x: 0.74 + 0.19 * cos(turn), y: 0.67 + 0.17 * sin(turn)),
                                       startRadius: 10, endRadius: 440)
                        if playing, !reduceMotion, scenePhase == .active, let artwork {
                            GeometryReader { geometry in
                                artwork.resizable().scaledToFill()
                                    .frame(width: 160, height: 160).clipped()
                                    .blur(radius: 24)
                                    .scaleEffect(max(geometry.size.width, geometry.size.height) / 130)
                                    .position(x: geometry.size.width * (0.5 + 0.06 * sin(turn)),
                                              y: geometry.size.height * (0.42 + 0.06 * cos(turn)))
                                    .opacity(0.12)
                            }.clipped()
                            LinearGradient(colors: [.clear, BluefinStyle.background.opacity(0.65)],
                                           startPoint: .top, endPoint: .bottom)
                        }
                    }
                }
            }
        }.ignoresSafeArea().accessibilityHidden(true).allowsHitTesting(false)
    }
}

/// Radio uses the same authenticated channel catalog and playback path as CarPlay.
struct MusicRadioView: View {
    @EnvironmentObject private var store: LibraryStore
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.dynamicTypeSize) private var typeSize
    @State private var stations: [MediaItem] = []
    @State private var loading = false
    @State private var failed = false
    @State private var nextIndex = 0
    @State private var hasMore = false
    @State private var requestID = UUID()

    private var background: Color { colorScheme == .dark ? .black : BluefinStyle.background }
    private var genres: [String] {
        Array(Set(stations.flatMap { $0.Genres ?? [] }.filter { !$0.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }))
            .sorted { $0.localizedStandardCompare($1) == .orderedAscending }
    }

    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 30) {
                if stations.isEmpty {
                    if loading { ProgressView("Loading radio").frame(maxWidth: .infinity).padding(.vertical, 40) }
                    else { emptyState }
                } else {
                    featured
                    stationGrid
                    let onAir = stations.filter { $0.CurrentProgram?.Name?.isEmpty == false }
                    if !onAir.isEmpty {
                        VStack(alignment: .leading, spacing: 12) {
                            heading("On Air Now")
                            ForEach(onAir.prefix(6)) { station in
                                MusicRadioStationRow(station: station)
                                if station.Id != onAir.prefix(6).last?.Id { Divider().padding(.leading, 66) }
                            }
                        }
                    }
                    if !genres.isEmpty { genreBrowser }
                    if failed {
                        Text("More stations couldn’t be loaded. Your current stations are still available.")
                            .font(.subheadline).foregroundStyle(.secondary)
                    }
                    if hasMore || failed {
                        Button { Task { await load(more: true) } } label: {
                            Label(loading ? "Loading stations" : "Load more stations", systemImage: "arrow.clockwise")
                                .frame(maxWidth: .infinity, minHeight: 44)
                        }.disabled(loading).tint(BluefinStyle.accent)
                    }
                }
            }.padding(.horizontal, 20).padding(.top, 12).padding(.bottom, 28)
        }
        .background(background.ignoresSafeArea())
        .task(id: store.accountContext) { await load() }
        .bluefinRefresh { await load() }
        .accessibilityIdentifier("musicRadio")
    }

    private func heading(_ title: String) -> some View {
        Text(title).font(.title2.bold()).accessibilityAddTraits(.isHeader)
    }

    private var featureArtworkHeight: CGFloat {
        #if os(tvOS)
        return 250
        #else
        return 128
        #endif
    }

    private var featured: some View {
        VStack(alignment: .leading, spacing: 14) {
            heading("Hear Nonstop Music")
            GeometryReader { geometry in
                let width = max(140, min(480, (geometry.size.width - 14) / 2))
                ScrollView(.horizontal, showsIndicators: false) {
                    LazyHStack(alignment: .top, spacing: 14) {
                        ForEach(stations.prefix(8)) { station in
                            Button { play(station) } label: {
                                VStack(alignment: .leading, spacing: 9) {
                                    ZStack(alignment: .bottomLeading) {
                                        Artwork(item: station).frame(width: width, height: featureArtworkHeight).clipped()
                                        LinearGradient(colors: [.clear, .black.opacity(0.65)], startPoint: .center, endPoint: .bottom)
                                        Label("LIVE RADIO", systemImage: "dot.radiowaves.left.and.right")
                                            .font(.system(size: 10, weight: .bold)).foregroundStyle(.white).padding(10)
                                    }.clipShape(RoundedRectangle(cornerRadius: 10))
                                    Text(station.title).font(.subheadline.weight(.semibold)).lineLimit(2)
                                    Text(station.Genres?.first ?? "Live from your library")
                                        .font(.caption).foregroundStyle(.secondary).lineLimit(1)
                                }.frame(width: width, alignment: .leading).contentShape(Rectangle())
                            }.buttonStyle(.plain).disabled(store.startingPlayback)
                                .accessibilityLabel("Play \(station.title)")
                        }
                    }
                }
            }.frame(height: featureArtworkHeight + (typeSize.isAccessibilitySize ? 160 : 100))
        }
    }

    private var stationGrid: some View {
        VStack(alignment: .leading, spacing: 14) {
            heading("Stations")
            LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 14), count: typeSize.isAccessibilitySize ? 2 : 3), alignment: .leading, spacing: 20) {
                ForEach(stations) { station in
                    Button { play(station) } label: {
                        VStack(alignment: .leading, spacing: 8) {
                            MusicCover(item: station, radius: 12)
                            Text(station.title).font(.subheadline.weight(.medium)).lineLimit(2)
                        }.frame(maxWidth: .infinity, alignment: .topLeading).contentShape(Rectangle())
                    }.buttonStyle(.plain).disabled(store.startingPlayback)
                        .accessibilityLabel("Play \(station.title)")
                }
            }
        }
    }

    private var genreBrowser: some View {
        VStack(alignment: .leading, spacing: 6) {
            heading("Browse by Genre").padding(.bottom, 8)
            ForEach(genres, id: \.self) { genre in
                NavigationLink {
                    MusicRadioGenreView(genre: genre, stations: stations.filter { $0.Genres?.contains(genre) == true })
                } label: {
                    HStack {
                        Text(genre).font(.body.weight(.medium))
                        Spacer()
                        Image(systemName: "chevron.right").font(.caption.weight(.semibold)).foregroundStyle(.secondary)
                    }.frame(minHeight: 48).contentShape(Rectangle())
                }.buttonStyle(.plain)
                Divider()
            }
        }
    }

    private var emptyState: some View {
        VStack(alignment: .leading, spacing: 22) {
            heading("Hear Nonstop Music")
            ZStack {
                RoundedRectangle(cornerRadius: 18).fill(BluefinStyle.accent.opacity(0.12))
                Image(systemName: "dot.radiowaves.left.and.right").font(.system(size: 64, weight: .light)).foregroundStyle(BluefinStyle.accent)
            }.frame(height: 160).accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 8) {
                Text(failed ? "Radio is unavailable" : "Your stations belong here").font(.title3.bold())
                Text(failed ? "We couldn’t load radio from your connected library. Try again to reconnect." : "Radio stations from your connected server appear here. Add radio channels to your server to listen live.")
                    .font(.subheadline).foregroundStyle(.secondary)
            }
            if failed {
                Button("Try Again") { Task { await load() } }.buttonStyle(.bordered).tint(BluefinStyle.accent)
            }
            NavigationLink(destination: UnifiedMusicLibraryHomeView().navigationTitle("Library")) {
                Label("Explore Your Library", systemImage: "music.note.list").frame(minHeight: 44)
            }.tint(BluefinStyle.accent)
            // Bundled original samples remain playable without a connected library.
            PreloadedSampleShelf(scope: .music)
        }
    }

    private func play(_ station: MediaItem) {
        Task { await store.play(station) }
    }

    @MainActor private func load(more: Bool = false) async {
        let context = store.accountContext
        let request = UUID()
        requestID = request
        if !more { stations = []; nextIndex = 0; hasMore = false }
        failed = false
        guard store.signedIn, !store.preview else { loading = false; return }
        loading = true
        defer { if store.accountContext == context, requestID == request { loading = false } }
        do {
            let page: ItemPage = try await store.authenticated("liveChannels", fields: ["type": "Radio", "limit": 60, "startIndex": nextIndex])
            try Task.checkCancellation()
            guard store.accountContext == context, requestID == request else { return }
            var known = Set(stations.map(\.Id))
            stations.append(contentsOf: page.Items.filter { known.insert($0.Id).inserted })
            nextIndex += page.Items.count
            hasMore = !page.Items.isEmpty && (page.TotalRecordCount.map { nextIndex < $0 } ?? (page.Items.count == 60))
        } catch is CancellationError {} catch {
            guard store.accountContext == context, requestID == request else { return }
            failed = true
        }
    }
}

private struct MusicRadioStationRow: View {
    let station: MediaItem
    @EnvironmentObject private var store: LibraryStore

    var body: some View {
        Button { Task { await store.play(station) } } label: {
            HStack(spacing: 14) {
                MusicCover(item: station, radius: 8).frame(width: 52, height: 52)
                VStack(alignment: .leading, spacing: 4) {
                    Text(station.CurrentProgram?.Name ?? station.title).font(.body.weight(.medium)).lineLimit(2)
                    Text(station.CurrentProgram?.Name == nil ? (station.Genres?.joined(separator: " · ") ?? "Live radio") : station.title)
                        .font(.subheadline).foregroundStyle(.secondary).lineLimit(1)
                }
                Spacer(minLength: 8)
                Image(systemName: "play.fill").font(.subheadline).foregroundStyle(BluefinStyle.accent)
            }.frame(minHeight: 60).contentShape(Rectangle())
        }.buttonStyle(.plain).disabled(store.startingPlayback)
            .accessibilityElement(children: .combine).accessibilityHint("Plays this radio station")
    }
}

private struct MusicRadioGenreView: View {
    let genre: String
    let stations: [MediaItem]
    @Environment(\.colorScheme) private var colorScheme

    var body: some View {
        ScrollView {
            LazyVStack(spacing: 8) {
                ForEach(stations) { station in
                    MusicRadioStationRow(station: station)
                    Divider().padding(.leading, 66)
                }
            }.padding(20)
        }
        .background((colorScheme == .dark ? Color.black : BluefinStyle.background).ignoresSafeArea())
        .navigationTitle(genre).modifier(MusicNavigationTitle(large: true))
    }
}
