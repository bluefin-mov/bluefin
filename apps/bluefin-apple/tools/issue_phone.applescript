-- Only the enrolled minimal signing project, never the user's active workspace.
on run argv
    set proj to item 1 of argv
    tell application "Xcode"
        set matches to workspace documents whose path is proj
        if (count of matches) is 0 then
            do shell script "/usr/bin/open -gj -a Xcode " & quoted form of proj
            repeat 40 times
                delay 1
                set matches to workspace documents whose path is proj
                if (count of matches) is 1 then exit repeat
            end repeat
        end if
        if (count of matches) is not 1 then error "Signing project unavailable"
        set w to item 1 of matches
        if (loaded of w) is false or name of active scheme of w is not "Mobile" then error "Signing project not ready"
        set previous to active run destination of w
        set signingTarget to missing value
        repeat with d in run destinations of w
            if (name of d as text) starts with "Any iOS Device" then
                set signingTarget to contents of d
                exit repeat
            end if
        end repeat
        if signingTarget is missing value then error "Missing generic destination"
        try
            set active run destination of w to signingTarget
            delay 1
            -- Xcode can report missing value for a generic destination with no hardware.
            set selectedTarget to active run destination of w
            if selectedTarget is not missing value then
                if (name of selectedTarget as text) does not start with "Any iOS Device" then error "Generic target required"
            end if
            with timeout of 210 seconds
                set r to build w
                repeat 180 times
                    if completed of r is true then exit repeat
                    delay 1
                end repeat
                if (status of r as text) is not "succeeded" then error "Signing failed"
            end timeout
        on error reason
            if previous is not missing value then set active run destination of w to previous
            error reason
        end try
        if previous is not missing value then set active run destination of w to previous
    end tell
end run
