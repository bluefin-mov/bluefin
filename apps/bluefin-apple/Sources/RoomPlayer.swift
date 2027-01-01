#if os(iOS) || os(tvOS)
import AVKit
import Combine
import SwiftUI

/// Only input and the active control surface restart this deadline. AVPlayer
/// notifications, the playhead and paused frames can all arrive repeatedly.
struct PlayerControlIdle: Equatable {
    let activity: Int
    let menu: Bool

    static func deadline(activity: Int, menu: Bool, held: Bool, blocked: Bool) -> Self? {
        guard !held, !blocked else { return nil }
        return Self(activity: activity, menu: menu)
    }

    var seconds: UInt64 { menu ? 12 : 4 }
}

private struct PlayerIdleFade: ViewModifier {
    let activity: Int
    let menu: Bool
    let blocked: Bool
    let dismiss: () -> Void
    @Environment(\.accessibilityVoiceOverEnabled) private var voiceOver
    @Environment(\.accessibilityReduceMotion) private var reduced
    @GestureState private var dragging = false

    func body(content: Content) -> some View {
        let deadline = PlayerControlIdle.deadline(activity: activity, menu: menu, held: dragging,
                                                  blocked: blocked || voiceOver)
        content
            #if os(iOS)
            .simultaneousGesture(DragGesture(minimumDistance: 1)
                .updating($dragging) { _, active, _ in active = true })
            #endif
            .task(id: deadline) {
                guard let deadline else { return }
                do { try await Task.sleep(nanoseconds: deadline.seconds * 1_000_000_000) }
                catch { return }
                guard !Task.isCancelled else { return }
                withAnimation(reduced ? nil : .easeOut(duration: 0.25)) { dismiss() }
            }
    }
}

/// Keep the selected title on screen until playback actually advances.
/// A requested rate or a ready playlist alone can still mean buffering.
private struct VideoOpening: View {
    @ObservedObject var playback: PlaybackController
    @State private var artwork: UIImage?

    var body: some View {
        if playback.openingVideo {
            ZStack {
                BluefinStyle.background
                if let artwork {
                    GeometryReader { geo in
                        Image(uiImage: artwork).resizable().scaledToFill()
                            .frame(width: geo.size.width, height: geo.size.height).clipped()
                            .overlay(Color.black.opacity(0.53))
                    }
                }
                VStack(spacing: 16) {
                    ProgressView().tint(.white)
                    Text(playback.item.displayTitle).font(.headline).foregroundStyle(.white)
                        .lineLimit(2).multilineTextAlignment(.center)
                }.padding(.horizontal, 40)
            }
            .ignoresSafeArea().allowsHitTesting(false)
            .task(id: playback.id) {
                guard let session = playback.videoAccount else { return }
                let image = await Artwork.nativeImage(for: playback.item, session: session,
                                                      backdrop: true, thumbnailWidth: 1920)
                if !Task.isCancelled { artwork = image }
            }
        }
    }
}

#if os(iOS)
/// One dock for the current decoder. Minimize/restore only changes its presentation.
struct BluefinMiniPlayer<Preview: View>: View {
    let title: String
    var subtitle: String? = nil
    let playing: Bool
    let restore: () -> Void
    let toggle: () -> Void
    let close: () -> Void
    var pictureInPicture: (() -> Void)? = nil
    var next: (() -> Void)? = nil
    var native = false
    var inline = false
    var busy = false
    @ViewBuilder var preview: () -> Preview
    @GestureState private var translation: CGSize = .zero
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    private var height: CGFloat {
        #if BLUEFIN_GPUI_FIRST || BLUEFIN_ROOMS
        native ? 48 : RoomLayout.shared.height
        #else
        native ? 48 : 62
        #endif
    }

    var body: some View {
        HStack(spacing: 0) {
            Button(action: restore) {
                HStack(spacing: 8) {
                    preview().clipShape(RoundedRectangle(cornerRadius: 9)).allowsHitTesting(false)
                    VStack(alignment: .leading, spacing: 1) {
                        Text(title).font(.system(size: 14, weight: .semibold))
                        if let subtitle, !subtitle.isEmpty {
                            Text(subtitle).font(.caption).opacity(0.8)
                        }
                    }.lineLimit(1).frame(maxWidth: .infinity, alignment: .leading)
                }.frame(maxHeight: .infinity).contentShape(Rectangle())
            }
            .accessibilityLabel(subtitle == nil ? "Restore player" : "Now playing, " + title)
            .accessibilityIdentifier(subtitle == nil ? "mini-restore" : "expandMusicPlayer")
            if let pictureInPicture {
                Button("PiP", action: pictureInPicture)
                    .font(.system(size: 14)).frame(width: 44, height: 44)
                    .accessibilityLabel("Picture in Picture")
            }
            control(playing ? "pause.fill" : "play.fill", playing ? "Pause" : "Play", toggle)
                .disabled(busy).accessibilityIdentifier("room-play")
            if !inline {
                if let next { control("forward.fill", "Next track", next).disabled(busy) }
                control("xmark", "Close player", close).accessibilityIdentifier("room-close")
            }
        }
        .buttonStyle(.plain).foregroundStyle(native ? Color.primary : Color.white)
        .padding(.horizontal, inline ? 2 : 8)
        .frame(height: height)
        .background { if !native { Color.clear.cinemaGlass(height / 2) } }
        .accessibilityElement(children: .contain).accessibilityIdentifier("bluefinMiniPlayer")
        .offset(reduceMotion || native ? .zero : translation)
        .simultaneousGesture(DragGesture(minimumDistance: 8, coordinateSpace: .global)
            .updating($translation) { drag, offset, _ in offset = drag.translation }
            .onEnded { drag in
                let d = drag.translation
                if d.height < -34 && -d.height > abs(d.width) { restore() }
                else if abs(d.width) > max(34, abs(d.height)),
                        (d.width < 0 && drag.location.x < 22 ||
                         d.width > 0 && drag.location.x > UIScreen.main.bounds.width - 22) {
                    pictureInPicture?()
                }
            })
    }

    private func control(_ icon: String, _ label: String, _ action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: icon).font(.system(size: 18, weight: .semibold))
                .frame(width: 44, height: 44).contentShape(Rectangle())
        }.accessibilityLabel(label)
    }
}
#endif

#if BLUEFIN_GPUI_FIRST || BLUEFIN_GPUI_TV || BLUEFIN_ROOMS
/// Rust builds this immutable description from the browser's room and
/// transport templates, including the real room order and GPUI mini metrics.
struct RoomLayout: Decodable {
    let outputs, transport, toolbar, view, lighting: [String]
    let rooms, interiors: [Int]
    let fixtures: [[String]]
    let height, maxWidth, clearance, previewWidth, previewHeight: CGFloat
    let hues: UInt32

    static let shared: RoomLayout = {
        let data = bluefin_room_layout()
        // Both sides of this ABI are linked into the same signed binary.
        return try! JSONDecoder().decode(Self.self, from: Data(bytes: data.bytes, count: data.len))
    }()
    static func name(_ kind: Int) -> String {
        let name = bluefin_room_label(UInt32(kind))
        return String(decoding: UnsafeBufferPointer(start: name.bytes, count: name.len), as: UTF8.self)
    }
}

enum PlayerRoomMode: String, CaseIterable {
    case on, off, auto

    var key: String { "mode-" + rawValue }

    // Auto keeps dynamic metadata on the native path. Rooms On can also
    // use extended linear light when the decoder and display support it.
    func prefersFlat(constrained: Bool, nativeHDR: Bool) -> Bool {
        self == .off || (self == .auto && (constrained || nativeHDR))
    }

    #if os(tvOS)
    static let preferenceKey = "bluefin.gpui.publicPreferences.v1"
    #else
    static let preferenceKey = "bluefin.sharedUI.bluefin.gpui.rooms"
    #endif

    static func current(in defaults: UserDefaults = .standard) -> Self {
        #if os(tvOS)
        struct Preferences: Decodable { let gpui_rooms: String? }
        let raw = defaults.data(forKey: preferenceKey)
            .flatMap { try? JSONDecoder().decode(Preferences.self, from: $0) }?.gpui_rooms
        #else
        let raw = defaults.string(forKey: preferenceKey)
        #endif
        return Self(rawValue: raw ?? "") ?? .auto
    }

    func save(in defaults: UserDefaults = .standard) -> Bool {
        #if os(tvOS)
        var settings = [String: Any]()
        if let data = defaults.data(forKey: Self.preferenceKey) {
            guard let existing = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else { return false }
            settings = existing
        }
        settings["gpui_rooms"] = rawValue
        guard let data = try? JSONSerialization.data(withJSONObject: settings) else { return false }
        defaults.set(data, forKey: Self.preferenceKey)
        #else
        defaults.set(rawValue, forKey: Self.preferenceKey)
        #endif
        return true
    }
}

/// The player, timeline, captions and camera live above both presentation
/// branches. Compact playback has no Metal view, renderer or display link.
struct RoomPlayer: View {
    let player: AVPlayer
    let playback: PlaybackController?
    let movie: Bool
    let streamTitle: String
    @StateObject private var guide = PlaybackGuide()
    @AppStorage(PlayerEpisodes.autoplayKey) private var nextAutomatically = true
    @AppStorage(PlayerJumpDirection.backwardKey) private var jumpBackward = "10"
    @AppStorage(PlayerJumpDirection.forwardKey) private var jumpForward = "10"
    @State private var editingJump: PlayerJumpDirection?
    @State private var jumpDraft = ""
    @State private var jumpPress = PlayerJumpPress()
    @State private var jumpHold: Task<Void, Never>?
    @State private var docked = false
    let close: () -> Void
    var minimize: (() -> Void)?
    var compact = false
    @Environment(\.accessibilityReduceMotion) private var reduced
    @State private var roomRate: Double?
    @State private var extendedFailed = false
    private var extendedRoom: Bool {
        !extendedFailed && RoomVideoConfiguration.supportsExtendedVideo(
            nativeHDR: playback?.prefersNativeHDR == true,
            lowPower: ProcessInfo.processInfo.isLowPowerModeEnabled)
    }
    @State private var options: RoomSettings
    @State private var bulbIndex = 0
    private var lamps: [String] { layout.fixtures[options.interior] }
    private struct Group: Codable {
        var room: Int
        var name: String
        var members: Set<Int>
    }
    @AppStorage("bluefin.room.groups.v1") private var savedGroups = Data()
    @State private var editingLights = false
    // The visible list and Siri Remote focus order both come from menuRows.
    // Use the originating action as the return target for every nested list.
    @State private var detail = ""
    private var pickingLights: Bool { detail == "choose-light" }
    private var lightOptions: Bool { detail == "light-options" }
    @State private var groupReturnSelection: Int?
    @State private var groupName = ""
    @State private var members = Set<Int>()
    @State private var resumeAfterPower = false
    private var groups: [Group] { (try? JSONDecoder().decode([Group].self, from: savedGroups)) ?? [] }
    private var localGroups: [Group] { groups.filter { $0.room == options.interior } }
    private var choices: [String] { ["All lights"] + lamps + localGroups.map(\.name) }
    private var groupIndex: Int { bulbIndex - 1 - lamps.count }
    private var affected: Set<Int> {
        if localGroups.indices.contains(groupIndex) { return localGroups[groupIndex].members }
        return bulbIndex > 0 && bulbIndex <= lamps.count ? [bulbIndex - 1] : Set(lamps.indices)
    }
    private var selectedLamp: Int { affected.filter { lamps.indices.contains($0) }.min() ?? 0 }
    private var bulb: RoomBulb { options.lamps[options.interior][selectedLamp] }
    // Apply a group change to each fixture independently, retaining its own
    // last nonzero brightness and color when switching the group off and on.
    private func updateLights(_ change: (inout RoomBulb) -> Void) {
        let interior = options.interior, chosen = affected
        var next = options.lamps[interior]
        for i in next.indices {
            if chosen.contains(i) { change(&next[i]) }
            else if options.light < 0 { next[i].setPower(false) }
        }
        options.lamps[interior] = next
        if options.light <= 0 { options.light = 1 }
    }

    private var lightLevel: Int {
        guard options.light > 0 else { return 0 }
        let fixtures = options.lamps[options.interior]
        return affected.compactMap { fixtures.indices.contains($0) ? fixtures[$0].brightness : nil }.max() ?? 0
    }
    private var lightsOn: Bool { lightLevel > 0 }
    private static let swatches: [(name: String, rgb: UInt32)] = [
        ("Amber", 0xff9b40), ("Red", 0xff4242), ("Pink", 0xff67ba), ("Violet", 0xb079ff),
        ("Blue", 0x517aff), ("Aqua", 0x3ed5ff), ("Green", 0x4de589)
    ]
    private static let channels = ["Red", "Green", "Blue"]
    private func setColor(_ rgb: UInt32) {
        updateLights { $0.rgb = rgb; $0.kelvin = 0; $0.setPower(true) }
    }
    private func adjustLight(_ key: String, by direction: Int) {
        switch key {
        case "brightness":
            let value = min(100, max(0, lightLevel + 5 * direction))
            updateLights { $0.brightness = value }
        case "temperature":
            let value = min(9000, max(1800, (bulb.kelvin == 0 ? 2700 : bulb.kelvin) + 100 * direction))
            updateLights { $0.rgb = nil; $0.kelvin = value; $0.setPower(true) }
        case "glow": options.gain += 0.05 * Float(direction)
        default:
            guard let i = Self.channels.firstIndex(of: key) else { return }
            let shift = (2 - i) * 8
            let rgb = bulb.rgb ?? 0xffae67
            let value = min(255, max(0, Int((rgb >> shift) & 255) + direction * 17))
            setColor((rgb & ~(UInt32(255) << shift)) | (UInt32(value) << shift))
        }
    }

    private func editGroup(_ existing: Bool) {
        groupReturnSelection = bulbIndex
        if existing && localGroups.indices.contains(groupIndex) {
            let entry = localGroups[groupIndex]
            groupName = entry.name
            members = entry.members
        } else {
            bulbIndex = 0
            groupName = ""
            members = []
        }
        editingLights = true
    }
    private func cancelGroupEdit() {
        if let previous = groupReturnSelection { bulbIndex = min(previous, choices.count - 1) }
        groupReturnSelection = nil
        detail = television ? "choose-light" : ""
        focus = television ? "fixture-\(bulbIndex)" : "bulb-power"
        editingLights = false
    }
    private func storeGroup(_ removing: Bool) {
        var list = localGroups
        let entry = Group(room: options.interior, name: groupName.trimmingCharacters(in: .whitespacesAndNewlines), members: members)
        if list.indices.contains(groupIndex) {
            if removing { list.remove(at: groupIndex); bulbIndex = 0 }
            else { list[groupIndex] = entry }
        } else {
            list.append(entry)
            bulbIndex = lamps.count + list.count
        }
        if let data = try? JSONEncoder().encode(groups.filter { $0.room != options.interior } + list) { savedGroups = data }
        groupReturnSelection = nil
        detail = television ? "choose-light" : ""
        focus = television ? "fixture-\(bulbIndex)" : "bulb-power"
        editingLights = false
    }
    private var groupForm: some View {
        let name = groupName.trimmingCharacters(in: .whitespacesAndNewlines)
        let duplicate = ["Add group", "Add group…"].contains { name.caseInsensitiveCompare($0) == .orderedSame } || choices.enumerated().contains {
            (groupIndex < 0 || $0.offset != bulbIndex) && $0.element.caseInsensitiveCompare(name) == .orderedSame
        }
        return VStack {
            TextField("Group name", text: $groupName).padding().accessibilityIdentifier("room-group-name")
            List(lamps.indices, id: \.self) { i in
                Button {
                    if !members.insert(i).inserted { members.remove(i) }
                } label: {
                    HStack { Text(lamps[i]); Spacer(); if members.contains(i) { Image(systemName: "checkmark") } }
                }
            }
            HStack {
                Button("Cancel", action: cancelGroupEdit).accessibilityIdentifier("room-group-cancel")
                if localGroups.indices.contains(groupIndex) {
                    Button("Delete", role: .destructive) { storeGroup(true) }
                }
                Button("Save group") { storeGroup(false) }
                    .disabled(name.isEmpty || duplicate || name.count > 32 || members.isEmpty)
                    .accessibilityIdentifier("room-group-save")
            }.padding()
        }.padding()
    }


    @State private var native = false
    @State private var flat: Bool
    @State private var roomMode: PlayerRoomMode
    @State private var flatZoom = false
    @State private var resumeNative = false
    @State private var ready: Bool?
    @State private var visible = true
    @State private var panel = "playback"
    @State private var focus = "play"
    @State private var activity = 0
    @State private var selectHeld = false
    @State private var started = false
    @State private var playing = false
    @State private var position = 0.0
    @State private var duration = 0.0
    @State private var status: String?
    @State private var scrubbing = false
    @State private var marker: MediaSkipSegment?
    @State private var pressedMarker: MediaSkipSegment?
    @State private var automatic = true
    @State private var together = false
    @State private var explored = false
    @State private var expanded = false
    @State private var lastLight: Float = 1
    @StateObject private var captions = RoomCaptions()
    @StateObject private var output = RoomOutput()
    @GestureState private var pull: CGFloat = 0
    private let layout = RoomLayout.shared

    init(player: AVPlayer, playback: PlaybackController? = nil, movie: Bool, title: String = "", close: @escaping () -> Void,
         minimize: (() -> Void)? = nil, compact: Bool = false) {
        let mode = PlayerRoomMode.current()
        _roomMode = State(initialValue: mode)
        _flat = State(initialValue: mode.prefersFlat(constrained: RoomPolicy.shared.constrained,
                                                     nativeHDR: playback?.prefersNativeHDR == true))
        self.player = player
        self.playback = playback
        self.movie = movie
        self.streamTitle = title
        self.close = close
        self.minimize = minimize
        self.compact = compact
        #if os(tvOS)
        _visible = State(initialValue: false)
        #endif
        _options = State(initialValue: RoomSettings(kind: movie ? 10 : 0))
    }
    private var television: Bool {
        #if os(tvOS)
        true
        #else
        false
        #endif
    }
    private func seek(_ seconds: Double) {
        guard duration > 0 else { return }
        let target = min(duration, max(0, seconds))
        if let playback { playback.seek(seconds: target) }
        else { player.seek(to: CMTime(seconds: target, preferredTimescale: 600), toleranceBefore: .zero, toleranceAfter: .zero) }
        activity += 1
    }
    private func toggle() {
        if options.powerOff { options.powerOff = false; resumeAfterPower = false }
        if let playback { playback.toggle() }
        else if player.rate > 0 { player.pause() }
        else { player.play() }
        playing = player.rate > 0
        activity += 1
    }
    private func setRoomMode(_ mode: PlayerRoomMode) {
        let fullScreen = mode.prefersFlat(constrained: RoomPolicy.shared.constrained, nativeHDR: playback?.prefersNativeHDR == true)
        roomMode = mode
        if flat != fullScreen {
            flat = fullScreen
            ready = flat ? true : nil
            options.powerOff = false
            options.camera.buttonZoom = false
            roomRate = nil
        }
        if mode.save() {
            NotificationCenter.default.post(name: Notification.Name("BluefinPlayerRoomModeChanged"), object: mode.rawValue)
        } else {
            output.notice = "Couldn’t save the 3D room preference."
        }
    }
    private func open(_ next: String = "playback") {
        let previous = panel
        detail = ""
        panel = next == panel ? "playback" : next
        activity += 1
        visible = true
        switch panel {
        case "picture", "view": focus = roomMode.key
        case "lighting": focus = flat ? "mode-on" : "choose-light"
        case "remote":
            options.receiver = false
            options.walking = false
            center()
            focus = "tv-select"
        default: focus = roomTools.contains(previous) ? previous : "play"
        }
    }
    private func center() {
        options.centerCamera()
        options.fill = false
        options.rear = false
        options.step(0, reset: true)
        explored = false
        activity += 1
    }
    private func select(_ kind: Int, automatic: Bool = false) {
        if options.kind != kind { ready = nil; options.fit = 0 }
        self.automatic = automatic
        options.returning = false
        bulbIndex = 0
        options.kind = kind
        options.receiver = false
        center()
        panel = "playback"
        visible = false
    }
    private func collapse() {
        #if os(tvOS) && BLUEFIN_GPUI_TV
        let dock = RoomDock(player: player, title: playback?.item.displayTitle ?? streamTitle, output: output,
                            pip: outputs.contains("pip"), toggle: toggle, restore: restore, close: close)
        guard GPUITelevision.shared.showDock(dock) else { return }
        docked = true
        #else
        guard let minimize else { return }
        minimize()
        #endif
        panel = "playback"
        ready = nil
        visible = false
        expanded = false
    }
    private func restore() {
        options.returning = true
        ready = nil
        #if os(tvOS) && BLUEFIN_GPUI_TV
        docked = false
        #endif
        open()
        minimize?()
    }
    private var viewKeys: [String] {
        layout.view.filter { key in
            switch key {
            case "raster": return options.hasPictureFit
            case "receiver": return options.kind != 2
            case "lines", "curve": return options.kind == 0
            case "spin": return options.kind != 2
            case "skyline": return options.kind == 10
            case "vr", "ar": return false
            default: return true
            }
        } + (television ? (options.hasPictureFit ? ["wide", "zoom"] : ["zoom"]) : [])
    }
    private var outputs: [String] {
        layout.outputs.filter { key in
            switch key {
            case "expand": return true
            case "pip": return AVPictureInPictureController.isPictureInPictureSupported()
            case "airplay": return !television
            case "party": return playback != nil
            default: return false
            }
        }
    }
    private var toolbar: [String] {
        #if os(tvOS) && BLUEFIN_GPUI_TV
        roomTools + layout.toolbar.filter { !roomTools.contains($0) }
        #else
        layout.toolbar.map { $0 == "collapse" && minimize == nil ? "close" : $0 }
        #endif
    }
    private var transport: [String] {
        layout.transport.filter { duration > 0 || !["rewind","forward"].contains($0) }
    }
    private func run(_ key: String) {
        activity += 1
        switch key {
        case "play": toggle()
        case "rewind": seek(position - PlayerJumpDuration.seconds(jumpBackward))
        case "forward": seek(position + PlayerJumpDuration.seconds(jumpForward))
        case "cc": captions.toggle()
        case "room-immersion":
            expanded.toggle()
            if !expanded { options.fill = false }
            visible = false
        case "pip": output.toggle()
        case "party": together = true
        case "close": close()
        case "collapse", "minimize": collapse()
        case "picture", "lighting", "view", "remote": open(key)
        case "panel-back":
            if detail.isEmpty { open() }
            else {
                focus = detail
                detail = detail == "mix" ? "light-color" : ""
            }
        case "camera", "display", "activities", "light-options", "light-color", "mix":
            detail = key
            focus = menuRows.first?.first ?? "panel-back"
        case "mode-on", "mode-off", "mode-auto":
            if let mode = PlayerRoomMode(rawValue: String(key.dropFirst(5))) {
                setRoomMode(mode)
                focus = panel == "lighting" && !flat ? "choose-light" : key
            }
        case "native":
            setRoomMode(flat ? .on : .off)
            panel = "playback"
            focus = "play"
            visible = false
            options.powerOff = false
        case "system", "expand":
            resumeNative = player.rate > 0
            native = true
            visible = false
        case "match": select(movie ? 10 : 0, automatic: true)
        case "tv-power":
            if options.powerOff {
                options.powerOff = false
                if resumeAfterPower { player.play() }
            } else {
                resumeAfterPower = player.rate > 0
                player.pause()
                options.powerOff = true
            }
        case "tv-back": open()
        case "tv-select", "tv-play": if !options.powerOff { toggle() }
        case "tv-left": if !options.powerOff { seek(position - PlayerJumpDuration.seconds(jumpBackward)) }
        case "tv-right": if !options.powerOff { seek(position + PlayerJumpDuration.seconds(jumpForward)) }
        case "tv-up", "louder": player.volume = min(1, player.volume + 0.1)
        case "tv-down", "quieter": player.volume = max(0, player.volume - 0.1)
        case "group-edit": editGroup(true)
        case "raster": options.fit = (options.fit + 1) % 3
        case "spin": options.rear.toggle()
        case "lines": options.lines.toggle()
        case "curve": options.curve.toggle()
        case "far", "near": options.step(key == "near" ? 0.19 : -0.19); explored = true
        case "home", "center": center()
        case "wide":
            options.receiver = false
            options.walking = false
            center()
            options.camera.zoom = 0.42
            explored = true
        case "skyline": center(); options.camera.yaw = -0.83; explored = true; open()
        case "receiver", "walk":
            options.walking = false
            options.receiver = key == "receiver"
            center()
            panel = "playback"
            visible = false
        case "zoom-tv":
            if flat { flatZoom.toggle() }
            else {
                let fill = !options.fill
                options.receiver = false
                options.walking = false
                center()
                options.fill = fill
            }
        case "explore": options.receiver = false; options.walking.toggle(); center()
        case "zoom": options.camera.buttonZoom = true; visible = false
        case "power":
            if options.light > 0 { lastLight = options.light; options.light = 0 }
            else { options.light = lastLight }
        case "fade": options.light = options.light < 0 ? lastLight : -1
        case "dim", "bright":
            options.light = min(1, max(0, max(0,options.light) + (key == "dim" ? -0.2 : 0.2)))
            if options.light > 0 { lastLight = options.light }
        case "auto":
            options.autoWhite.toggle()
            if options.autoWhite && options.light <= 0 { options.light = lastLight }
        case "color":
            options.autoWhite = false
            options.hue = (options.hue + 1) % layout.hues
            options.light = max(0.2, options.light)
        case "choose-light":
            detail = key
            focus = "fixture-\(bulbIndex)"
        case "group-add": editGroup(false)
        case "bulb-power":
            let on = !lightsOn
            updateLights { $0.setPower(on) }
        case "bulb-reset": updateLights { $0 = RoomBulb() }
        case "brightness", "temperature", "glow", "Red", "Green", "Blue":
            adjustLight(key, by: 1)
        case _ where key.hasPrefix("fixture-"):
            if let i = Int(key.dropFirst(8)), choices.indices.contains(i) { bulbIndex = i }
            detail = ""
            focus = "bulb-power"
        case _ where key.hasPrefix("swatch-"):
            if let i = Int(key.dropFirst(7)), Self.swatches.indices.contains(i) { setColor(Self.swatches[i].rgb) }
        default:
            if key.hasPrefix("room-"), let kind = Int(key.dropFirst(5)), layout.rooms.contains(kind) { select(kind) }
        }
    }

    private var modeKeys: [String] { PlayerRoomMode.allCases.map(\.key) }
    private var menuRows: [[String]] {
        switch panel {
        case "picture":
            if flat { return [modeKeys] }
            return [modeKeys, ["match"]] + layout.rooms.map { ["room-\($0)"] }
        case "view":
            if flat { return [modeKeys, ["zoom-tv"]] }
            let position = ["far", "home", "near"].filter { viewKeys.contains($0) }
            let camera = ["spin", "wide", "zoom", "skyline"].filter { viewKeys.contains($0) }
            let effects = ["lines", "curve"].filter { viewKeys.contains($0) }
            let activities = ["walk", "receiver", "explore"].filter { viewKeys.contains($0) }
            switch detail {
            case "camera": return (position.isEmpty ? [] : [position]) + camera.map { [$0] }
            case "display": return effects.map { [$0] }
            case "activities": return activities.map { [$0] }
            default:
                var rows = [modeKeys, ["zoom-tv"]]
                if !position.isEmpty || !camera.isEmpty { rows.append(["camera"]) }
                if !activities.isEmpty { rows.append(["activities"]) }
                if !effects.isEmpty { rows.append(["display"]) }
                return rows
            }
        case "remote":
            var rows = [["tv-left", "tv-select", "tv-right"], ["quieter", "louder"]]
            if !flat {
                if options.hasPictureFit && !options.powerOff { rows.append(["raster"]) }
                rows.append(["tv-power"])
            }
            return rows
        case "lighting":
            if flat { return [modeKeys] }
            if !television {
                if pickingLights { return [] }
                if lightOptions { return [["fade"], ["bulb-reset"]] + (groupIndex >= 0 ? [["group-edit"]] : []) }
                return detail == "light-color" ? [] : [["bulb-power"]]
            }
            if lightOptions {
                var rows = [["fade"]]
                if options.kind != 2 { rows.append(["glow"]) }
                if groupIndex >= 0 { rows.append(["group-edit"]) }
                return rows + [["bulb-reset"]]
            }
            if pickingLights { return [["group-add"]] + choices.indices.map { ["fixture-\($0)"] } }
            if detail == "mix" { return Self.channels.map { [$0] } }
            if detail == "light-color" {
                return [["temperature"], Self.swatches.indices.map { "swatch-\($0)" }, ["mix"]]
            }
            return [["choose-light"], ["bulb-power"], ["brightness"], ["light-color"], ["light-options"]]
        default: return [transport]
        }
    }
    private func press(_ key: UIPress.PressType, down: Bool, cancelled: Bool) {
        #if os(tvOS)
        if key == .select {
            selectHeld = down && !cancelled
            if handleJumpPress(down, cancelled: cancelled) { return }
            if handleSkipPress(down, cancelled: cancelled) { return }
            if visible {
                if !down && !cancelled {
                    if panel == "playback" { pick(guide.menu.isEmpty ? focus : guide.cursor) }
                    else { run(focus) }
                }
                return
            }
            if flat {
                if !down && !cancelled {
                    if let key = quickKeys.first { pick(key) } else { open() }
                }
                return
            }
            if down { options.camera.beginSelect(); activity += 1; return }
            guard options.camera.endSelect(cancelled: cancelled) else { return }
            if options.camera.buttonZoom { options.camera.buttonZoom = false }
            else if let key = quickKeys.first { pick(key) }
            else { open() }
            return
        }
        guard down, !cancelled else { return }
        if key == .menu {
            if options.camera.buttonZoom { options.camera.buttonZoom = false }
            else if visible && !guide.menu.isEmpty { backDeck() }
            else if visible && panel != "playback" { run("panel-back") }
            else if visible { visible = false; panel = "playback"; scrubbing = false }
            else { close() }
        } else if key == .playPause { toggle() }
        else if visible && !options.camera.holding {
            if panel == "lighting", (key == .leftArrow || key == .rightArrow),
               ["brightness", "temperature", "glow"].contains(focus) || Self.channels.contains(focus) {
                adjustLight(focus, by: key == .leftArrow ? -1 : 1)
            } else { moveDeck(key) }
            activity += 1
        } else if flat {
            if key == .leftArrow || key == .rightArrow { seek(position + (key == .leftArrow ? -PlayerJumpDuration.seconds(jumpBackward) : PlayerJumpDuration.seconds(jumpForward))) }
            open()
        } else {
            options.camera.pan(key == .leftArrow ? -40 : key == .rightArrow ? 40 : 0,
                               key == .upArrow ? -40 : key == .downArrow ? 40 : 0, span: 510)
            explored = true
        }
        #endif
    }

    private func label(_ key: String) -> String {
        if key.hasPrefix("room-"), let k = Int(key.dropFirst(5)) { return RoomLayout.name(k) }
        switch key {
        case "play": return playing ? "Pause" : "Play"
        case "cc": return "Closed captions"
        case "rewind": return "Jump back " + (PlayerJumpDuration.normalized(jumpBackward) ?? "10") + " seconds"
        case "forward": return "Jump forward " + (PlayerJumpDuration.normalized(jumpForward) ?? "10") + " seconds"
        case "expand": return "Full screen"
        case "room-immersion": return expanded ? "Show room interface" : "Hide room interface"
        case "minimize": return "Minimize TV"
        case "collapse": return "Minimize to mini player"
        case "close": return "Close player"
        case "pip": return "Picture in Picture"
        case "party": return "Together"
        case "picture": return "Rooms"
        case "match": return "Match title"
        case "panel-back": return "Back"
        case "mode-on": return "On"
        case "mode-off": return "Off"
        case "mode-auto": return "Auto"
        case "camera": return "Camera position"
        case "display": return "Screen effects"
        case "activities": return "Room activities"
        case "light-options": return "Lighting options"
        case "light-color": return "Color and warmth"
        case "group-edit": return "Edit group"
        case "tv-power": return options.powerOff ? "Power on" : "Power off"
        case "tv-up", "louder": return "Volume +"
        case "tv-down", "quieter": return "Volume −"
        case "tv-select": return playing ? "Pause" : "Play"
        case "tv-back": return "Back"
        case "tv-left": return "−" + (PlayerJumpDuration.normalized(jumpBackward) ?? "10") + "s"
        case "tv-right": return "+" + (PlayerJumpDuration.normalized(jumpForward) ?? "10") + "s"
        case "raster": return "Aspect ratio · " + ["Original", "Zoom to fill", "Stretch to fill"][options.fit]
        case "spin": return options.rear ? "Face the TV" : "Look behind"
        case "lines": return "Scan lines"
        case "wide": return "Wide view"
        case "far": return "Step back"
        case "home", "center": return "Center"
        case "skyline": return "City view"
        case "near": return "Closer"
        case "receiver": return "Listen"
        case "zoom-tv": return flat ? (flatZoom ? "Reset zoom" : "Zoom to fill") : (options.fill ? "Show room" : "Fill with TV")
        case "walk": return "Watch"
        case "explore": return options.walking ? "Sit down" : "Explore"
        case "power": return "Room"
        case "fade": return options.light < 0 ? "Auto dim on" : "Auto dim off"
        case "auto": return "Auto white"
        case "dim": return "Dim room"
        case "bright": return "Brighten room"
        case "choose-light": return choices[min(bulbIndex, choices.count - 1)]
        case "bulb-power": return lightsOn ? "Turn off" : "Turn on"
        case "bulb-reset": return bulbIndex == 0 ? "Reset all lights" : "Reset light"
        case "mix": return "Custom color"
        case "group-add": return "Add group"
        case "native": return television ? "Full screen" : "Native"
        default: return key.capitalized
        }
    }
    private func symbol(_ key: String) -> String? {
        switch key {
        case "remote": return "av.remote"
        case "bulb-power": return "power"
        case "choose-light": return "lightbulb"
        case "fade": return "moon"
        case "bulb-reset": return "arrow.counterclockwise"
        case "group-add": return "plus"
        case "group-edit": return "pencil"
        case "mix": return "slider.horizontal.3"
        case "tv-power": return "power"
        case "panel-back": return "chevron.left"
        case "light-options": return "slider.horizontal.3"
        case "tv-select": return playing ? "pause.fill" : "play.fill"
        case "tv-left": return "gobackward"
        case "tv-right": return "goforward"
        case "quieter": return "speaker.wave.1"
        case "louder": return "speaker.wave.3"
        case "tv-up": return "chevron.up"
        case "tv-down": return "chevron.down"
        case "tv-back": return "arrow.uturn.backward"
        case "play": return playing ? "pause.fill" : "play.fill"
        case "rewind": return "gobackward"
        case "forward": return "goforward"
        case "expand": return "arrow.up.left.and.arrow.down.right"
        case "room-immersion": return expanded ? "arrow.down.right.and.arrow.up.left" : "arrow.up.left.and.arrow.down.right"
        case "picture": return "cube"
        case "lighting": return "lightbulb"
        case "collapse", "minimize": return "chevron.down"
        case "view": return "eye"
        case "native": return "play.rectangle"
        case "close": return "xmark"
        case "pip": return "pip.enter"
        case "party": return "person.2"
        case "dim": return "minus"
        case "bright": return "plus"
        default: return nil
        }
    }
    private func selected(_ key: String) -> Bool {
        switch key {
        case "cc": return captions.enabled
        case "room-immersion": return expanded
        case "power": return options.light > 0
        case "auto": return options.autoWhite
        case "fade": return options.light < 0
        case "bulb-power": return lightsOn
        case "match": return automatic
        case "mode-on", "mode-off", "mode-auto": return key == roomMode.key
        case "lines": return options.lines
        case "curve": return options.curve
        default: return key == panel || (!automatic && key == "room-\(options.kind)")
        }
    }
    #if os(tvOS)
    private func tvButton(_ key: String, titled: Bool) -> some View {
        let focused = focus == key
        let active = selected(key)
        let icon = symbol(key)
        let showText = titled || icon == nil || key == "quieter" || key == "louder"
        return HStack(spacing: 12) {
            if let icon {
                Image(systemName: icon).font(.system(size: showText ? 27 : 31, weight: .semibold))
            }
            if showText {
                Text(label(key)).lineLimit(1).minimumScaleFactor(0.78)
            }
            if key == "choose-light" { Image(systemName: "chevron.down").imageScale(.small) }
            if active && (key.hasPrefix("mode-") || panel == "picture") {
                Image(systemName: "checkmark").imageScale(.small)
            }
        }
        .font(playerControlFont).padding(.horizontal, 10)
        .frame(maxWidth: .infinity, minHeight: 72)
        .playerFocus(focused, active: active && !focused, quiet: true)
        .accessibilityElement(children: .combine).accessibilityLabel(label(key))
        .accessibilityIdentifier("room-" + key)
        .accessibilityAddTraits(active ? [.isButton, .isSelected] : .isButton)
    }

    private func lampChoice(_ index: Int) -> some View {
        let key = "fixture-\(index)"
        let selected = bulbIndex == index
        let group = index == 0 || index > lamps.count
        return HStack(spacing: 14) {
            Image(systemName: group ? "lightbulb.2" : "lightbulb").frame(width: 40)
            Text(choices[index]).lineLimit(1).minimumScaleFactor(0.8)
            Spacer()
            if selected { Image(systemName: "checkmark") }
        }.font(playerControlFont).padding(.horizontal, 22).frame(height: 72)
            .playerFocus(focus == key, quiet: true).id(key)
            .accessibilityElement(children: .combine).accessibilityIdentifier("room-" + key)
    }

    private var lightPicker: some View {
        VStack(spacing: 14) {
            ScrollViewReader { proxy in
                ScrollView {
                    VStack(spacing: 8) {
                        optionRow("group-add").id("group-add")
                        ForEach(choices.indices, id: \.self) { i in lampChoice(i) }
                    }
                }
                .frame(height: min(472, CGFloat(choices.count + 1) * 80))
                .onAppear { proxy.scrollTo(focus, anchor: .center) }
                .onChange(of: focus) { key in proxy.scrollTo(key) }
            }
        }
    }

    private func lightBar(_ key: String, title: String, value: String, fraction: Double, colors: [Color]) -> some View {
        let focused = key == focus
        return HStack(spacing: 20) {
            Text(title).frame(width: 186, alignment: .leading)
            GeometryReader { geo in
                let x = max(0, geo.size.width - 28) * CGFloat(fraction)
                ZStack(alignment: .leading) {
                    Capsule().fill(focused ? Color.black.opacity(0.16) : Color.white.opacity(0.22))
                    Capsule().fill(LinearGradient(colors: colors, startPoint: .leading, endPoint: .trailing))
                        .frame(width: colors.count == 1 ? x + 14 : geo.size.width)
                    Circle().fill(Color.white).frame(width: 28, height: 28)
                        .shadow(color: .black.opacity(0.45), radius: 3, y: 1).offset(x: x)
                }.frame(height: 16)
            }.frame(height: 16)
            Text(value).monospacedDigit().frame(width: 120, alignment: .trailing)
        }.font(playerControlFont).padding(.horizontal, 26).frame(height: 68)
            .playerFocus(focused, quiet: true).accessibilityElement(children: .ignore)
            .accessibilityLabel(title).accessibilityValue(value).accessibilityIdentifier("room-" + key)
            .accessibilityAdjustableAction { direction in adjustLight(key, by: direction == .increment ? 1 : -1) }
    }
    private func colorChip(_ i: Int) -> some View {
        let chip = Self.swatches[i]
        let rgb = chip.rgb
        let key = "swatch-\(i)"
        let color = Color(red: Double(rgb >> 16) / 255, green: Double((rgb >> 8) & 255) / 255, blue: Double(rgb & 255) / 255)
        return Circle().fill(color).frame(width: 46, height: 46)
            .overlay { if bulb.rgb == rgb { Image(systemName: "checkmark").font(playerControlFont).foregroundStyle(.white).shadow(radius: 2) } }
            .frame(maxWidth: .infinity, minHeight: 68).playerFocus(focus == key, quiet: true)
            .accessibilityLabel(chip.name).accessibilityIdentifier("room-" + key)
    }

    @ViewBuilder private var lightControls: some View {
        if pickingLights { lightPicker }
        else {
            ForEach(menuRows, id: \.self) { keys in
                switch keys.first {
                case "glow":
                    lightBar("glow", title: options.kind == 10 ? "Light strip" : "TV glow",
                             value: "\(Int((options.gain * 100).rounded()))%", fraction: Double(options.gain), colors: [accent])
                case "brightness":
                    lightBar("brightness", title: "Brightness", value: options.light < 0 ? "Auto" : "\(lightLevel)%",
                             fraction: Double(lightLevel) / 100, colors: [accent])
                case "temperature":
                    lightBar("temperature", title: "White tone", value: bulb.rgb != nil ? "Color" : (bulb.kelvin == 0 ? "Default" : "\(bulb.kelvin) K"),
                             fraction: Double((bulb.kelvin == 0 ? 2700 : bulb.kelvin) - 1800) / 7200, colors: [.orange, .white, .cyan])
                case "swatch-0":
                    HStack(spacing: 10) { ForEach(Self.swatches.indices, id: \.self) { i in colorChip(i) } }
                default:
                    if let key = keys.first, let i = Self.channels.firstIndex(of: key) {
                        let value = Int(((bulb.rgb ?? 0xffae67) >> (8 * (2 - i))) & 255)
                        lightBar(key, title: key, value: String(value), fraction: Double(value) / 255,
                                 colors: [[Color.red, Color.green, Color.blue][i]])
                    } else { row(keys) }
                }
            }
        }
    }
    #endif

    private func button(_ key: String, titled: Bool = false) -> some View {
        #if os(tvOS)
        return tvButton(key, titled: titled)
        #else
        let focused = television && focus == key
        let active = selected(key)
        let disabled = (key == "cc" && !captions.available) || (key == "raster" && options.powerOff)
        let size: CGFloat = television ? 76 : 44
        let button = VStack(spacing: television ? 6 : 3) {
            if let icon = symbol(key) {
                Image(systemName: icon).font(.system(size: television ? 30 : (titled ? 17 : 20), weight: .medium))
            }
            if titled || symbol(key) == nil {
                Text(key == "cc" ? "CC" : label(key))
                    .font(.system(size: television ? 25 : (titled ? 12 : 13), weight: .semibold))
                    .lineLimit(1).minimumScaleFactor(0.7)
            }
        }
        .frame(maxWidth: .infinity, minHeight: size)
        .playerFocus(focused, active: active, quiet: true)
        .contentShape(Rectangle()).opacity(disabled ? 0.42 : 1)
        return Button { run(key) } label: { button }.buttonStyle(PlayerButtonStyle())
            .accessibilityLabel(label(key)).accessibilityIdentifier("room-" + key)
            .accessibilityAddTraits(active ? .isSelected : []).disabled(disabled)
        #endif
    }
    private var timeline: some View {
        HStack(spacing: 10) {
            Text(time(position))
            #if os(iOS)
            Slider(value: $position, in: 0...max(1,duration), onEditingChanged: { editing in
                scrubbing = editing
                if !editing { seek(position) }
            }).accessibilityLabel("Seek")
            #else
            ProgressView(value: min(duration, position), total: duration)
            #endif
            Text("−" + time(duration-position))
        }
        .padding(.horizontal, 10).font(.system(size: television ? 24 : 12, weight: .medium)).monospacedDigit()
    }
    #if os(iOS)
    private var screenLight: some View {
        HStack {
            Text(options.kind == 10 ? "Light strip brightness" : "TV glow")
            Slider(value: $options.gain, in: 0.01...1, step: 0.01).tint(accent).accessibilityLabel(options.kind == 10 ? "Light strip brightness" : "TV glow")
            Text("\(Int((options.gain*100).rounded()))%").monospacedDigit()
        }.padding(.horizontal, 10).font(.system(size: television ? 24 : 13, weight: .semibold))
    }
    private var lampEditor: some View {
        VStack(spacing: 12) {
            if detail.isEmpty {
                HStack {
                    Text("Lights")
                    Spacer()
                    Menu {
                        Button("Add group", systemImage: "plus") { run("group-add") }
                        ForEach(choices.indices, id: \.self) { i in
                            Button { run("fixture-\(i)") } label: {
                                if bulbIndex == i { Label(choices[i], systemImage: "checkmark") }
                                else { Text(choices[i]) }
                            }
                        }
                    } label: {
                        Label(choices[min(bulbIndex, choices.count - 1)], systemImage: "chevron.down")
                            .lineLimit(1)
                    }.tint(.white).accessibilityLabel("Lights and groups")
                }
                HStack {
                    Text("Brightness")
                    Slider(value: Binding(get: { Double(lightLevel) }, set: { v in
                        updateLights { $0.brightness = Int(v) }
                    }), in: 0...100, step: 1).tint(accent).accessibilityLabel("Brightness")
                    Text(options.light < 0 ? "Auto" : "\(lightLevel)%")
                }
            } else {
                ColorPicker("Light color", selection: Binding(get: {
                    let v = bulb.rgb ?? 0xffae67
                    return Color(red: Double(v >> 16)/255, green: Double((v >> 8) & 255)/255, blue: Double(v & 255)/255)
                }, set: { value in
                    var r: CGFloat = 0, g: CGFloat = 0, b: CGFloat = 0, alpha: CGFloat = 0
                    guard UIColor(value).getRed(&r, green: &g, blue: &b, alpha: &alpha) else { return }
                    func byte(_ c: CGFloat) -> UInt32 { UInt32((255*min(1,max(0,c))).rounded()) }
                    setColor((byte(r) << 16) | (byte(g) << 8) | byte(b))
                }), supportsOpacity: false)
                HStack {
                    Text("White tone")
                    Slider(value: Binding(get: { Double(bulb.kelvin == 0 ? 2700 : bulb.kelvin) }, set: { v in
                        updateLights { $0.kelvin = Int(v); $0.rgb = nil; $0.setPower(true) }
                    }), in: 1800...9000, step: 50).tint(accent).accessibilityLabel("White tone")
                    Text(bulb.kelvin > 0 ? "\(bulb.kelvin) K" : (bulb.rgb == nil ? "Room" : "Color"))
                }
            }
        }.font(.system(size: 15, weight: .medium)).monospacedDigit().padding(.horizontal, 14)
    }
    #endif
    private func rowIcon(_ key: String) -> String {
        switch key {
        case "camera": return "viewfinder"
        case "display": return "tv"
        case "activities": return "figure.walk"
        case "light-color": return "paintpalette"
        case "match": return "wand.and.stars"
        case "raster": return "aspectratio"
        case "zoom-tv", "zoom": return "arrow.up.left.and.arrow.down.right"
        case "wide": return "pano"
        case "spin": return "arrow.uturn.backward"
        case "lines": return "line.3.horizontal"
        case "curve": return "tv"
        case "receiver": return "hifispeaker"
        case "explore": return "figure.walk"
        case "walk": return "play.rectangle"
        case "skyline": return "building.2"
        default: return symbol(key) ?? "cube"
        }
    }
    private func optionRow(_ key: String) -> some View {
        let active = selected(key)
        let disclosure = ["camera", "display", "activities", "choose-light", "light-color", "light-options", "mix"].contains(key)
        let title = key == "choose-light" ? "Lights" : label(key)
        let content = HStack(spacing: television ? 20 : 12) {
            if !key.hasPrefix("room-") {
                Image(systemName: rowIcon(key)).frame(width: television ? 34 : 22)
            }
            Text(title).lineLimit(1).minimumScaleFactor(0.8)
            Spacer(minLength: 8)
            if key == "choose-light" { Text(label(key)).foregroundStyle(.white.opacity(0.8)).lineLimit(1) }
            if disclosure {
                Image(systemName: "chevron.right").imageScale(.small).opacity(0.75)
            } else if active && key != "bulb-power" && key != "fade" {
                Image(systemName: "checkmark")
            }
        }
        .font(television ? playerControlFont : .system(size: 16, weight: .medium))
        .padding(.horizontal, television ? 24 : 14)
        .frame(maxWidth: .infinity, minHeight: television ? 70 : 46)
        .playerFocus(television && focus == key, quiet: true)
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("room-" + key)
        .accessibilityAddTraits(active ? [.isButton, .isSelected] : .isButton)
        #if os(tvOS)
        return content
        #else
        return Button { run(key) } label: { content }.buttonStyle(PlayerButtonStyle())
        #endif
    }
    @ViewBuilder private func row(_ keys: [String]) -> some View {
        HStack(spacing: television ? 10 : 3) {
            ForEach(keys, id: \.self) { key in
                if keys.count == 1 && panel != "playback" {
                    optionRow(key)
                } else if panel == "playback" {
                    Spacer(minLength: 0)
                    button(key).frame(width: television ? 90 : 44)
                } else { button(key) }
            }
            if panel == "playback" { Spacer(minLength: 0) }
        }
    }
    @ViewBuilder private var selection: some View {
        if flat && panel == "lighting" {
            Text("Turn on 3D rooms to adjust lighting.").font(television ? playerControlFont : .subheadline)
        }
        ForEach(menuRows, id: \.self) { keys in
            if keys == modeKeys {
                HStack(spacing: television ? 28 : 12) {
                    Text("3D rooms").font(television ? playerControlFont : .subheadline.bold()).fixedSize()
                    row(keys)
                }.padding(.leading, television ? 20 : 8)
                    .background(.white.opacity(0.08), in: Capsule())
                if !flat || panel == "view" { Divider().background(.white.opacity(0.2)) }
            } else { row(keys) }
        }
        #if os(iOS)
        if panel == "lighting" && !flat {
            if pickingLights {
                optionRow("group-add")
                ForEach(choices.indices, id: \.self) { i in
                    Button { run("fixture-\(i)") } label: {
                        HStack {
                            Text(choices[i]); Spacer()
                            if bulbIndex == i { Image(systemName: "checkmark") }
                        }.padding(.horizontal, 14).frame(minHeight: 46)
                    }.buttonStyle(PlayerButtonStyle())
                }
            } else if lightOptions {
                if options.kind != 2 { screenLight }
            } else {
                lampEditor
                if detail.isEmpty {
                    optionRow("light-color")
                    optionRow("light-options")
                }
            }
        }
        #endif
    }
    private var panelHeader: some View {
        HStack(spacing: television ? 22 : 12) {
            button("panel-back").frame(width: television ? 70 : 44)
            Text(pickingLights ? "Lights and groups" : label(detail.isEmpty ? panel : detail))
                .font(.system(size: television ? 31 : 17, weight: .bold))
            Spacer()
            Text(flat ? "Full screen" : RoomLayout.name(options.kind))
                .font(.system(size: television ? 25 : 14, weight: .medium))
                .lineLimit(1).foregroundStyle(.white.opacity(0.85))
        }.padding(.trailing, television ? 20 : 10)
    }
    private func dock(height: CGFloat) -> some View {
        VStack(spacing: television ? 4 : 6) {
            panelHeader
            Divider().background(.white.opacity(0.18))
            #if os(tvOS)
            if panel == "lighting" && !flat { lightControls } else { selection }
            #else
            let ideal: CGFloat = panel == "lighting" && !flat ? (detail == "light-color" ? 104 : 262) : CGFloat(menuRows.count) * 50 + 8
            ScrollView { VStack(spacing: 4) { selection } }
                .frame(height: max(52, min(ideal, height - 130)))
            #endif
        }
        .padding(television ? 20 : 8)
        .frame(maxWidth: television ? 780 : 422)
        .roomGlass(radius: television ? 42 : 28)
        .accessibilityElement(children: .contain).accessibilityIdentifier("bluefinRoomControls")
    }
    private var header: some View {
        HStack(spacing: 8) {
            #if os(iOS)
            button(minimize == nil || ready == nil ? "close" : "minimize").frame(width: 46).roomGlass()
                .simultaneousGesture(DragGesture(minimumDistance: 8).updating($pull) { value, offset, _ in
                    offset = max(0, value.translation.height)
                }.onEnded { value in
                    if value.translation.height > 75 || value.translation.height > 30 && value.predictedEndTranslation.height > 145 {
                        collapse()
                    }
                })
            #endif
            if ready != nil {
                Spacer()
                if !outputs.isEmpty && panel == "playback" {
                    HStack(spacing: 2) {
                        ForEach(outputs, id: \.self) { key in
                            #if os(iOS)
                            if key == "airplay" { RoomRoutePicker().frame(width: 44, height: 44) }
                            else { button(key).frame(width: 44) }
                            #else
                            button(key).frame(width: 90)
                            #endif
                        }
                    }.padding(television ? 5 : 2).roomGlass(radius: television ? 44 : 28)
                }
            } else { Spacer() }
        }
    }
    private var controls: some View {
        GeometryReader { geo in
            VStack(spacing: 6) {
                if guide.menu.isEmpty { header }
                if guide.menu.isEmpty && !flat && geo.size.height > 420 && panel == "playback" && ready == true {
                    if explored {
                        button("center").frame(width: television ? 200 : 88).roomGlass()
                    } else if !television {
                        Text("Drag to look around · Pinch or scroll to zoom")
                            .font(.system(size: 12, weight: .medium)).lineLimit(1).minimumScaleFactor(0.75)
                            .padding(.horizontal, 14).padding(.vertical, 8).roomGlass().allowsHitTesting(false)
                    }
                }
                Spacer(minLength: 0)
                if let msg = status ?? output.notice { Text(msg).padding(10).roomGlass() }
                if ready != nil || status != nil || (visible && panel != "playback") {
                    if panel == "playback" {
                        if showsTransport(in: geo.size) { cinema(geo.size) }
                    } else {
                        dock(height: geo.size.height)
                            .frame(maxWidth: .infinity, alignment: geo.size.width > 640 ? .trailing : .center)
                    }
                }
            }.frame(width: geo.size.width, height: geo.size.height)
            if !guide.menu.isEmpty {
                showMenu(geo.size)
            }
        }
        .padding(television ? 38 : 9).foregroundStyle(.white).tint(.white)
    }


    #if os(iOS)
    private var mini: some View {
        BluefinMiniPlayer(title: playback?.item.displayTitle ?? RoomLayout.name(options.kind),
                          playing: playing, restore: restore,
                          toggle: { run("play") }, close: { run("close") },
                          pictureInPicture: outputs.contains("pip") ? { output.toggle() } : nil) {
            VideoPlane(output: output)
                .frame(width: layout.previewWidth, height: layout.previewHeight)
                .background(.black)
        }
        .overlay(alignment: .top) {
            if let msg = output.notice {
                Text(msg).font(.caption).padding(8).roomGlass().offset(y: -44)
            }
        }
    }
    #endif
    private var room: some View {
        ZStack {
            Color.black.ignoresSafeArea()
            if output.requested { VideoPlane(output: output).allowsHitTesting(false) }
            if flat {
                CinemaSurface(player: player, zoom: flatZoom, capture: !native && !together && !editingLights,
                              press: press, tap: { if visible { dismissControls() } else { open() } })
                    .ignoresSafeArea().onAppear { ready = true }
            } else {
            let extended = extendedRoom
            RoomSurface(player: player, settings: options, episode: !movie, extended: extended, ready: { success in
                // Retry only the surface. Keep the same item, timeline and audio.
                if !success && extended {
                    extendedFailed = true
                    ready = nil
                } else {
                    ready = success
                }
                activity += 1
            }, pan: { dx,dy,span in
                options.camera.pan(dx,dy,span:span)
                explored = true
                if visible { dismissControls() }
            }, menuOpen: television && visible, pinch: { options.camera.magnify($0); explored = true; if visible { dismissControls() } },
                tap: { hit in
                    switch hit {
                    case .movie where !options.powerOff && player.currentItem != nil:
                        run("expand")
                    case .switchSeat:
                        run(options.receiver ? "walk" : "receiver")
                    default:
                        if visible { dismissControls() } else { open() }
                    }
                },
                press: press, capture: !native && !together && !editingLights,
                seeking: { [weak playback] in playback?.seekTarget != nil },
                reportRate: guide.stats ? { roomRate = $0 } : nil).id(extended).ignoresSafeArea()
            }
            // Present the same live player in its seat during shader startup.
            // Unsupported textures can stay here without a second loading page.
            if !flat && ready != true && !native {
                RoomSeat(player: player, kind: options.kind, enlarged: options.fill, fit: options.fit)
                    .ignoresSafeArea().allowsHitTesting(false)
            }
            if let playback, !native {
                VideoOpening(playback: playback).id(playback.id)
            }
            if !flat && ready == true && captions.enabled && !captions.text.isEmpty && !native {
                Text(captions.text).multilineTextAlignment(.center).foregroundStyle(.white)
                    .padding(6).background(.black.opacity(0.75)).allowsHitTesting(false)
                    .frame(maxHeight: .infinity, alignment: .bottom)
                    .padding(.bottom, visible ? (television ? 330 : 170) : 24)
            }
            if guide.stats && guide.menu != "information" {
                summary.frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading).padding(40)
            }
            if !visible && ready != nil && status == nil && !quickKeys.isEmpty {
                prompts.padding(television ? 60 : 22).frame(maxHeight: .infinity, alignment: .bottom)
            }
            if playback?.recoveringVideo == true && playback?.started == true {
                ProgressView("Resuming playback…").padding(24).cinemaGlass(24)
            }
            if visible || status != nil {
                controls
                    .modifier(PlayerIdleFade(activity: activity, menu: panel != "playback" || !guide.menu.isEmpty,
                        blocked: ready == nil || editingLights || together || preventIdleDismissal,
                        dismiss: dismissControls))
                    .transition(.opacity)
            } else if options.camera.buttonZoom || options.camera.holding {
                Text("Zoom  \(options.camera.zoom, specifier: "%.1f")×").padding().roomGlass()
                    .foregroundStyle(.white).allowsHitTesting(false).frame(maxHeight: .infinity, alignment: .bottom).padding()
            }
        }
        .animation(reduced ? nil : .easeOut(duration: 0.22), value: visible)
        .offset(y: pull)
        .animation(reduced || pull > 0 ? nil : .spring(response: 0.28, dampingFraction: 0.9), value: pull)
        #if os(iOS)
        .persistentRoomImmersion(expanded)
        #else
        .onExitCommand { press(.menu, down: true, cancelled: false) }
        #endif
    }
    var body: some View {
        ZStack {
            #if os(iOS)
            if compact { mini } else { room.environment(\.colorScheme, .dark) }
            #else
            if docked { Color.clear } else { room.environment(\.colorScheme, .dark) }
            #endif
        }
        .onChange(of: compact || docked) { flat in
            if !flat && !output.requested { output.layer.player = nil }
        }
        .onAppear {
            #if DEBUG
            if ProcessInfo.processInfo.environment["BLUEFIN_ROOM_STATS"] == "1" { guide.stats = true }
            #endif
            options.reduced = reduced
            if !started {
                started = true
                if let playback { playback.videoPresentationDidAppear() } else { player.play() }
            }
            output.player = player
        }
        .onReceive(playback?.$activeSkipSegment.eraseToAnyPublisher() ?? Empty<MediaSkipSegment?, Never>().eraseToAnyPublisher()) { marker = $0 }
        .onChange(of: quickKeys) { keys in
            if (focus == "skip" || focus == "upnext") && !keys.contains(focus) { focus = "play" }
        }
        .task(id: ObjectIdentifier(player)) { await observePosition() }
        .task(id: ObjectIdentifier(player)) { await guide.connect(playback, player: player) }
        .onReceive(playback?.$failure.eraseToAnyPublisher() ?? Empty<String?, Never>().eraseToAnyPublisher()) { failure in
            status = failure
            if failure != nil { visible = true }
        }
        .onReceive(player.publisher(for: \.currentItem)) { captions.attach($0) }
        .onReceive(player.publisher(for: \.rate)) { playing = $0 > 0 }
        .onDisappear {
            // A full-screen AVKit presentation temporarily covers this view.
            if !native && !together { captions.attach(nil); output.stop() }
        }
        .onChange(of: panel == "remote" && visible) { options.remoteOpen = $0 }
        .sheet(isPresented: $editingLights, onDismiss: {
            if groupReturnSelection != nil { cancelGroupEdit() }
        }) { groupForm }
        .sheet(isPresented: $together) {
            if let playback {
                BluefinNavigation {
                    NativeRoomBrowser(createItem: playback.item)
                        .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Done") { together = false } } }
                }
            }
        }
        .modifier(PlayerJumpEditor(direction: $editingJump, draft: $jumpDraft, backward: $jumpBackward, forward: $jumpForward))
        .onChange(of: editingJump) { value in if value == nil { selectHeld = false; activity += 1 } }
        .onDisappear { jumpHold?.cancel(); _ = jumpPress.end(cancelled: true) }
        .fullScreenCover(isPresented: $native, onDismiss: {
            if resumeNative && player.rate == 0 {
                if let playback { playback.resume() } else { player.play() }
            } else if !resumeNative { player.pause() }
            captions.sync()
        }) { NativeRoomVideo(player: player, resume: $resumeNative).ignoresSafeArea() }
    }
}

#else
/// Apple builds without the optional Metal room library use the same deck,
/// controller, track selection, transport and episode guide on an AVPlayerLayer.
struct RoomPlayer: View {
    let player: AVPlayer
    let playback: PlaybackController?
    let movie: Bool
    let close: () -> Void
    @StateObject private var guide = PlaybackGuide()
    @AppStorage(PlayerEpisodes.autoplayKey) private var nextAutomatically = true
    @AppStorage(PlayerJumpDirection.backwardKey) private var jumpBackward = "10"
    @AppStorage(PlayerJumpDirection.forwardKey) private var jumpForward = "10"
    @State private var editingJump: PlayerJumpDirection?
    @State private var jumpDraft = ""
    @State private var jumpPress = PlayerJumpPress()
    @State private var jumpHold: Task<Void, Never>?
    @State private var flatZoom = false
    @State private var focus = "play"
    @State private var visible = true
    @State private var scrubbing = false
    @State private var marker: MediaSkipSegment?
    @State private var pressedMarker: MediaSkipSegment?
    @State private var position = 0.0
    @State private var duration = 0.0
    @State private var activity = 0
    @State private var selectHeld = false
    @State private var native = false
    @State private var resumeNative = false
    @State private var playing = false
    @State private var status: String?
    @StateObject private var captions = RoomCaptions()
    private let outputs: [String] = []
    private let flat = true, explored = false, streamTitle = ""
    private var television: Bool {
        #if os(tvOS)
        true
        #else
        false
        #endif
    }
    private func label(_ key: String) -> String {
        switch key {
        case "play": return playing ? "Pause" : "Play"
        case "rewind": return "Jump back " + (PlayerJumpDuration.normalized(jumpBackward) ?? "10") + " seconds"
        case "forward": return "Jump forward " + (PlayerJumpDuration.normalized(jumpForward) ?? "10") + " seconds"
        default: return key
        }
    }
    private func symbol(_ key: String) -> String? { key == "play" ? (playing ? "pause.fill" : "play.fill") : nil }
    private func seek(_ value: Double) { playback?.seek(seconds: min(duration, max(0, value))) }
    private func run(_ key: String) {
        switch key {
        case "play": playback?.toggle()
        case "rewind": seek(position - PlayerJumpDuration.seconds(jumpBackward))
        case "forward": seek(position + PlayerJumpDuration.seconds(jumpForward))
        case "zoom-tv": flatZoom.toggle()
        case "system": resumeNative = playing; native = true
        default: break
        }
    }
    private func press(_ key: UIPress.PressType, _ down: Bool, _ cancelled: Bool) {
        if key == .select { selectHeld = down && !cancelled }
        if key == .select && handleJumpPress(down, cancelled: cancelled) { return }
        if key == .select && handleSkipPress(down, cancelled: cancelled) { return }
        guard !cancelled else { return }
        activity += 1
        if key == .select {
            guard !down else { return }
            if visible { pick(guide.menu.isEmpty ? focus : guide.cursor) }
            else if let key = quickKeys.first { pick(key) }
            else { focus = "play"; visible = true }
        } else if down {
            if key == .playPause { run("play") }
            else if visible { moveDeck(key) }
            else {
                if key == .leftArrow || key == .rightArrow { seek(position + (key == .leftArrow ? -PlayerJumpDuration.seconds(jumpBackward) : PlayerJumpDuration.seconds(jumpForward))) }
                focus = "play"; visible = true
            }
        }
    }
    var body: some View {
        ZStack {
            Color.black.ignoresSafeArea()
            CinemaSurface(player: player, zoom: flatZoom, capture: !native, press: press, tap: {
                activity += 1
                if !guide.menu.isEmpty { backDeck() } else { visible.toggle() }
            }).ignoresSafeArea()
            if let playback, !native {
                VideoOpening(playback: playback).id(playback.id)
            }
            if guide.stats && guide.menu != "information" {
                summary.padding().frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            }
            if visible || status != nil {
                GeometryReader { geo in
                    VStack {
                        #if os(iOS)
                        if guide.menu.isEmpty {
                            HStack {
                                Button(action: close) { Image(systemName: "xmark").frame(width: 44, height: 44).cinemaGlass(22) }
                                    .accessibilityLabel("Close player")
                                Spacer()
                            }
                        }
                        #endif
                        Spacer()
                        if let status { Text(status).padding().cinemaGlass(18) }
                        if showsTransport(in: geo.size) { cinema(geo.size) }
                    }.frame(width: geo.size.width, height: geo.size.height)
                    if !guide.menu.isEmpty { showMenu(geo.size) }
                }.padding(television ? 38 : 9)
                    .modifier(PlayerIdleFade(activity: activity, menu: !guide.menu.isEmpty,
                        blocked: preventIdleDismissal, dismiss: dismissControls))
                    .transition(.opacity)
            } else if !quickKeys.isEmpty {
                prompts.padding().frame(maxHeight: .infinity, alignment: .bottom)
            }
        }
        .foregroundStyle(.white).tint(.white).environment(\.colorScheme, .dark)
        .onAppear {
            playback?.videoPresentationDidAppear()
        }
        .onReceive(player.publisher(for: \.rate)) { playing = $0 > 0 }
        .onReceive(playback?.$failure.eraseToAnyPublisher() ?? Empty<String?, Never>().eraseToAnyPublisher()) { status = $0 }
        .onReceive(playback?.$activeSkipSegment.eraseToAnyPublisher() ?? Empty<MediaSkipSegment?, Never>().eraseToAnyPublisher()) { marker = $0 }
        .onChange(of: quickKeys) { keys in
            if (focus == "skip" || focus == "upnext") && !keys.contains(focus) { focus = "play" }
        }
        .task(id: ObjectIdentifier(player)) { await observePosition() }
        .task(id: ObjectIdentifier(player)) { await guide.connect(playback, player: player) }
        #if os(tvOS)
        .onExitCommand {
            if !guide.menu.isEmpty { backDeck() }
            else if visible { visible = false }
            else { close() }
        }
        #endif
        .modifier(PlayerJumpEditor(direction: $editingJump, draft: $jumpDraft, backward: $jumpBackward, forward: $jumpForward))
        .onChange(of: editingJump) { value in if value == nil { selectHeld = false; activity += 1 } }
        .onDisappear { jumpHold?.cancel(); _ = jumpPress.end(cancelled: true) }
        .fullScreenCover(isPresented: $native) { NativeRoomVideo(player: player, resume: $resumeNative).ignoresSafeArea() }
    }
}
#endif

private extension RoomPlayer {
    var preventIdleDismissal: Bool {
        // On TV the scrubber stays selected between button presses. On a
        // touchscreen the slider owns a continuous drag until finger-up.
        native || status != nil || editingJump != nil || selectHeld || (!television && scrubbing)
    }

    func dismissControls() {
        visible = false
        scrubbing = false
        if !guide.menu.isEmpty { guide.show("") }
        #if BLUEFIN_GPUI_FIRST || BLUEFIN_GPUI_TV || BLUEFIN_ROOMS
        panel = "playback"
        detail = ""
        #endif
        focus = "play"
    }

    // The observer token must be removed from the exact AVPlayer that issued
    // it. SwiftUI can reuse view state across a retry or an episode transition.
    @MainActor func observePosition() async {
        let owner = player
        var observer: Any?
        let clock = AsyncStream<Void>(bufferingPolicy: .bufferingNewest(1)) { ticks in
            observer = owner.addPeriodicTimeObserver(forInterval: CMTime(value: 1, timescale: 4), queue: .main) { _ in
                ticks.yield(())
            }
        }
        defer { if let observer { owner.removeTimeObserver(observer) } }
        for await _ in clock {
            guard !Task.isCancelled else { break }
            let total = playback?.item.RunTimeTicks.map { Double($0) / 1e7 } ?? owner.currentItem?.duration.seconds ?? 0
            duration = total.isFinite ? max(0, total) : 0
            let current = playback?.seekTarget ?? playback?.lyricPositionSeconds ?? owner.currentTime().seconds
            if !scrubbing && current.isFinite { position = min(duration, max(0, current)) }
        }
    }

    private func time(_ seconds: Double) -> String {
        let s = Int(max(0,seconds))
        if s >= 3600 { return String(format:"%d:%02d:%02d", s / 3600, s / 60 % 60, s % 60) }
        return String(format:"%d:%02d",s / 60, s % 60)
    }

    var localVideo: Bool { playback?.roomControlID == nil }
    var episodeControls: Bool { localVideo && playback?.onEpisode != nil }
    var showNext: Bool {
        guard episodeControls, playback?.followingEpisode != nil else { return false }
        return (duration > 0 && duration - position <= 30) || playback?.activeSkipSegment?.kind == .outro
    }
    var quickKeys: [String] {
        guard localVideo, status == nil, playback?.recoveringVideo != true, playback?.seekTarget == nil else { return [] }
        if marker != nil { return ["skip"] }
        return showNext ? ["upnext"] : []
    }
    // The prompt can change between remote down and up. Never activate its replacement.
    func handleSkipPress(_ down: Bool, cancelled: Bool) -> Bool {
        if down {
            pressedMarker = (visible ? guide.menu.isEmpty && focus == "skip" : quickKeys.first == "skip") ? marker : nil
            return pressedMarker != nil
        }
        guard let pressedMarker else { return false }
        self.pressedMarker = nil
        if !cancelled { playback?.skip(pressedMarker); focus = "play"; activity += 1 }
        return true
    }
    var deckTransport: [String] { ["previous", "rewind", "play", "forward", "next"] }
    func transportEnabled(_ key: String) -> Bool {
        switch key {
        case "previous": return playback?.onPrevious != nil
        case "next": return playback?.onNext != nil
        case "rewind", "forward": return duration > 0
        default: return true
        }
    }
    func editJump(_ direction: PlayerJumpDirection) {
        activity += 1
        jumpDraft = PlayerJumpDuration.normalized(direction == .backward ? jumpBackward : jumpForward) ?? "10"
        editingJump = direction
    }
    func handleJumpPress(_ down: Bool, cancelled: Bool) -> Bool {
        if down {
            #if BLUEFIN_GPUI_FIRST || BLUEFIN_GPUI_TV || BLUEFIN_ROOMS
            guard panel == "playback" else { return false }
            #endif
            guard visible, guide.menu.isEmpty, let direction = PlayerJumpDirection(control: focus), transportEnabled(focus) else { return false }
            activity += 1
            let id = jumpPress.begin(direction)
            jumpHold?.cancel()
            jumpHold = Task { @MainActor in
                try? await Task.sleep(nanoseconds: 550_000_000)
                guard !Task.isCancelled, let direction = jumpPress.hold(id) else { return }
                editJump(direction)
            }
            return true
        }
        guard jumpPress.pending else { return false }
        jumpHold?.cancel(); jumpHold = nil
        if let direction = jumpPress.end(cancelled: cancelled) {
            run(direction == .backward ? "rewind" : "forward")
        }
        return true
    }
    var deckTools: [String] {
        var keys = ["subtitles", "audio"]
        if playback?.onFavorite != nil { keys.append("favorite") }
        if localVideo { keys.append("speed") }
        return keys + ["extras"]
    }
    // The visible strip, focus order and Back destination use the same room actions.
    var roomTools: [String] {
        #if BLUEFIN_GPUI_FIRST || BLUEFIN_GPUI_TV || BLUEFIN_ROOMS
        return layout.toolbar.filter { ["picture", "lighting", "remote", "view"].contains($0) }
        #else
        return []
        #endif
    }
    var moreKeys: [String] {
        var keys = [String]()
        if duration > 0 { keys.append("restart") }
        if episodeControls { keys.append("episodes") }
        if playback?.videoAccount != nil { keys.append("cast") }
        if localVideo && playback?.onVideoOptions != nil { keys.append("quality") }
        keys += ["zoom-tv", "information"]
        if episodeControls { keys.append("autoplay") }
        #if BLUEFIN_GPUI_FIRST || BLUEFIN_GPUI_TV || BLUEFIN_ROOMS
        let otherTools = toolbar.filter { $0 != "native" && !roomTools.contains($0) }
        // Older room libraries still provide Full Screen in transport.
        let fallback = outputs.contains("expand") ? [String]() : ["system"]
        return keys + ["native"] + otherTools + (flat ? [] : ["room-immersion"]) + fallback
        #else
        return keys + ["system"]
        #endif
    }
    var engineGroup: AVMediaSelectionGroup? { guide.menu == "audio" ? guide.audio : guide.captions }
    var optionKeys: [String] {
        switch guide.menu {
        case "extras": return moreKeys
        case "quality": return VideoQualityPreference.allCases.map { "quality-" + $0.rawValue }
        case "speed": return (playback?.supportedPresentationRates ?? [0.5, 1, 1.5, 2]).map { "speed-\($0)" }
        case "audio", "subtitles":
            let audio = guide.menu == "audio"
            var result = [audio ? "automaticAudio" : "off"]
            if let group = engineGroup { result += group.options.indices.map { "device-\($0)" } }
            if localVideo && playback?.onVideoOptions != nil {
                let streams = playback?.source?.MediaStreams ?? []
                for s in streams where s.Type == (audio ? "Audio" : "Subtitle") {
                    guard let n = s.Index, n >= 0, !result.contains("stream-\(n)") else { continue }
                    if engineGroup == nil || playback?.playMethod != "DirectPlay" || playback?.remux != nil || s.IsExternal == true {
                        result.append("stream-\(n)")
                    }
                }
            }
            return result
        case "information": return ["stats", "info-video", "info-audio", "info-file", "info-technical"]
        default: return []
        }
    }
    var cinemaRows: [[String]] {
        #if os(tvOS) && (BLUEFIN_GPUI_FIRST || BLUEFIN_GPUI_TV || BLUEFIN_ROOMS)
        if panel != "playback" {
            return [["panel-back"]] + menuRows
        }
        #endif
        switch guide.menu {
        case "episodes":
            return ([guide.seasons.map { "season-" + $0.Id }] + guide.episodes.map { ["episode-" + $0.Id] } +
                (guide.canLoadMore ? [["load-more"]] : [])).filter { !$0.isEmpty }
        case "cast": return [guide.credits.indices.map { "person-\($0)" }].filter { !$0.isEmpty }
        case "":
            let header = outputs + (explored && !flat ? ["center"] : [])
            let transport = deckTransport.filter { transportEnabled($0) } + (duration > 0 ? ["scrub"] : [])
            return [header, quickKeys, roomTools + deckTools, transport].filter { !$0.isEmpty }
        default: return optionKeys.map { [$0] }
        }
    }
    func openDeck(_ name: String) {
        guide.show(name)
        if name.isEmpty { focus = "extras"; return }
        guide.cursor = cinemaRows.first?.first ?? ""
        if name == "episodes", let item = playback?.item,
           let current = guide.episodes.first(where: { MediaItem.matchesID($0.Id, item.Id) }) {
            guide.cursor = "episode-" + current.Id
        }
    }
    func backDeck() {
        activity += 1
        switch guide.menu {
        case "episodes", "cast", "quality", "information":
            let previous = guide.menu
            openDeck("extras")
            guide.cursor = previous
        default:
            let previous = guide.menu
            openDeck("")
            focus = previous.isEmpty ? "play" : previous
        }
    }
    func moveDeck(_ key: UIPress.PressType) {
        let current = guide.menu.isEmpty ? focus : guide.cursor
        let rows = cinemaRows
        guard let r = rows.firstIndex(where: { $0.contains(current) }),
              let c = rows[r].firstIndex(of: current) else {
            if guide.menu.isEmpty {
                focus = rows.contains(where: { $0.contains("play") }) ? "play" : (rows.first?.first ?? "")
            } else { guide.cursor = rows.first?.first ?? "" }
            return
        }
        let horizontal = key == .leftArrow || key == .rightArrow
        let delta = key == .upArrow || key == .leftArrow ? -1 : 1
        if current == "scrub" && horizontal {
            if key == .leftArrow && !scrubbing { focus = deckTransport.last(where: { transportEnabled($0) }) ?? "play"; return }
            position = min(duration, max(0, position + (delta < 0 ? -PlayerJumpDuration.seconds(jumpBackward) : PlayerJumpDuration.seconds(jumpForward))))
            seek(position)
            return
        }
        let target: String
        if horizontal {
            target = rows[r][max(0, min(rows[r].count - 1, c + delta))]
        } else {
            scrubbing = false
            let row = rows[max(0, min(rows.count - 1, r + delta))]
            if guide.menu == "episodes", row.first?.hasPrefix("season-") == true, let id = guide.seasonID, row.contains("season-" + id) {
                target = "season-" + id
            } else { target = row[min(row.count - 1, c)] }
        }
        if guide.menu.isEmpty { focus = target } else { guide.cursor = target }
    }
    func pick(_ key: String) {
        guard transportEnabled(key) else { return }
        activity += 1
        switch key {
        case "extras", "audio", "subtitles", "speed", "episodes", "cast", "quality", "information": openDeck(key)
        case "previous": playback?.previousTrack()
        case "restart": seek(0)
        case "scrub": scrubbing.toggle()
        case "favorite": playback?.onFavorite?()
        case "skip": if let segment = marker { playback?.skip(segment); focus = "play" }
        case "upnext", "next": playback?.nextTrack()
        case "stats": guide.stats.toggle(); openDeck("")
        case "autoplay": nextAutomatically.toggle()
        case "load-more": guide.load(guide.seasonID, append: true)
        case _ where key.hasPrefix("season-"): guide.load(String(key.dropFirst(7)))
        case _ where key.hasPrefix("episode-"):
            if let episode = guide.episodes.first(where: { "episode-" + $0.Id == key }) {
                if episode.Id != playback?.item.Id { playback?.onEpisode?(episode, false) }
                openDeck("")
            }
        case _ where key.hasPrefix("person-"): guide.selectedCredit = Int(key.dropFirst(7))
        case _ where key.hasPrefix("speed-"):
            if let rate = Float(key.dropFirst(6)) {
                if let playback { playback.setPresentationRate(rate) }
                else { if #available(iOS 16, tvOS 16, *) { player.defaultRate = rate }; if playing { player.rate = rate } }
            }
            backDeck()
        case _ where key.hasPrefix("device-"):
            if let group = engineGroup, let n = Int(key.dropFirst(7)), group.options.indices.contains(n) {
                player.currentItem?.select(group.options[n], in: group)
                captions.sync()
            }
            backDeck()
        case "off", "automaticAudio":
            if let group = engineGroup, playback?.playMethod != "Transcode" {
                if key == "off" { player.currentItem?.select(nil, in: group); captions.sync() }
                else { player.currentItem?.selectMediaOptionAutomatically(in: group) }
                backDeck()
            } else { replan(key) }
        case _ where key.hasPrefix("quality-") || key.hasPrefix("stream-"): replan(key)
        default:
            if !guide.menu.isEmpty { openDeck("") }
            run(key)
        }
    }
    func replan(_ key: String) {
        if let playback, localVideo {
            var selection = playback.videoSelection
            selection.mediaSourceID = playback.selectedMediaSourceID
            if let quality = VideoQualityPreference(rawValue: String(key.dropFirst(8))) { selection.quality = quality }
            else if guide.menu == "audio" { selection.audioStreamIndex = Int(key.dropFirst(7)) }
            else { selection.subtitleStreamIndex = Int(key.dropFirst(7)) }
            if selection != playback.videoSelection { playback.onVideoOptions?(selection) }
        }
        openDeck("")
    }
    func deckTitle(_ key: String) -> String {
        switch key {
        case "audio": return "Audio"
        case "subtitles": return "Subtitles"
        case "favorite": return playback?.isFavorite == true ? "Remove favorite" : "Add favorite"
        case "speed": return "Playback speed"
        case "extras": return "More"
        case "previous": return "Skip back"
        case "rewind": return "Jump back " + (PlayerJumpDuration.normalized(jumpBackward) ?? "10") + " seconds"
        case "forward": return "Jump forward " + (PlayerJumpDuration.normalized(jumpForward) ?? "10") + " seconds"
        case "restart": return "Restart"
        case "next": return "Next episode"
        case "upnext": return "Next episode · " + (playback?.followingEpisode?.title ?? "")
        case "skip": return marker?.kind?.title ?? "Skip"
        case "episodes": return "Episodes"
        case "cast": return "Cast & Crew"
        case "quality": return "Quality"
        case "zoom-tv":
            #if BLUEFIN_GPUI_FIRST || BLUEFIN_GPUI_TV || BLUEFIN_ROOMS
            return (flat ? flatZoom : options.fill) ? "Reset zoom" : "Player Zoom Mode"
            #else
            return flatZoom ? "Reset zoom" : "Player Zoom Mode"
            #endif
        case "native": return flat ? "Turn on 3D rooms" : "Turn off 3D rooms"
        case "system": return "System controls"
        case "information": return "Playback Information"
        case "stats": return guide.stats ? "Hide Playback Stats" : "Show Playback Stats"
        case "autoplay": return "Play next episode automatically"
        case "automaticAudio": return "Automatic"
        case "off": return "Off"
        default:
            if key.hasPrefix("device-"), let n = Int(key.dropFirst(7)), let group = engineGroup, group.options.indices.contains(n) {
                return group.options[n].displayName + " · On device"
            }
            if key.hasPrefix("stream-"), let n = Int(key.dropFirst(7)), let track = playback?.source?.MediaStreams?.first(where: { $0.Index == n }) {
                return track.DisplayTitle ?? track.Title ?? track.Language ?? "Track \(n)"
            }
            if key.hasPrefix("speed-") { return String(key.dropFirst(6)) + "×" }
            if key.hasPrefix("quality-"), let value = VideoQualityPreference(rawValue: String(key.dropFirst(8))) { return value.title }
            return label(key)
        }
    }
    func deckIcon(_ key: String) -> String {
        switch key {
        case "previous", "restart": return "backward.end.fill"
        case "next": return "forward.end.fill"
        case "rewind": return "gobackward"
        case "forward": return "goforward"
        case "subtitles": return "captions.bubble"
        case "audio": return "speaker.wave.2"
        case "favorite": return playback?.isFavorite == true ? "heart.fill" : "heart"
        case "speed": return "speedometer"
        case "extras": return "ellipsis"
        case "system": return "play.rectangle.on.rectangle"
        case "episodes": return "rectangle.stack"
        case "cast": return "person.2"
        case "information": return "info.circle"
        case "quality": return "line.3.horizontal.decrease"
        case "autoplay": return "play.rectangle.on.rectangle"
        case "zoom-tv": return "arrow.up.left.and.arrow.down.right"
        default: return symbol(key) ?? "circle"
        }
    }
    func deckValue(_ key: String) -> String {
        guard let playback else { return "" }
        let choice = playback.videoSelection
        switch key {
        case "autoplay": return nextAutomatically ? "On" : "Off"
        case "quality": return choice.quality.title
        case "automaticAudio": return choice.audioStreamIndex == nil && engineGroup == nil ? "✓" : ""
        case "off": return choice.subtitleStreamIndex == nil && engineGroup.flatMap { player.currentItem?.currentMediaSelection.selectedMediaOption(in: $0) } == nil ? "✓" : ""
        default:
            if let group = engineGroup, let n = Int(key.dropFirst(7)), key.hasPrefix("device-"),
               group.options.indices.contains(n), player.currentItem?.currentMediaSelection.selectedMediaOption(in: group) == group.options[n] { return "✓" }
            let selected = guide.menu == "audio" ? choice.audioStreamIndex : choice.subtitleStreamIndex
            if key == "quality-" + choice.quality.rawValue || key == "speed-\(playback.presentationRate)" ||
                selected.map({ key == "stream-\($0)" }) == true { return "✓" }
            return ""
        }
    }
}

private extension RoomPlayer {
    var unit: CGFloat { television ? 78 : 44 }
    var toolSize: CGFloat { television ? 31 : 19 }
    var playerControlFont: Font { .system(size: 26, weight: .semibold) }
    var accent: Color { BluefinStyle.brand }
    @ViewBuilder func tapTarget<Content: View>(_ key: String, @ViewBuilder content: @escaping () -> Content) -> some View {
        #if os(tvOS)
        content().accessibilityElement(children: .combine).accessibilityIdentifier("player-" + key)
        #else
        if let direction = PlayerJumpDirection(control: key) {
            PlayerJumpButton(tap: { pick(key) }, edit: { editJump(direction) }) {
                content().contentShape(Rectangle())
            }.buttonStyle(PlayerButtonStyle())
                .accessibilityIdentifier("player-" + key)
        } else {
            Button { pick(key) } label: { content().contentShape(Rectangle()) }.buttonStyle(PlayerButtonStyle())
                .accessibilityIdentifier("player-" + key)
        }
        #endif
    }
    func toolStrip(_ keys: [String], titled: Bool = false) -> some View {
        HStack(spacing: 0) {
            ForEach(keys, id: \.self) { key in
                let active = guide.menu.isEmpty ? television && focus == key : guide.menu == key || key == "extras" && !deckTools.contains(guide.menu)
                tapTarget(key) {
                    HStack(spacing: 10) {
                        Image(systemName: deckIcon(key)).font(.system(size: toolSize, weight: .semibold))
                            .overlay {
                                if let direction = PlayerJumpDirection(control: key) {
                                    Text(PlayerJumpDuration.normalized(direction == .backward ? jumpBackward : jumpForward) ?? "10")
                                        .font(.system(size: television ? 12 : 8, weight: .bold)).lineLimit(1).minimumScaleFactor(0.4)
                                        .frame(width: television ? 24 : 17)
                                }
                            }
                        if titled {
                            Text(deckTitle(key)).font(playerControlFont).lineLimit(1)
                        }
                    }
                    .padding(.horizontal, titled ? 22 : 0)
                    .frame(width: titled ? nil : unit, height: unit)
                    .playerFocus(active, quiet: true)
                    .accessibilityLabel(deckTitle(key))
                }
                .disabled(!transportEnabled(key))
                .opacity(transportEnabled(key) ? 1 : 0.35)
                .overlay(alignment: .top) {
                    if !titled && active && guide.menu.isEmpty && deckTools.contains(key) {
                        Text(deckTitle(key)).font(playerControlFont).fixedSize()
                            .padding(.horizontal, 18).padding(.vertical, 10).cinemaGlass(28)
                            .offset(y: -68)
                    }
                }
            }
        }.padding(television ? 5 : 1).cinemaGlass(unit)
    }
    @ViewBuilder var seekStrip: some View {
        if duration > 0 {
            HStack(spacing: television ? 22 : 10) {
                Text(time(position))
                #if os(iOS)
                Slider(value: $position, in: 0...max(1, duration), onEditingChanged: { editing in
                    scrubbing = editing
                    if !editing { seek(position) }
                }).accessibilityLabel("Seek").tint(accent)
                #else
                GeometryReader { geo in
                    let x = geo.size.width * min(1, max(0, position / duration))
                    ZStack(alignment: .leading) {
                        Capsule().fill(Color.white.opacity(0.26))
                        Capsule().fill(accent).frame(width: x)
                        Circle().fill(.white).frame(width: 30, height: 30).offset(x: x - 15)
                    }.frame(height: geo.size.height)
                }.frame(height: focus == "scrub" ? 18 : 12)
                #endif
                Text(time(duration))
            }.monospacedDigit().font(television ? playerControlFont : .system(size: 13, weight: .semibold))
                .padding(.horizontal, television ? 32 : 13).frame(height: unit + (television ? 10 : 2))
                .cinemaGlass(unit).overlay(Capsule().strokeBorder(focus == "scrub" ? accent : .clear, lineWidth: 3))
        }
    }
    @ViewBuilder var identity: some View {
        let title = playback?.item.displayTitle ?? streamTitle
        VStack(alignment: .leading, spacing: television ? 10 : 3) {
            if let logo = guide.logo {
                Image(uiImage: logo).resizable().scaledToFit()
                    .frame(maxWidth: television ? 405 : 190, maxHeight: television ? 83 : 44, alignment: .leading)
            } else {
                Text(title).font(.system(size: television ? 41 : 19, weight: .bold)).lineLimit(1)
            }
            if let item = playback?.item, item.Type == "Episode" {
                Text(item.displaySubtitle).lineLimit(television ? 2 : 1).font(.system(size: television ? 26 : 15, weight: .semibold))
            }
            if duration > position {
                let end = Date().addingTimeInterval((duration - position) / Double(max(0.25, playback?.presentationRate ?? 1)))
                Text("Ends at \(end, style: .time)").font(.system(size: television ? 26 : 13, weight: .medium))
                    .foregroundStyle(.white.opacity(0.9))
            }
        }
        .foregroundStyle(.white)
        // Let the movie show through the artwork and between lines.
        // Both shadows follow the glyphs and alpha of the actual logo.
        .shadow(color: .black.opacity(0.92), radius: 1.5, y: 1)
        .shadow(color: .black.opacity(0.65), radius: television ? 8 : 4, y: 2)
    }
    var prompts: some View {
        HStack {
            Spacer()
            ForEach(quickKeys, id: \.self) { key in
                tapTarget(key) {
                    HStack(spacing: television ? 13 : 8) {
                        Text(deckTitle(key)).lineLimit(1)
                        Image(systemName: "forward.end.fill").imageScale(.small)
                    }
                        .font(television ? playerControlFont : .system(size: 15, weight: .semibold))
                        .padding(.horizontal, television ? 26 : 18).frame(height: television ? 60 : 44)
                        .fixedSize(horizontal: true, vertical: true)
                        .playerFocus(focus == key || !visible && quickKeys.first == key, quiet: true)
                        .cinemaGlass(32)
                }
            }
        }
    }
    func cinema(_ size: CGSize) -> some View {
        VStack(spacing: television ? 20 : 7) {
            if !quickKeys.isEmpty && guide.menu.isEmpty { prompts.padding(.bottom, television ? 38 : 0) }
            if size.width > 610 {
                HStack(alignment: .bottom, spacing: 16) {
                    identity
                    Spacer(minLength: 0)
                    if !roomTools.isEmpty { toolStrip(roomTools, titled: television).fixedSize() }
                    toolStrip(deckTools)
                }
                HStack(spacing: television ? 20 : 10) { toolStrip(deckTransport); seekStrip; if duration <= 0 { Spacer() } }
            } else {
                identity.frame(maxWidth: .infinity, alignment: .leading)
                seekStrip
                toolStrip(deckTransport)
                toolStrip(deckTools)
                #if os(iOS) && (BLUEFIN_GPUI_FIRST || BLUEFIN_ROOMS)
                if !roomTools.isEmpty {
                    HStack(spacing: 2) {
                        ForEach(roomTools, id: \.self) { key in button(key, titled: true) }
                    }.padding(4).cinemaGlass(26)
                }
                #endif
            }
        }.padding(television ? 22 : 2).frame(maxWidth: .infinity)
            .shadow(color: .black.opacity(0.65), radius: 5, y: 2)
            .accessibilityElement(children: .contain).accessibilityIdentifier("bluefinRoomControls")
    }
    @ViewBuilder var summary: some View {
        if let p = playback {
            HStack {
                Text(p.playMethod == "DirectPlay" ? "Direct Play" : "Server stream")
                #if BLUEFIN_GPUI_FIRST || BLUEFIN_GPUI_TV || BLUEFIN_ROOMS
                if !flat, playing, guide.stats, let roomRate {
                    Text("Room \(roomRate, specifier: "%.1f") fps")
                }
                #endif
                if let native = player.currentItem {
                    let current = player.currentTime()
                    let span = native.loadedTimeRanges.map { $0.timeRangeValue }.first { $0.containsTime(current) }
                    Text("Buffer \(max(0,(span?.end.seconds ?? 0) - current.seconds), specifier: "%.1f") s")
                    if let event = native.accessLog()?.events.last {
                        if event.observedBitrate > 0 { Text("\(event.observedBitrate / 1e6, specifier: "%.1f") Mbps") }
                        Text("\(event.numberOfStalls) stalls")
                    }
                }
            }.font(.system(size: television ? 22 : 12, weight: .medium)).monospacedDigit()
                .padding(14).cinemaGlass(18).allowsHitTesting(false)
        }
    }
    func info(_ name: String, _ value: String?) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 12) {
            Text(name).foregroundStyle(.white.opacity(0.8))
            Spacer()
            Text(value ?? "—").multilineTextAlignment(.trailing)
        }.font(.system(size: television ? 26 : 15, weight: .medium))
    }
    @ViewBuilder var details: some View {
        let source = playback?.source
        let video = source?.MediaStreams?.first { $0.Type == "Video" }
        let audio = playback?.audioSourceStream
        let size = player.currentItem?.presentationSize ?? .zero
        let direct = playback?.playMethod == "DirectPlay"
        let frame = video?.AverageFrameRate ?? video?.RealFrameRate
        let format = [video?.Codec?.uppercased(), video?.Profile].compactMap { $0 }.joined(separator: " ")
        VStack(alignment: .leading, spacing: television ? 12 : 6) {
            Text("Playback").bold()
            info("Play method", playback == nil ? "Native stream" : (direct ? (playback?.remux == nil ? "Direct Play" : "On-device remux") : "Server conversion"))
            if !direct, let playback {
                Text("The server is preparing compatible audio, video or packaging.").font(.caption)
                if let reason = playback.conversionReasons {
                    info("Why", reason.replacingOccurrences(of: "([a-z])([A-Z])", with: "$1 $2", options: .regularExpression))
                }
            }
            if size.width > 0 { info("Output", "\(Int(size.width)) × \(Int(size.height))") }
            info("Source bitrate", source?.Bitrate.map { String(format: "%.1f Mbps", Double($0)/1e6) })
            Text("Source video").bold().padding(.top, 10).id("info-video")
            if let w = video?.Width, let h = video?.Height { info("Resolution", "\(w) × \(h)") }
            info("Frame rate", frame.map { String(format: "%.3f fps", $0) })
            info("Format", format.isEmpty ? nil : format)
            info("Source range", video?.VideoRangeType ?? video?.VideoRange)
            #if BLUEFIN_GPUI_FIRST || BLUEFIN_GPUI_TV || BLUEFIN_ROOMS
            if !flat && playback?.sourceIsHDR == true {
                info("Presentation", ready != true ? "Room · System video" :
                        (extendedRoom ? "3D room · Extended range" : "3D room · SDR tone mapping"))
            }
            #endif
            Text("Audio").bold().padding(.top, 10).id("info-audio")
            info("Track", guide.audio.flatMap { player.currentItem?.currentMediaSelection.selectedMediaOption(in: $0)?.displayName } ?? audio?.DisplayTitle ?? audio?.Language)
            info("Source codec", audio?.Codec?.uppercased())
            info("On-device audio", playback?.remux?.audioDelivery)
            let channels = AVAudioSession.sharedInstance().outputNumberOfChannels
            if (1...8).contains(channels) { info("Output channels", String(channels)) }
            info("Source channels", audio?.Channels.map { $0 == 2 ? "Stereo" : String($0) })
            Text("File").bold().padding(.top, 10).id("info-file")
            info("Name", playback?.fileName ?? playback?.item.title ?? streamTitle)
            info("Container", source?.Container?.uppercased())
            info("Size", source?.Size.map { ByteCountFormatter.string(fromByteCount: $0, countStyle: .file) })
            Text("Technical").bold().padding(.top, 10).id("info-technical")
            info("Player", playback?.remux == nil ? "AVPlayer" : "AetherEngine · AVPlayer")
            summary
        }.padding(12)
    }
    // Translucent menus should reveal the film, never another button.
    // Keep the deck visible only when it has its own row below the menu.
    func showsTransport(in size: CGSize) -> Bool {
        guide.menu.isEmpty || (guide.menu != "episodes" && guide.menu != "information"
            && size.width > 610 && size.height > 455)
    }
    @ViewBuilder func showMenu(_ size: CGSize) -> some View {
        let infoPanel = guide.menu == "information"
        let large = infoPanel || guide.menu == "episodes"
        let gap: CGFloat = showsTransport(in: size) ? (television ? 236 : 146) : 0
        let available = max(145, size.height - gap)
        VStack(spacing: 0) {
            if guide.menu == "cast" { castStrip }
            else {
                VStack(alignment: .leading, spacing: television ? 18 : 8) {
                    HStack {
                        Text(guide.menu == "episodes" ? playback?.item.displayTitle ?? "Episodes" : deckTitle(guide.menu))
                            .font(.system(size: television ? 32 : 19, weight: .bold)).lineLimit(1)
                        Spacer()
                        #if os(iOS)
                        Button("Back") { backDeck() }.frame(minHeight: 44)
                        #endif
                    }.padding(.horizontal, 10)
                    if let text = guide.notice { Text(text).font(.callout).padding() }
                    if guide.menu == "episodes" { episodeList }
                    else if infoPanel {
                        tapTarget("stats") {
                            Text(deckTitle("stats")).padding(12)
                                .playerFocus(guide.cursor == "stats")
                        }
                        ScrollViewReader { proxy in
                            ScrollView { details.id("stats") }
                                .onChange(of: guide.cursor) { id in proxy.scrollTo(id, anchor: .top) }
                        }
                    } else { choiceList.frame(height: min(max(unit, available - (television ? 132 : 90)), CGFloat(optionKeys.count) * (unit + 4))) }
                }.font(television ? playerControlFont : .body).padding(television ? 26 : 12)
                    .frame(maxWidth: infoPanel ? 1250 : (large ? 910 : (television ? 635 : 390)), maxHeight: available)
                    .fixedSize(horizontal: false, vertical: !large)
                    .cinemaGlass(television ? 40 : 22)
            }
        }.frame(maxWidth: .infinity, maxHeight: .infinity, alignment: infoPanel || guide.menu == "cast" ? .center : .bottomTrailing)
            .padding(.bottom, gap)
    }
    var choiceList: some View {
        ScrollViewReader { proxy in
            ScrollView {
                VStack(spacing: 4) {
                    ForEach(optionKeys, id: \.self) { key in
                        let selected = television && guide.cursor == key
                        let value = deckValue(key)
                        tapTarget(key) {
                            HStack(spacing: 14) {
                                if guide.menu == "extras" { Image(systemName: deckIcon(key)).frame(width: toolSize) }
                                Text(deckTitle(key)).lineLimit(2).minimumScaleFactor(0.75)
                                Spacer()
                                Text(value).opacity(selected ? 1 : 0.9)
                            }.font(television ? playerControlFont : .system(size: 16, weight: .semibold))
                                .padding(.horizontal, television ? 24 : 16).frame(minHeight: unit)
                                .playerFocus(selected, active: value == "✓", quiet: true)
                        }.id(key)
                    }
                }
            }.onChange(of: guide.cursor) { key in proxy.scrollTo(key) }
        }
    }
}

private extension RoomPlayer {
    @ViewBuilder var episodeList: some View {
        ScrollViewReader { proxy in
            ScrollView(.horizontal, showsIndicators: false) {
                HStack {
                    ForEach(guide.seasons, id: \.Id) { season in
                        let key = "season-" + season.Id
                        let active = television && guide.cursor == key
                        tapTarget(key) {
                            Text(season.title).font(television ? playerControlFont : .system(size: 15, weight: .semibold))
                                .padding(.horizontal, 20).frame(minHeight: television ? 66 : 44)
                                .playerFocus(active, active: guide.seasonID == season.Id)
                        }.id(key)
                    }
                }
            }.background(.white.opacity(0.08), in: Capsule())
                .onChange(of: guide.seasonID) { id in if let id { proxy.scrollTo("season-" + id, anchor: .center) } }
                .onChange(of: guide.cursor) { key in if key.hasPrefix("season-") { proxy.scrollTo(key) } }
                .onAppear { if let id = guide.seasonID { proxy.scrollTo("season-" + id, anchor: .center) } }
        }
        ScrollViewReader { proxy in
            ScrollView {
                LazyVStack(spacing: 10) {
                    ForEach(guide.episodes, id: \.Id) { row in
                        let key = "episode-" + row.Id
                        tapTarget(key) { episodeRow(row, guide.cursor == key && television) }.id(row.Id)
                    }
                    if guide.canLoadMore {
                        tapTarget("load-more") {
                            Text("More episodes").padding().playerFocus(guide.cursor == "load-more", quiet: true)
                        }.id("load-more")
                    }
                }
            }.task(id: guide.cursor) {
                // A lazy row needs the same ID as its ForEach even when it
                // starts outside the viewport. Wait for the episode page to lay out.
                let key = guide.cursor
                guard key.hasPrefix("episode-") || key == "load-more" else { return }
                await Task.yield()
                guard !Task.isCancelled else { return }
                let row = key == "load-more" ? key : String(key.dropFirst("episode-".count))
                proxy.scrollTo(row, anchor: .center)
            }
        }
    }
    func episodeRow(_ row: MediaItem, _ selected: Bool) -> some View {
        let current = playback.map { MediaItem.matchesID($0.item.Id, row.Id) } ?? false
        let watched = row.UserData?.Played == true
        let fraction = current ? position / max(1,duration) : Double(row.resumeTicks) / Double(max(1,row.RunTimeTicks ?? 1))
        return HStack(spacing: television ? 22 : 10) {
            PlaybackImage(item: row, session: playback?.videoAccount)
                .frame(width: television ? 262 : 114, height: television ? 148 : 65)
                .clipShape(RoundedRectangle(cornerRadius: 12))
                .overlay(alignment: .topTrailing) {
                    if watched { Image(systemName: "checkmark.circle.fill").symbolRenderingMode(.palette).foregroundStyle(.white, accent).shadow(radius: 3).padding(6) }
                }.overlay(alignment: .bottom) {
                    if !watched && fraction > 0 { ProgressView(value: min(1, fraction)).tint(accent).background(BluefinStyle.deepNavy.opacity(0.82), in: Capsule()).padding(7) }
                }
            VStack(alignment: .leading, spacing: 5) {
                if let s = row.ParentIndexNumber, let e = row.IndexNumber {
                    Text("Season \(s) · Episode \(e)").font(.system(size: television ? 23 : 12)).opacity(0.9)
                }
                Text(row.title).font(.system(size: television ? 28 : 15, weight: .bold)).lineLimit(2)
                if let description = row.Overview {
                    Text(description).font(.system(size: television ? 21 : 12)).lineLimit(television ? 3 : 2).opacity(selected ? 1 : 0.9)
                }
            }.frame(maxWidth: .infinity, alignment: .leading).multilineTextAlignment(.leading)
        }.padding(television ? 15 : 8)
            .background(selected ? PlayerPalette.focus : current ? PlayerPalette.selected : Color.white.opacity(0.06), in: RoundedRectangle(cornerRadius: 20))
            .overlay(RoundedRectangle(cornerRadius: 20).strokeBorder(selected ? PlayerPalette.edge : .clear, lineWidth: 1.5))
    }
    var castStrip: some View {
        VStack(alignment: .leading) {
            HStack {
                Text("Cast & Crew").bold()
                Spacer()
                #if os(iOS)
                Button("Back") { backDeck() }.frame(minHeight: 44)
                #endif
            }
            if let notice = guide.notice { Text(notice).font(.callout) }
            ScrollViewReader { proxy in
                ScrollView(.horizontal, showsIndicators: false) {
                    LazyHStack(alignment: .top, spacing: television ? 28 : 12) {
                        ForEach(guide.credits.indices, id: \.self) { i in
                            let person = guide.credits[i]
                            let key = "person-\(i)"
                            let width: CGFloat = television ? 243 : 116
                            tapTarget(key) {
                                VStack(alignment: .leading, spacing: 6) {
                                    ZStack {
                                        if let id = person.Id, let tag = person.PrimaryImageTag {
                                            PlaybackImage(item: MediaItem(Id: id, Type: "Person", ImageTags: ["Primary":tag]), session: playback?.videoAccount, portrait: true)
                                        } else { Color.white.opacity(0.18); Image(systemName: "person.fill").font(.title) }
                                    }.frame(width: width, height: width * 1.18).clipShape(RoundedRectangle(cornerRadius: 16))
                                        .overlay(RoundedRectangle(cornerRadius: 16).strokeBorder(television && guide.cursor == key ? BluefinStyle.brand : .clear, lineWidth: 4))
                                    Text(person.Name ?? "").font(.system(size: television ? 25 : 14, weight: .bold)).lineLimit(2)
                                    Text(person.Role ?? person.Type ?? "").font(.system(size: television ? 21 : 12)).lineLimit(2)
                                }.frame(width: width)
                            }.id(key)
                        }
                    }
                }.frame(height: television ? 420 : 216).onChange(of: guide.cursor) { key in proxy.scrollTo(key, anchor: .center) }
            }
            if let index = guide.selectedCredit, guide.credits.indices.contains(index) {
                let credit = guide.credits[index]
                Text([credit.Name, credit.Role, credit.Type].compactMap { $0 }.joined(separator: " · ")).font(.callout)
            }
        }.padding(18).cinemaGlass(32)
    }
}

extension View {
    func playerFocus(_ focused: Bool, active: Bool = false, quiet: Bool = false) -> some View {
        let tint = focused ? PlayerPalette.focus :
            active ? PlayerPalette.selected : Color.white.opacity(quiet ? 0 : 0.07)
        return foregroundStyle(.white)
            .background(tint, in: Capsule())
            .overlay {
                Capsule().strokeBorder(focused ? PlayerPalette.edge : .clear, lineWidth: 1)
                    .allowsHitTesting(false)
            }
    }
    func cinemaGlass(_ radius: CGFloat) -> some View {
        modifier(BluefinPlayerGlass(cornerRadius: radius))
    }
}

#if BLUEFIN_GPUI_FIRST || BLUEFIN_GPUI_TV || BLUEFIN_ROOMS
private extension View {
    func roomGlass(radius: CGFloat = 28) -> some View {
        cinemaGlass(radius)
    }
    #if os(iOS)
    @ViewBuilder func persistentRoomImmersion(_ immersive: Bool) -> some View {
        if #available(iOS 16, *) { persistentSystemOverlays(immersive ? .hidden : .automatic) }
        else { self }
    }
    #endif
}

#if os(iOS)
private struct RoomRoutePicker: UIViewRepresentable {
    func makeUIView(context: Context) -> AVRoutePickerView {
        let view = AVRoutePickerView()
        view.prioritizesVideoDevices = true
        view.tintColor = .white
        view.accessibilityLabel = "AirPlay"
        return view
    }
    func updateUIView(_ view: AVRoutePickerView, context: Context) {}
}
#endif

#if os(tvOS) && BLUEFIN_GPUI_TV
/// While the GPUI window is active the AVPlayer stays with its original
/// playback owner. Only its inline plane and controls move between windows.
@MainActor final class RoomDock: ObservableObject {
    let player: AVPlayer
    let title: String
    fileprivate let output: RoomOutput
    let actions: [String]
    let toggle, restore, close: () -> Void
    @Published var selection: Int? = 0

    fileprivate init(player: AVPlayer, title: String, output: RoomOutput, pip: Bool,
                     toggle: @escaping () -> Void, restore: @escaping () -> Void, close: @escaping () -> Void) {
        self.player = player
        self.title = title
        self.output = output
        actions = ["restore"] + (pip ? ["pip"] : []) + ["play", "close"]
        self.toggle = toggle
        self.restore = restore
        self.close = close
    }

    func handle(_ key: GPUIRemoteKey, leave: () -> Void) -> Bool {
        if key == .playPause { toggle(); return true }
        guard let index = selection else {
            if key == .menu { selection = 0; return true }
            return false
        }
        switch key {
        case .left: selection = max(0, index - 1)
        case .right: selection = min(actions.count - 1, index + 1)
        case .up, .down: selection = nil
        case .menu: leave(); restore()
        case .select:
            switch actions[index] {
            case "play": toggle()
            case "pip": output.toggle()
            case "close": leave(); close()
            default: leave(); restore()
            }
        default: break
        }
        return true
    }
}

struct TelevisionDock: View {
    @ObservedObject var dock: RoomDock
    @State private var playing = false
    private let layout = RoomLayout.shared

    var body: some View {
        HStack(spacing: 6) {
            ForEach(Array(dock.actions.enumerated()), id: \.offset) { index, key in
                Group {
                    if key == "restore" {
                        HStack {
                            VideoPlane(output: dock.output)
                                .frame(width: layout.previewWidth * 2, height: layout.previewHeight * 2)
                                .background(.black).clipShape(RoundedRectangle(cornerRadius: 16))
                            Text(dock.title).lineLimit(1).frame(maxWidth: .infinity, alignment: .leading)
                        }.padding(.horizontal, 14)
                    } else {
                        Image(systemName: key == "pip" ? "pip" : key == "close" ? "xmark" : playing ? "pause.fill" : "play.fill")
                            .frame(width: 92)
                    }
                }.frame(height: 100)
                    .playerFocus(dock.selection == index, quiet: true)
            }
        }.font(.system(size: 31, weight: .semibold)).padding(.horizontal, 14)
            .frame(width: layout.maxWidth * 2, height: layout.height * 2)
            .roomGlass(radius: layout.height).environment(\.colorScheme, .dark)
            .accessibilityElement(children: .contain).accessibilityIdentifier("bluefinMiniPlayer")
            .onReceive(dock.player.publisher(for: \.rate)) { playing = $0 > 0 }
    }
}
#endif

/// Only attach a flat decoder layer while docked or during explicit PiP.
/// The layer belongs to the session so changing layouts cannot end PiP.
fileprivate struct VideoPlane: UIViewRepresentable {
    let output: RoomOutput
    final class Plane: UIView {
        override func layoutSubviews() {
            super.layoutSubviews()
            CATransaction.begin()
            CATransaction.setDisableActions(true)
            layer.sublayers?.first?.frame = bounds
            CATransaction.commit()
        }
    }
    func makeUIView(context: Context) -> Plane {
        let view = Plane()
        view.layer.addSublayer(output.layer)
        return view
    }
    func updateUIView(_ view: Plane, context: Context) { output.attach() }
    static func dismantleUIView(_ view: Plane, coordinator: ()) {
        view.layer.sublayers?.first?.removeFromSuperlayer()
    }
}

@MainActor fileprivate final class RoomOutput: NSObject, ObservableObject, @preconcurrency AVPictureInPictureControllerDelegate {
    let layer = AVPlayerLayer()
    weak var player: AVPlayer?
    @Published var requested = false
    @Published var notice: String?
    private var controller: AVPictureInPictureController?
    private var start: Task<Void, Never>?

    func attach() {
        if layer.player !== player { layer.player = player }
        layer.videoGravity = .resizeAspect
    }
    func toggle() {
        if controller?.isPictureInPictureActive == true {
            controller?.stopPictureInPicture()
            return
        }
        guard start == nil else { return }
        requested = true
        attach()
        if controller == nil {
            controller = AVPictureInPictureController(playerLayer: layer)
            controller?.delegate = self
            #if os(iOS)
            controller?.canStartPictureInPictureAutomaticallyFromInline = false
            #endif
        }
        start = Task { [weak self] in
            for _ in 0..<40 {
                guard !Task.isCancelled else { return }
                if self?.controller?.isPictureInPicturePossible == true {
                    self?.controller?.startPictureInPicture()
                    self?.start = nil
                    return
                }
                try? await Task.sleep(nanoseconds: 50_000_000)
            }
            self?.failed()
        }
    }
    func stop() {
        start?.cancel()
        start = nil
        controller?.delegate = nil
        controller?.stopPictureInPicture()
        controller = nil
        requested = false
        layer.player = nil
    }
    func pictureInPictureControllerDidStopPictureInPicture(_ pictureInPictureController: AVPictureInPictureController) {
        requested = false
    }
    func pictureInPictureController(_ pictureInPictureController: AVPictureInPictureController,
                                    failedToStartPictureInPictureWithError error: Error) { failed() }
    private func failed() {
        requested = false
        start = nil
        notice = "Picture in Picture isn’t available for this video."
        Task { [weak self] in
            try? await Task.sleep(nanoseconds: 3_000_000_000)
            self?.notice = nil
        }
    }
}

#endif

/// Metal samples the decoded image before AVKit overlays legible tracks.
/// Receive the same timed cues that the system player and mini layer display.
@MainActor private final class RoomCaptions: NSObject, ObservableObject, AVPlayerItemLegibleOutputPushDelegate {
    @Published var available = false
    @Published var enabled = false
    @Published var text = ""
    private weak var item: AVPlayerItem?
    private var output: AVPlayerItemLegibleOutput?
    private var group: AVMediaSelectionGroup?
    private var loading: Task<Void, Never>?
    private let preference = "bluefin.room.captions"

    func attach(_ next: AVPlayerItem?) {
        guard item !== next else { return }
        loading?.cancel()
        if let output { item?.remove(output) }
        output = nil
        item = next
        group = nil
        available = false
        enabled = false
        text = ""
        guard let next else { return }
        let cues = AVPlayerItemLegibleOutput()
        cues.setDelegate(self, queue: .main)
        next.add(cues)
        output = cues
        loading = Task { [weak self, weak next] in
            guard let next, let group = try? await next.asset.loadMediaSelectionGroup(for: .legible),
                  !Task.isCancelled, let self, self.item === next else { return }
            self.group = group
            self.available = !group.options.isEmpty
            self.select(UserDefaults.standard.bool(forKey: self.preference))
        }
    }
    func sync() {
        guard let group, let item else { return }
        enabled = item.currentMediaSelection.selectedMediaOption(in: group) != nil
        UserDefaults.standard.set(enabled, forKey: preference)
    }
    private func select(_ value: Bool) {
        guard let group, let item else { return }
        item.select(value ? (group.defaultOption ?? group.options.first) : nil, in: group)
        text = ""
        enabled = value
    }
    func toggle() {
        guard available else { return }
        select(!enabled)
        UserDefaults.standard.set(enabled, forKey: preference)
    }
    nonisolated func legibleOutput(_ output: AVPlayerItemLegibleOutput,
                                   didOutputAttributedStrings strings: [NSAttributedString],
                                   nativeSampleBuffers: [Any], forItemTime itemTime: CMTime) {
        let value = strings.map(\.string).joined(separator: "\n")
        MainActor.assumeIsolated {
            guard self.output === output else { return }
            text = value
        }
    }
}

private struct NativeRoomVideo: UIViewControllerRepresentable {
    let player: AVPlayer
    @Binding var resume: Bool
    final class PlaybackState: NSObject {
        var observation: NSKeyValueObservation?
        var closing = false
    }
    func makeCoordinator() -> PlaybackState { PlaybackState() }
    func makeUIViewController(context: Context) -> AVPlayerViewController {
        let controller = AVPlayerViewController()
        controller.player = player
        controller.view.tintColor = BluefinStyle.uiColor(BluefinStyle.periwinkle)
        let state = context.coordinator
        state.observation = player.observe(\.rate, options: [.new]) { [weak controller, weak state] _, change in
            let running = (change.newValue ?? 0) > 0
            DispatchQueue.main.async {
                guard state?.closing == false, let controller,
                      controller.viewIfLoaded?.window != nil,
                      !controller.isBeingDismissed, controller.transitionCoordinator == nil else { return }
                resume = running
            }
        }
        return controller
    }
    func updateUIViewController(_ controller: AVPlayerViewController, context: Context) {}
    static func dismantleUIViewController(_ controller: AVPlayerViewController, coordinator: PlaybackState) {
        coordinator.closing = true
        coordinator.observation = nil
        controller.player = nil
    }
}
#endif
