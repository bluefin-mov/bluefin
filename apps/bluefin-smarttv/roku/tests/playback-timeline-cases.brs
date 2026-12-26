' Run alongside components/BluefinScene.brs with the open-source brs runner.
sub main()
    errors = []
    for each kind in ["Movie", "Episode", "Video", "MusicVideo"]
        value = libraryPlaybackTimeline({Type:kind}, {startTicks:3625500000#})
        check(value <> invalid, kind + " timeline", errors)
        check(value.startTicks = 0, kind + " server begins at zero", errors)
        check(value.offset = 0, kind + " reports absolute progress", errors)
        check(Abs(value.videoStart - 362.55) < 0.000001, kind + " native start", errors)
    end for
    for each kind in ["Audio", "TvChannel"]
        value = libraryPlaybackTimeline({Type:kind}, {startTicks:300000000#})
        check(value.startTicks = 300000000#, kind + " retains server position", errors)
        check(value.offset = 30, kind + " retains progress offset", errors)
        check(value.videoStart = invalid, kind + " has no forced VOD seek", errors)
    end for
    value = libraryPlaybackTimeline({Type:"Episode"}, invalid)
    check(value.startTicks = 0 and value.offset = 0 and value.videoStart = 0, "new VOD begins at zero", errors)
    for each ticks in [-1#, 6048000000001#, "300000000", {}]
        check(libraryPlaybackTimeline({Type:"Movie"}, {startTicks:ticks}) = invalid, "invalid saved position rejected", errors)
    end for
    if errors.Count() = 0
        print "PLAYBACK_TIMELINE_OK"
    else
        for each label in errors
            print "FAIL " + label
        end for
    end if
end sub
sub check(condition as Boolean, label as String, errors as Object)
    if not condition then errors.Push(label)
end sub
