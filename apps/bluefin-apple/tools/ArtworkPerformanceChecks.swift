import Foundation

// Compiled with production Models.swift, ArtworkPlan.swift and CoreAdmission.swift.
// No network, account, Keychain, player, or generated stand-in model participates.
private actor AdmissionEvents {
    private var entered = false
    private var acquired = false
    func begin() { entered = true }
    func finish() { acquired = true }
    func didEnter() -> Bool { entered }
    func didAcquire() -> Bool { acquired }
}

@main struct ArtworkPerformanceChecks {
    static func main() async throws {
        let decoder = JSONDecoder()
        let episode = try decoder.decode(MediaItem.self, from: Data(#"""
        {"Id":"episode","Type":"Episode","Name":"The Big Quiet","SeriesName":"The Adventures of Pete & Pete",
         "ParentIndexNumber":2,"IndexNumber":4,"SeriesId":"series","SeriesPrimaryImageTag":"poster-v2",
         "ImageTags":{"Primary":"still-v1","Thumb":"episode-thumb"},"BackdropImageTags":["episode-backdrop"],
         "ParentThumbItemId":"series","ParentThumbImageTag":"title-card-v4",
         "ParentBackdropItemId":"series","ParentBackdropImageTags":["wide-v3"]}
        """#.utf8))
        precondition(episode.displayTitle == "The Adventures of Pete & Pete")
        precondition(episode.displaySubtitle == "S2 E4 · The Big Quiet")
        precondition(episode.Id == "episode" && episode.title == "The Big Quiet", "Presentation cannot change playback identity")
        let posters = ArtworkPlan.sources(for: episode, backdrop: false)
        precondition(posters.first == ArtworkSource(id: "series", kind: "Primary", tag: "poster-v2"))
        let cards = ArtworkPlan.sources(for: episode, backdrop: true)
        precondition(cards.first == ArtworkSource(id: "episode", kind: "Primary", tag: "still-v1"))
        precondition(cards.contains(ArtworkSource(id: "series", kind: "Backdrop/0", tag: "wide-v3")))
        precondition(cards.contains(ArtworkSource(id: "series", kind: "Thumb", tag: "title-card-v4")), "Series art must remain available if the episode still fails")
        let legacy = MediaItem(Id: "episode", Name: "Episode name", Type: "Episode", SeriesName: "Show", SeriesId: "series")
        precondition(legacy.displaySubtitle == "Episode name", "Missing episode numbers must not become S1 E1")
        precondition(ArtworkPlan.sources(for: legacy, backdrop: true).map(\.kind) == ["Primary", "Thumb", "Backdrop/0", "Primary"])
        let noSeries = MediaItem(Id: "episode", Name: "Episode name", Type: "Episode", IndexNumber: 4)
        precondition(noSeries.displayTitle == "Episode name" && noSeries.displaySubtitle == "E4")
        precondition(ArtworkPlan.sources(for: noSeries, backdrop: true).first?.id == "episode")
        let movie = MediaItem(Id: "movie", Name: "Movie", Type: "Movie", ProductionYear: 1995,
                              ImageTags: ["Primary": "poster", "Thumb": "movie-card"], BackdropImageTags: ["scene"],
                              ParentBackdropItemId: "collection", ParentBackdropImageTags: ["unrelated"],
                              ParentPrimaryImageItemId: "collection", ParentPrimaryImageTag: "unrelated",
                              ParentThumbItemId: "collection", ParentThumbImageTag: "unrelated")
        precondition(movie.displayTitle == "Movie" && movie.displaySubtitle == "1995")
        precondition(ArtworkPlan.sources(for: movie, backdrop: true).first == ArtworkSource(id: "movie", kind: "Backdrop/0", tag: "scene"))
        precondition(ArtworkPlan.sources(for: movie, backdrop: true).allSatisfy { $0.id == "movie" })
        let song = try decoder.decode(MediaItem.self, from: Data(#"""
        {"Id":"song","Type":"Audio","AlbumId":"album","AlbumPrimaryImageTag":"cover",
         "ParentPrimaryImageItemId":"album","ParentPrimaryImageTag":"cover"}
        """#.utf8))
        precondition(ArtworkPlan.sources(for: song, backdrop: false) ==
                     [ArtworkSource(id: "album", kind: "Primary", tag: "cover")],
                     "Album art should be inherited once")
        let invalid = MediaItem(Id: "safe", Type: "Episode", SeriesId: "../other", SeriesPrimaryImageTag: "tag")
        precondition(ArtworkPlan.sources(for: invalid, backdrop: false).isEmpty,
                     "Invalid series identity must remain a placeholder")
        precondition(ArtworkPlan.pixelWidth(-5, backdrop: false) == 96)
        precondition(ArtworkPlan.pixelWidth(9000, backdrop: true) == 1920)

        let account = UUID()
        func renderInput(_ item: MediaItem, account override: UUID? = nil) -> ArtworkRenderInput {
            ArtworkRenderInput(item: item, backdrop: false, account: override ?? account, session: nil, preview: false)
        }
        let originalInput = renderInput(movie)
        var progressed = movie
        progressed.UserData = UserData(PlaybackPositionTicks: 9_000_000)
        precondition(renderInput(progressed) == originalInput, "Playback changes must not invalidate artwork geometry")
        var retagged = movie
        retagged.ImageTags = ["Primary": "replacement-poster"]
        precondition(renderInput(retagged) != originalInput, "Replacement artwork must invalidate the image")
        precondition(renderInput(movie, account: UUID()) != originalInput, "Artwork cannot survive an account boundary")
        var home = HomePage(resume: [], latest: [movie, song, episode], nextUp: [])
        precondition(home.latestSections.movies.map(\.Id) == [movie.Id])
        precondition(home.latestSections.music.map(\.Id) == [song.Id])
        precondition(home.latestSections.shows.map(\.Id) == [episode.Id])
        home.latest = [song]
        precondition(home.latestSections.movies.isEmpty && home.latestSections.shows.isEmpty)
        precondition(home.latestSections.music.map(\.Id) == [song.Id], "Mutated Home pages must refresh their prepared sections")

        let admission = CoreAdmission()
        let first = try await admission.acquire(artwork: true)
        let second = try await admission.acquire(artwork: true)
        let events = AdmissionEvents()
        let queued = Task {
            await events.begin()
            let permit = try await admission.acquire(artwork: true)
            await events.finish()
            return permit
        }
        while !(await events.didEnter()) { await Task.yield() }
        let foreground = try await admission.acquire()
        let early = await events.didAcquire()
        precondition(!early, "Artwork occupied the foreground reserve")
        await admission.release(foreground)
        for _ in 0..<20 { await Task.yield() }
        let beforeRelease = await events.didAcquire()
        precondition(!beforeRelease, "A third image bypassed the two-image bound")
        await admission.release(first)
        let third = try await queued.value
        let afterRelease = await events.didAcquire()
        precondition(afterRelease)
        let cancelled = Task { try await admission.acquire(artwork: true) }
        cancelled.cancel()
        do {
            let unexpected = try await cancelled.value
            await admission.release(unexpected)
            preconditionFailure("Cancelled queued artwork acquired capacity")
        } catch is CancellationError {}
        await admission.release(second)
        await admission.release(third)
        let recovered = try await admission.acquire()
        await admission.release(recovered)
        print("PASS: episode and album artwork inheritance, deduplication, path and size bounds; foreground reserve, artwork capacity and cancellation recovery")
    }
}
