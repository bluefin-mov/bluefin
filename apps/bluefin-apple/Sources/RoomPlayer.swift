#if (os(iOS) || os(tvOS)) && (BLUEFIN_GPUI_FIRST || BLUEFIN_GPUI_TV || BLUEFIN_ROOMS)
import AVKit
import SwiftUI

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

/// The player, timeline, captions and camera live above both presentation
/// branches. Compact playback has no Metal view, renderer or display link.
struct RoomPlayer: View {
    let player: AVPlayer
    let playback: PlaybackController?
    let movie: Bool
    let streamTitle: String
    @State private var docked = false
    let close: () -> Void
    var minimize: (() -> Void)?
    var compact = false
    @Environment(\.accessibilityReduceMotion) private var reduced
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
    @State private var pickingLights = false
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
    private func setBulb(_ lamp: RoomBulb, reset: Bool = false) {
        let interior = options.interior, old = bulb, chosen = affected
        var next = options.lamps[interior]
        for i in next.indices {
            if !chosen.contains(i) {
                if options.light < 0 { next[i].brightness = 0 }
            } else if reset {
                next[i] = RoomBulb()
            } else {
                if lamp.brightness != old.brightness { next[i].brightness = lamp.brightness }
                if lamp.kelvin != old.kelvin || lamp.rgb != old.rgb {
                    next[i].kelvin = lamp.kelvin
                    next[i].rgb = lamp.rgb
                }
            }
        }
        options.lamps[interior] = next
        if options.light <= 0 { options.light = 1 }
    }
    private func editGroup(_ existing: Bool) {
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
        editingLights = false
    }
    private var groupForm: some View {
        let name = groupName.trimmingCharacters(in: .whitespacesAndNewlines)
        let duplicate = name.caseInsensitiveCompare("Add group…") == .orderedSame || choices.enumerated().contains {
            (groupIndex < 0 || $0.offset != bulbIndex) && $0.element.caseInsensitiveCompare(name) == .orderedSame
        }
        return VStack {
            TextField("Group name", text: $groupName).padding()
            List(lamps.indices, id: \.self) { i in
                Button {
                    if !members.insert(i).inserted { members.remove(i) }
                } label: {
                    HStack { Text(lamps[i]); Spacer(); if members.contains(i) { Image(systemName: "checkmark") } }
                }
            }
            HStack {
                Button("Cancel") { editingLights = false }
                if localGroups.indices.contains(groupIndex) {
                    Button("Delete", role: .destructive) { storeGroup(true) }
                }
                Button("Save group") { storeGroup(false) }
                    .disabled(name.isEmpty || duplicate || name.count > 32 || members.isEmpty)
            }.padding()
        }.padding()
    }


    @State private var native = false
    @State private var resumeNative = false
    @State private var ready: Bool?
    @State private var visible = true
    @State private var panel = "playback"
    @State private var focus = "play"
    @State private var activity = 0
    @State private var started = false
    @State private var playing = false
    @State private var position = 0.0
    @State private var duration = 0.0
    @State private var status: String?
    @State private var progress: Any?
    @State private var scrubbing = false
    @State private var automatic = true
    @State private var together = false
    @State private var explored = false
    @State private var expanded = false
    @State private var lastLight: Float = 1
    @StateObject private var captions = RoomCaptions()
    @StateObject private var output = RoomOutput()
    @GestureState private var pull: CGFloat = 0
    @GestureState private var miniDrag: CGSize = .zero
    private let layout = RoomLayout.shared

    init(player: AVPlayer, playback: PlaybackController? = nil, movie: Bool, title: String = "", close: @escaping () -> Void,
         minimize: (() -> Void)? = nil, compact: Bool = false) {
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
        else { player.seek(to: CMTime(seconds: target, preferredTimescale: 600)) }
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
    private func open(_ next: String = "playback") {
        panel = next == panel ? "playback" : next
        activity += 1
        visible = true
        switch panel {
        case "picture": focus = "room-\(options.kind)"
        case "lighting": focus = "fade"
        case "remote":
            options.receiver = false
            options.walking = false
            center()
            focus = "tv-select"
        case "view": focus = viewKeys.first ?? "view"
        default: focus = "play"
        }
    }
    private func center() {
        options.camera = RoomCamera()
        options.fill = false
        options.rear = false
        options.step(0, reset: true)
        explored = false
        activity += 1
    }
    private func select(_ kind: Int, automatic: Bool = false) {
        if options.kind != kind { ready = nil }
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
            case "raster": return options.kind == 0
            case "receiver": return options.kind != 2
            case "lines", "curve": return options.kind == 0
            case "spin": return options.kind != 2
            case "skyline": return options.kind == 10
            case "vr", "ar": return false
            default: return true
            }
        } + (television ? ["zoom"] : [])
    }
    private var outputs: [String] {
        layout.outputs.filter { key in
            switch key {
            case "pip": return AVPictureInPictureController.isPictureInPictureSupported()
            case "airplay": return !television
            case "party": return playback != nil
            default: return false
            }
        }
    }
    private var toolbar: [String] {
        #if os(tvOS) && BLUEFIN_GPUI_TV
        layout.toolbar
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
        case "rewind": seek(position - 10)
        case "forward": seek(position + 10)
        case "cc": captions.toggle()
        case "expand":
            expanded.toggle()
            if !expanded { options.fill = false }
            visible = false
        case "pip": output.toggle()
        case "party": together = true
        case "close": close()
        case "collapse", "minimize": collapse()
        case "picture", "lighting", "view", "remote": open(key)
        case "native":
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
        case "tv-left": if !options.powerOff { seek(position - 10) }
        case "tv-right": if !options.powerOff { seek(position + 10) }
        case "tv-up", "louder": player.volume = min(1, player.volume + 0.1)
        case "tv-down", "quieter": player.volume = max(0, player.volume - 0.1)
        case "group-edit": editGroup(true)
        case "raster": options.fit = (options.fit + 1) % 3
        case "spin": options.rear.toggle()
        case "lines": options.lines.toggle()
        case "curve": options.curve.toggle()
        case "far", "near": options.step(key == "near" ? 0.19 : -0.19); explored = true
        case "home", "center": center()
        case "skyline": center(); options.camera.yaw = -0.83; explored = true; open()
        case "receiver", "walk":
            options.walking = false
            options.receiver = key == "receiver"
            center()
            panel = "playback"
            visible = false
        case "zoom-tv": options.receiver = false; options.fill.toggle()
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
        case "choose-light": pickingLights = true
        case "bulb-reset": setBulb(RoomBulb(), reset: true)
        case "bulb-all":
            let index = options.interior
            options.lamps[index] = Array(repeating: RoomBulb(), count: lamps.count)
            if options.light <= 0 { options.light = lastLight }
        case "bulb-dark", "bulb-bright":
            var b = bulb
            b.brightness = min(100, max(0, b.brightness + (key == "bulb-dark" ? -5 : 5)))
            setBulb(b)
        case "bulb-warm", "bulb-cool":
            var b = bulb
            b.rgb = nil
            b.kelvin = min(9000, max(1800, (b.kelvin == 0 ? 2700 : b.kelvin) + (key == "bulb-warm" ? -100 : 100)))
            setBulb(b)
        case "bulb-red", "bulb-green", "bulb-blue":
            var b = bulb
            let shift: UInt32 = key == "bulb-red" ? 16 : (key == "bulb-green" ? 8 : 0)
            let rgb = b.rgb ?? 0
            let channel = (rgb >> shift) & 255
            let next = channel == 255 ? 0 : min(255, channel + 17)
            b.rgb = (rgb & ~(UInt32(255) << shift)) | (next << shift)
            b.kelvin = 0
            setBulb(b)
        case "less": options.gain -= 0.1
        case "more": options.gain += 0.1
        default:
            if key.hasPrefix("room-"), let kind = Int(key.dropFirst(5)), layout.rooms.contains(kind) { select(kind) }
        }
    }

    private var menuRows: [[String]] {
        switch panel {
        case "picture":
            let rooms = layout.rooms.map { "room-\($0)" }
            return stride(from: 0, to: rooms.count, by: 4).map { Array(rooms.dropFirst($0).prefix(4)) } + [["match"]]
        case "view":
            return [viewKeys.filter { ["spin","lines","curve"].contains($0) },
                    viewKeys.filter { ["far","home","skyline","near"].contains($0) },
                    viewKeys.filter { ["zoom-tv","receiver","walk","explore","zoom"].contains($0) }].filter { !$0.isEmpty }
        case "remote":
            var rows = [["tv-power","tv-up","tv-back"],["tv-left","tv-select","tv-right"],["quieter","tv-down","louder"]]
            if options.kind == 0 && !options.powerOff { rows.append(["raster"]) }
            return rows
        case "lighting":
            if !television { return [["fade"]] }
            var rows = [["fade","choose-light"] + (groupIndex >= 0 ? ["group-edit"] : [])]
            if options.kind != 2 { rows.append(["less","more"]) }
            return rows + [["bulb-reset"],
                            ["bulb-dark","bulb-bright","bulb-warm","bulb-cool"],
                            ["bulb-red","bulb-green","bulb-blue"]]
        default: return [transport]
        }
    }
    private func press(_ key: UIPress.PressType, down: Bool, cancelled: Bool) {
        #if os(tvOS)
        if key == .select {
            if visible {
                if !down && !cancelled { run(focus) }
                return
            }
            if down { options.camera.beginSelect(); activity += 1; return }
            guard options.camera.endSelect(cancelled: cancelled) else { return }
            if options.camera.buttonZoom { options.camera.buttonZoom = false }
            else { open() }
            return
        }
        guard down, !cancelled else { return }
        if key == .menu {
            if options.camera.buttonZoom { options.camera.buttonZoom = false }
            else if visible { visible = false; panel = "playback" }
            else { close() }
        } else if key == .playPause { toggle() }
        else if visible && !options.camera.holding {
            let headerKeys = outputs + (explored && panel == "playback" ? ["center"] : [])
            let rows = ([headerKeys] + menuRows + [toolbar]).filter { !$0.isEmpty }
            guard let r = rows.firstIndex(where: { $0.contains(focus) }),
                  let c = rows[r].firstIndex(of: focus) else { open(); return }
            if key == .leftArrow || key == .rightArrow {
                let flat = rows.flatMap { $0 }
                let index = flat.firstIndex(of: focus) ?? 0
                focus = flat[max(0, min(flat.count-1, index + (key == .leftArrow ? -1 : 1)))]
            } else {
                let next = rows[max(0, min(rows.count-1, r + (key == .upArrow ? -1 : 1)))]
                focus = next[min(next.count-1, c * next.count / rows[r].count)]
            }
            activity += 1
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
        case "rewind": return "Back 10 seconds"
        case "forward": return "Forward 10 seconds"
        case "expand": return expanded ? "Exit full screen room" : "Full screen room"
        case "minimize": return "Minimize TV"
        case "collapse": return "Minimize to mini player"
        case "close": return "Close player"
        case "pip": return "Picture in Picture"
        case "party": return "Together"
        case "picture": return "Rooms"
        case "match": return "Automatic"
        case "group-edit": return "Edit group"
        case "tv-power": return options.powerOff ? "Power on" : "Power off"
        case "tv-up", "louder": return "Volume +"
        case "tv-down", "quieter": return "Volume −"
        case "tv-select": return playing ? "Pause" : "Play"
        case "tv-back": return "Back"
        case "tv-left": return "−10s"
        case "tv-right": return "+10s"
        case "raster": return "Aspect ratio · " + ["Original", "Zoom to fill", "Stretch to fill"][options.fit]
        case "spin": return options.rear ? "Front" : "Rear"
        case "lines": return "Scan lines"
        case "far": return "Step back"
        case "home", "center": return "Center"
        case "skyline": return "City view"
        case "near": return "Closer"
        case "receiver": return "Listen"
        case "zoom-tv": return options.fill ? "Show room" : "Fill with TV"
        case "walk": return "Watch"
        case "explore": return options.walking ? "Sit down" : "Explore"
        case "power": return "Room"
        case "fade": return "Auto dim"
        case "auto": return "Auto white"
        case "dim": return "Dim room"
        case "bright": return "Brighten room"
        case "choose-light": return "Lights ▾"
        case "bulb-reset": return "Reset light"
        case "bulb-all": return "Reset all lights"
        case "bulb-dark": return "Dim"
        case "bulb-bright": return "Brighten"
        case "bulb-warm": return "Warmer"
        case "bulb-cool": return "Cooler"
        case "bulb-red": return "Red " + String(((bulb.rgb ?? 0) >> 16) & 255)
        case "bulb-green": return "Green " + String(((bulb.rgb ?? 0) >> 8) & 255)
        case "bulb-blue": return "Blue " + String((bulb.rgb ?? 0) & 255)
        case "less": return "−"
        case "more": return "+"
        default: return key.capitalized
        }
    }
    private func symbol(_ key: String) -> String? {
        switch key {
        case "remote": return "av.remote"
        case "tv-power": return "power"
        case "tv-select": return "circle.circle"
        case "tv-left": return "chevron.left"
        case "tv-right": return "chevron.right"
        case "tv-up": return "chevron.up"
        case "tv-down": return "chevron.down"
        case "tv-back": return "arrow.uturn.backward"
        case "play": return playing ? "pause.fill" : "play.fill"
        case "rewind": return "gobackward.10"
        case "forward": return "goforward.10"
        case "expand": return expanded ? "arrow.down.right.and.arrow.up.left" : "arrow.up.left.and.arrow.down.right"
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
        case "expand": return expanded
        case "power": return options.light > 0
        case "auto": return options.autoWhite
        case "fade": return options.light < 0
        case "match": return automatic
        case "lines": return options.lines
        case "curve": return options.curve
        default: return key == panel || key == "room-\(options.kind)"
        }
    }
    private func button(_ key: String, titled: Bool = false) -> some View {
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
        .foregroundStyle(focused ? .black : .white)
        .background(focused ? Color.white : Color.white.opacity(active ? 0.19 : 0), in: Capsule())
        .overlay {
            if key == "play" || key == "collapse" || active {
                Capsule().strokeBorder(.white.opacity(0.32), lineWidth: 1)
            }
        }
        .contentShape(Rectangle()).opacity(disabled ? 0.42 : 1)
        #if os(tvOS)
        return button.accessibilityLabel(label(key))
        #else
        return Button { run(key) } label: { button }.buttonStyle(.plain)
            .accessibilityLabel(label(key)).accessibilityIdentifier("room-" + key)
            .accessibilityAddTraits(active ? .isSelected : []).disabled(disabled)
        #endif
    }
    private func time(_ seconds: Double) -> String {
        let s = Int(max(0,seconds))
        if s >= 3600 { return String(format:"%d:%02d:%02d", s / 3600, s / 60 % 60, s % 60) }
        return String(format:"%d:%02d",s / 60, s % 60)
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
    private var screenLight: some View {
        HStack {
            Text(options.kind == 10 ? "Light strip brightness" : "TV glow")
            #if os(iOS)
            Slider(value: $options.gain, in: 0.01...1, step: 0.01).accessibilityLabel(options.kind == 10 ? "Light strip brightness" : "TV glow")
            #else
            button("less").frame(width: 80)
            ProgressView(value: options.gain)
            button("more").frame(width: 80)
            #endif
            Text("\(Int((options.gain*100).rounded()))%").monospacedDigit()
        }.padding(.horizontal, 10).font(.system(size: television ? 24 : 13, weight: .semibold))
    }
    private var lightLabel: String {
        let mode = bulb.rgb != nil ? "Color" : (bulb.kelvin > 0 ? "\(bulb.kelvin) K" : "Room white")
        return "\(choices[min(bulbIndex, choices.count-1)])   ·   \(bulb.brightness)%   ·   \(mode)"
    }
    #if os(iOS)
    private var lampEditor: some View {
        VStack {
            HStack {
                Picker("Light", selection: Binding(get: { bulbIndex }, set: { value in
                    if value == -1 { editGroup(false) } else { bulbIndex = value }
                })) {
                    ForEach(choices.indices, id: \.self) { i in Text(choices[i]).tag(i) }
                    Text("Add group…").tag(-1)
                }.tint(.white)
                Spacer()
                ColorPicker("Color", selection: Binding(get: {
                    let v = bulb.rgb ?? 0xffae67
                    return Color(red: Double(v >> 16)/255, green: Double((v >> 8) & 255)/255, blue: Double(v & 255)/255)
                }, set: { value in
                    var r: CGFloat = 0, g: CGFloat = 0, b: CGFloat = 0, alpha: CGFloat = 0
                    guard UIColor(value).getRed(&r, green: &g, blue: &b, alpha: &alpha) else { return }
                    func byte(_ c: CGFloat) -> UInt32 { UInt32((255*min(1,max(0,c))).rounded()) }
                    var updated = bulb
                    updated.rgb = (byte(r) << 16) | (byte(g) << 8) | byte(b)
                    updated.kelvin = 0
                    setBulb(updated)
                }), supportsOpacity: false).labelsHidden()
            }
            HStack {
                Text("Brightness")
                Slider(value: Binding(get: { Double(bulb.brightness) }, set: { v in
                    var b = bulb; b.brightness = Int(v); setBulb(b)
                }), in: 0...100, step: 1)
                Text("\(bulb.brightness)%")
            }
            HStack {
                Text("White")
                Slider(value: Binding(get: { Double(bulb.kelvin == 0 ? 2700 : bulb.kelvin) }, set: { v in
                    var b = bulb; b.kelvin = Int(v); b.rgb = nil; setBulb(b)
                }), in: 1800...9000, step: 50)
                Text(bulb.kelvin > 0 ? "\(bulb.kelvin) K" : (bulb.rgb == nil ? "Room" : "Color"))
            }
            HStack { button("bulb-reset"); if groupIndex >= 0 { button("group-edit") } }
        }.font(.system(size: 13, weight: .semibold)).monospacedDigit().padding(.horizontal, 10)
    }
    #endif
    @ViewBuilder private func row(_ keys: [String]) -> some View {
        HStack(spacing: 3) {
            ForEach(keys, id: \.self) { key in
                if key == "raster" && !television {
                    button(key)
                } else if panel == "playback" {
                    Spacer(minLength: 0)
                    button(key).frame(width: television ? 90 : 44)
                } else { button(key) }
            }
            if panel == "playback" { Spacer(minLength: 0) }
        }
    }
    @ViewBuilder private var selection: some View {
        if panel == "playback" {
            if duration > 0 { timeline }
            row(transport)
        } else if panel == "picture" && !television {
            ForEach(layout.rooms.prefix(3), id: \.self) { k in button("room-\(k)") }
            LazyVGrid(columns: [GridItem(.flexible()), GridItem(.flexible())], spacing: 3) {
                ForEach(layout.rooms.dropFirst(3), id: \.self) { k in button("room-\(k)") }
            }
            button("match")
        } else {
            ForEach(menuRows, id: \.self) { keys in
                if keys.first == "bulb-reset" { Text(lightLabel).monospacedDigit() }
                if keys.first == "less" { screenLight }
                else if keys.first == "raster" && !television {
                    button("raster")
                    row(Array(keys.dropFirst()))
                } else { row(keys) }
            }
            #if os(iOS)
            if panel == "lighting" { if options.kind != 2 { screenLight }; lampEditor }
            #endif
        }
    }
    private func dock(height: CGFloat) -> some View {
        VStack(spacing: 4) {
            if panel == "playback" || television {
                selection
            } else {
                let ideal: CGFloat = panel == "picture" ? 376 : (panel == "view" ? 188 : 336)
                ScrollView { VStack(spacing: 3) { selection } }
                    .frame(height: max(52, min(ideal, height - 134)))
            }
            Divider().background(.white.opacity(0.2))
            HStack(spacing: 3) {
                ForEach(toolbar, id: \.self) { key in
                    let iconOnly = key == "collapse" || key == "close"
                    button(key, titled: !iconOnly).frame(width: iconOnly ? (television ? 80 : 44) : nil)
                }
            }
        }
        .padding(television ? 18 : 8).frame(maxWidth: television ? 1190 : 422)
        .roomGlass().accessibilityElement(children: .contain).accessibilityIdentifier("bluefinRoomControls")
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
                Text(RoomLayout.name(options.kind)).lineLimit(1).minimumScaleFactor(0.75)
                    .font(.system(size: television ? 32 : 14, weight: .semibold))
                    .frame(maxWidth: .infinity).shadow(radius: 3)
                if !outputs.isEmpty {
                    HStack(spacing: 2) {
                        ForEach(outputs, id: \.self) { key in
                            #if os(iOS)
                            if key == "airplay" { RoomRoutePicker().frame(width: 44, height: 44) }
                            else { button(key).frame(width: 44) }
                            #else
                            button(key).frame(width: 90)
                            #endif
                        }
                    }.padding(2).roomGlass()
                }
            } else { Spacer() }
        }
    }
    private var controls: some View {
        GeometryReader { geo in
            VStack(spacing: 6) {
                header
                if geo.size.height > 420 && panel == "playback" && ready == true {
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
                if ready != nil || status != nil { dock(height: geo.size.height) }
            }.frame(width: geo.size.width, height: geo.size.height)
        }
        .padding(television ? 38 : 9).foregroundStyle(.white).tint(.white)
    }


    #if os(iOS)
    private var mini: some View {
        HStack(spacing: 0) {
            Button(action: restore) {
                HStack(spacing: 8) {
                    VideoPlane(output: output)
                        .frame(width: layout.previewWidth, height: layout.previewHeight)
                        .background(.black).clipShape(RoundedRectangle(cornerRadius: 10))
                        .allowsHitTesting(false)
                    Text(playback?.item.displayTitle ?? RoomLayout.name(options.kind))
                        .font(.system(size: 14, weight: .semibold)).lineLimit(1).truncationMode(.tail)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }.frame(maxHeight: .infinity).contentShape(Rectangle())
            }.accessibilityLabel("Restore player").accessibilityIdentifier("mini-restore")
            if outputs.contains("pip") {
                Button("PiP") { output.toggle() }
                    .font(.system(size: 14)).frame(width: 44, height: 44)
                    .accessibilityLabel("Picture in Picture")
            }
            ForEach(["play", "close"], id: \.self) { key in
                Button { run(key) } label: {
                    Image(systemName: symbol(key) ?? "xmark")
                        .font(.system(size: 18, weight: .semibold)).frame(width: 44, height: 44)
                        .contentShape(Rectangle())
                }.accessibilityLabel(label(key)).accessibilityIdentifier("room-" + key)
            }
        }
        .buttonStyle(.plain).foregroundStyle(.primary).padding(.horizontal, 8)
        .frame(height: layout.height).roomGlass(radius: layout.height / 2, adaptive: true)
        .accessibilityElement(children: .contain).accessibilityIdentifier("bluefinMiniPlayer")
        .overlay(alignment: .top) {
            if let msg = output.notice {
                Text(msg).font(.caption).padding(8).roomGlass().offset(y: -44)
            }
        }
        .offset(miniDrag)
        .simultaneousGesture(DragGesture(minimumDistance: 8, coordinateSpace: .global)
            .updating($miniDrag) { drag, offset, _ in offset = drag.translation }
            .onEnded { drag in
                let d = drag.translation
                if d.height < -34 && -d.height > abs(d.width) { restore() }
                else if abs(d.width) > max(34, abs(d.height)),
                        (d.width < 0 && drag.location.x < 22 ||
                         d.width > 0 && drag.location.x > UIScreen.main.bounds.width - 22) {
                    output.toggle()
                }
            })
    }
    #endif
    private var room: some View {
        ZStack {
            Color.black.ignoresSafeArea()
            if output.requested { VideoPlane(output: output).allowsHitTesting(false) }
            RoomSurface(player: player, settings: options, episode: !movie, ready: {
                ready = $0
                activity += 1
            }, pan: { dx,dy,span in
                options.camera.pan(dx,dy,span:span)
                explored = true
                if visible { visible = false }
            }, menuOpen: television && visible, pinch: { options.camera.magnify($0); explored = true; visible = false },
                tap: { hit in if hit { run(options.receiver ? "walk" : "receiver") } else if visible { visible = false } else { open() } },
                press: press, capture: !native && !together && !editingLights).ignoresSafeArea()
            if ready == nil && !native {
                ZStack {
                    Color.black.ignoresSafeArea()
                    ProgressView("Opening " + RoomLayout.name(options.kind)).tint(.white)
                }.allowsHitTesting(false)
            } else if ready == false && !native {
                RoomSeat(player: player, kind: options.kind, enlarged: options.fill)
                    .ignoresSafeArea().allowsHitTesting(false)
            }
            if ready == true && captions.enabled && !captions.text.isEmpty && !native {
                Text(captions.text).multilineTextAlignment(.center).foregroundStyle(.white)
                    .padding(6).background(.black.opacity(0.75)).allowsHitTesting(false)
                    .frame(maxHeight: .infinity, alignment: .bottom)
                    .padding(.bottom, visible ? (television ? 330 : 170) : 24)
            }
            if visible || ready == nil || status != nil {
                controls.transition(.opacity)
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
            options.reduced = reduced
            if !started {
                started = true
                if let playback { playback.videoPresentationDidAppear() } else { player.play() }
            }
            output.player = player
            guard progress == nil else { return }
            progress = player.addPeriodicTimeObserver(forInterval: CMTime(value: 1, timescale: 2), queue: .main) { _ in
                MainActor.assumeIsolated {
                    playing = player.rate > 0
                    let total = playback?.item.RunTimeTicks.map { Double($0) / 10_000_000 } ?? player.currentItem?.duration.seconds ?? 0
                    duration = total.isFinite ? max(0, total) : 0
                    let current = playback?.lyricPositionSeconds ?? player.currentTime().seconds
                    if !scrubbing && current.isFinite { position = min(duration, max(0, current)) }
                    status = playback?.failure
                }
            }
        }
        .onReceive(player.publisher(for: \.currentItem)) { captions.attach($0) }
        .onReceive(player.publisher(for: \.rate)) { playing = $0 > 0 }
        .onDisappear {
            // A full-screen AVKit presentation temporarily covers this view.
            if let progress { player.removeTimeObserver(progress); self.progress = nil }
            if !native && !together { captions.attach(nil); output.stop() }
        }
        .task(id: activity) {
            guard !television, !compact, ready != nil else { return }
            try? await Task.sleep(nanoseconds: 4_000_000_000)
            if !Task.isCancelled && !scrubbing && panel == "playback" && status == nil { visible = false }
        }
        .onChange(of: panel == "remote" && visible) { options.remoteOpen = $0 }
        #if os(tvOS)
        .confirmationDialog("Lights", isPresented: $pickingLights) {
            ForEach(choices.indices, id: \.self) { i in
                Button(choices[i]) { bulbIndex = i; activity += 1 }
            }
            Button("Add group…") { editGroup(false) }
        }
        #endif
        .sheet(isPresented: $editingLights) { groupForm }
        .sheet(isPresented: $together) {
            if let playback {
                BluefinNavigation {
                    NativeRoomBrowser(createItem: playback.item)
                        .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Done") { together = false } } }
                }
            }
        }
        .fullScreenCover(isPresented: $native, onDismiss: {
            if resumeNative && player.rate == 0 {
                if let playback { playback.resume() } else { player.play() }
            } else if !resumeNative { player.pause() }
            captions.sync()
        }) { NativeRoomVideo(player: player, resume: $resumeNative).ignoresSafeArea() }
    }
}

private extension View {
    @ViewBuilder func roomGlass(radius: CGFloat = 28, adaptive: Bool = false) -> some View {
        let shape = RoundedRectangle(cornerRadius: radius, style: .continuous)
        if #available(iOS 26, tvOS 26, *) {
            glassEffect(adaptive ? .regular : .clear, in: shape)
        } else {
            background(.ultraThinMaterial, in: shape).overlay(shape.strokeBorder(.white.opacity(0.22)))
        }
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
                    .foregroundStyle(dock.selection == index ? .black : .white)
                    .background(dock.selection == index ? Color.white : Color.clear, in: Capsule())
            }
        }.font(.system(size: 31, weight: .semibold)).padding(.horizontal, 14)
            .frame(width: layout.maxWidth * 2, height: layout.height * 2)
            .roomGlass(radius: layout.height, adaptive: true).environment(\.colorScheme, .dark)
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
