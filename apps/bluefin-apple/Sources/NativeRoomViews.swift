import SwiftUI
import UIKit

@MainActor struct NativeWatchTogetherButton: View {
    let item: MediaItem
    @EnvironmentObject private var store: LibraryStore
    @State private var visible = false
    var body: some View {
        if store.session != nil, !store.preview, NativeRoomID.playable(item) {
            Button { visible = true } label: { Label(item.Type == "Audio" ? "Listen together" : "Watch together", systemImage: "person.2") }
                .sheet(isPresented: $visible) {
                    BluefinNavigation {
                        NativeRoomBrowser(createItem: item)
                            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Done") { visible = false } } }
                    }.environmentObject(store)
                }
        }
    }
}

@MainActor struct NativeRoomBrowser: View {
    var createItem: MediaItem? = nil
    var createTracks: [MediaItem] = []
    var createIndex = 0
    @EnvironmentObject private var store: LibraryStore
    @Environment(\.dismiss) private var dismiss
    @ObservedObject private var rooms = NativeIntegrations.shared.rooms
    @State private var name = "Watch together"
    @State private var code = ""

    var body: some View {
        List {
            if store.session == nil || store.preview {
                Text("Sign in to your library to share playback.")
            } else if rooms.joined {
                Section("Current room") {
                    Text(rooms.rooms.first(where: { $0.id == rooms.groupID })?.groupName ?? (rooms.listening ? "Listening room" : "Watch together"))
                    if let id = rooms.groupID { Text(id.uuidString.lowercased()).font(.caption.monospaced()).lineLimit(2) }
                    Text(rooms.timeline?.item == nil ? "Waiting for a title." : "Your room is open in the player.")
                    if rooms.listening {
                        Text("Track changes, queue edits, shuffle and repeat apply to everyone in this room. Each listener uses their own authorized library playback.")
                            .font(.footnote).foregroundStyle(.secondary)
                    }
                    Button("Leave room") { Task { await rooms.leave() } }.disabled(rooms.finishing)
                }
            } else {
                if !createTracks.isEmpty {
                    Section("Start a listening room") {
                        Text("\(createTracks.count) tracks from your queue")
                        TextField("Room name", text: $name)
                        Button("Start listening together") {
                            let tracks = createTracks, index = createIndex, roomName = name
                            Task { await rooms.createMusic(name: roomName, tracks: tracks, index: index); if rooms.joined { dismiss() } }
                        }.disabled(rooms.working || name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                    }
                } else if let item = createItem, NativeRoomID.playable(item) {
                    Section("Start a room") {
                        Text(item.title).font(.headline)
                        TextField("Room name", text: $name)
                        Button(item.Type == "Audio" ? "Start listening together" : "Start watching together") {
                            Task { await rooms.create(name: name, item: item); if rooms.joined { dismiss() } }
                        }.disabled(rooms.working || name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                    }
                }
                Section("Join a room") {
                    if rooms.rooms.isEmpty && !rooms.working { Text("No rooms are available in this library.") }
                    ForEach(rooms.rooms) { room in
                        Button {
                            Task { await rooms.join(room.groupID); if rooms.joined { dismiss() } }
                        } label: {
                            VStack(alignment: .leading) {
                                Text(room.groupName)
                                Text(room.state.rawValue).font(.caption).foregroundStyle(.secondary)
                            }
                        }.disabled(rooms.working)
                    }
                    Button("Refresh rooms") { Task { await rooms.refreshRooms() } }.disabled(rooms.working)
                }
                Section("Room code") {
                    TextField("Room code", text: $code).disableAutocorrection(true)
                    Button("Join with code") {
                        guard let id = NativeRoomID.parse(code.trimmingCharacters(in: .whitespacesAndNewlines)) else {
                            rooms.failure = "Enter the complete room code."; return
                        }
                        Task { await rooms.join(id); if rooms.joined { dismiss() } }
                    }.disabled(rooms.working || code.isEmpty)
                }
            }
            if rooms.working { ProgressView(rooms.finishing ? "Leaving room…" : "Connecting…") }
            if let failure = rooms.failure { Text(failure).foregroundStyle(.secondary) }
        }
        .navigationTitle(!createTracks.isEmpty || rooms.listening ? "Listen together" : "Watch together")
        .onAppear { if !createTracks.isEmpty { name = "Listen together" } }
        .task(id: store.accountContext) { rooms.connect(to: store); await rooms.refreshRooms() }
    }
}

/// Visible inside both native full-screen presentations while AVKit transport is owned by the room.
@MainActor struct NativeRoomPlayerControls: View {
    @ObservedObject var playback: PlaybackController
    @ObservedObject private var rooms = NativeIntegrations.shared.rooms
    @State private var options = false
    @AppStorage(PlayerJumpDirection.backwardKey) private var jumpBackward = "10"
    @AppStorage(PlayerJumpDirection.forwardKey) private var jumpForward = "10"
    @State private var editingJump: PlayerJumpDirection?
    @State private var jumpDraft = ""

    private var jumpUnit: CGFloat {
        #if os(tvOS)
        78
        #else
        44
        #endif
    }
    private var jumpDuration: Double {
        let seconds = playback.item.RunTimeTicks.map { Double($0) / 1e7 } ?? playback.player.currentItem?.duration.seconds ?? 0
        return seconds.isFinite ? max(0, seconds) : 0
    }
    private func editJump(_ direction: PlayerJumpDirection) {
        jumpDraft = PlayerJumpDuration.normalized(direction == .backward ? jumpBackward : jumpForward) ?? "10"
        editingJump = direction
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                VStack(alignment: .leading) {
                    Text("Watch together").font(.headline)
                    Text(playback.item.title).font(.caption).lineLimit(1)
                }
                Spacer()
                Button("Leave room") { Task { await rooms.leave() } }
                    .accessibilityHint("Stops this player and returns to bluefin.")
            }
            HStack(spacing: 0) {
                Button { playback.previousTrack() } label: {
                    Label("Skip back", systemImage: "backward.end.fill").frame(width: jumpUnit, height: jumpUnit)
                }.disabled(playback.onPrevious == nil)
                PlayerJumpButton(tap: {
                    playback.seek(seconds: min(jumpDuration, max(0, playback.lyricPositionSeconds - PlayerJumpDuration.seconds(jumpBackward))))
                }, edit: { editJump(.backward) }) {
                    Image(systemName: "gobackward").overlay(Text(jumpBackward).font(.system(size: 9, weight: .bold)))
                        .frame(width: jumpUnit, height: jumpUnit).accessibilityLabel("Jump back " + jumpBackward + " seconds")
                }.disabled(jumpDuration <= 0)
                Button {
                    Task { await rooms.control(rooms.timeline?.state == .playing ? .pause : .resume) }
                } label: {
                    Label(rooms.timeline?.state == .playing ? "Pause" : "Play",
                          systemImage: rooms.timeline?.state == .playing ? "pause.fill" : "play.fill").frame(width: jumpUnit, height: jumpUnit)
                }
                PlayerJumpButton(tap: {
                    playback.seek(seconds: min(jumpDuration, max(0, playback.lyricPositionSeconds + PlayerJumpDuration.seconds(jumpForward))))
                }, edit: { editJump(.forward) }) {
                    Image(systemName: "goforward").overlay(Text(jumpForward).font(.system(size: 9, weight: .bold)))
                        .frame(width: jumpUnit, height: jumpUnit).accessibilityLabel("Jump forward " + jumpForward + " seconds")
                }.disabled(jumpDuration <= 0)
                Button { playback.nextTrack() } label: {
                    Label("Skip forward", systemImage: "forward.end.fill").frame(width: jumpUnit, height: jumpUnit)
                }.disabled(playback.onNext == nil)
            }
            .buttonStyle(.plain)
            .labelStyle(.iconOnly)
            .disabled(rooms.working || !rooms.joined)
            Button { options = true } label: { Label("Video options", systemImage: "slider.horizontal.3") }
            if let segment = playback.activeSkipSegment, let kind = segment.kind {
                Button(kind.title) { playback.skip(segment) }.disabled(rooms.working)
            }
            if rooms.timeline?.state == .waiting || playback.isBuffering {
                Text("Waiting for everyone to be ready…").font(.caption).foregroundStyle(.secondary)
            }
        }
        .buttonStyle(.bordered).tint(BluefinStyle.brand)
        .padding(16).modifier(BluefinPlayerGlass(cornerRadius: 16))
        .padding()
        .modifier(PlayerJumpEditor(direction: $editingJump, draft: $jumpDraft, backward: $jumpBackward, forward: $jumpForward))
        .sheet(isPresented: $options) {
            BluefinNavigation {
                if let store = rooms.assistanceStore(for: playback) {
                    videoOptions.environmentObject(store)
                } else {
                    videoOptions
                }
            }
        }
        #if os(tvOS)
        .focusSection()
        .onExitCommand { Task { await rooms.leave() } }
        #endif
    }

    private var videoOptions: some View {
        let store = rooms.assistanceStore(for: playback)
        return VideoOptionsView(chapters: playback.item.Chapters ?? [], source: playback.source,
            selection: playback.videoSelection, isRenegotiating: rooms.working,
            supportedRates: [1], presentationRate: 1, nextEpisodeTitle: nil,
            onSeek: { playback.seek(seconds: $0); options = false },
            onRenegotiate: { selection in
                options = false
                Task { await rooms.changeVideoOptions(selection) }
            }, onPresentationRate: { _ in }, onNextEpisode: {},
            assistanceItem: store == nil ? nil : playback.item, assistanceContext: store?.accountContext,
            watchedPlayback: store == nil ? nil : playback.watchedPlayback)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Done") { options = false } } }
    }
}

#if os(iOS) || os(visionOS)
/// iOS 15 needs an explicit hosted height; newer systems use intrinsic sizing.
@MainActor final class NativeRoomControlOverlay: UIHostingController<NativeRoomPlayerControls> {
    private var legacyHeight: NSLayoutConstraint?
    func useLegacySizing(width: CGFloat) {
        let height = view.heightAnchor.constraint(equalToConstant: sizeThatFits(in: CGSize(width: max(280, width), height: 1_000)).height)
        legacyHeight = height; height.isActive = true
    }
    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        guard let legacyHeight, view.bounds.width > 0 else { return }
        let height = sizeThatFits(in: CGSize(width: view.bounds.width, height: 1_000)).height
        if abs(legacyHeight.constant - height) > 1 { legacyHeight.constant = height }
    }
}
#endif
