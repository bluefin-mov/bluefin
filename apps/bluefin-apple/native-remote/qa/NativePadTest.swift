// Compile with NativeRemoteControls.swift and -DBLUEFIN_NATIVE_REMOTE.
// No device events are read or posted.
@main
struct NativePadTest {
    static func main() {
        var first = NativeRemotePad()
        var second = NativeRemotePad()
        precondition(first.sample(buttons: [44], x: 1, y: 0).isEmpty)
        precondition(second.sample(buttons: [], x: 0, y: 0).isEmpty)
        let held = first.sample(buttons: [44], x: 1, y: 0)
        let fresh = second.sample(buttons: [44], x: 0, y: 0)
        precondition(held.isEmpty && held.union(fresh) == [44])
        precondition(first.sample(buttons: [], x: 0.30, y: 0).isEmpty)
        precondition(first.sample(buttons: [], x: 1, y: 0).isEmpty)
        precondition(first.sample(buttons: [], x: 0.29, y: -0.29).isEmpty)
        precondition(first.sample(buttons: [44], x: 0.54, y: 0) == [44])
        precondition(first.sample(buttons: [], x: 0.55, y: 0.55) == [79,82])
        precondition(first.sample(buttons: [], x: 0.35, y: 0.35) == [79,82])
        precondition(first.sample(buttons: [], x: 0.34, y: 0.34).isEmpty)
        precondition(first.sample(buttons: [79], x: -1, y: -1) == [79,81])
        precondition(first.sample(buttons: [82], x: -1, y: -1) == [80,82])
        precondition(first.sample(buttons: [], x: -1, y: -1) == [80,81])
        for bad in [Float.nan, Float.infinity, -Float.infinity, -1.01, 1.01] {
            precondition(first.sample(buttons: [44], x: bad, y: 0).isEmpty)
            precondition(first.sample(buttons: [44], x: 1, y: 0).isEmpty)
            precondition(first.sample(buttons: [44], x: 0, y: bad).isEmpty)
            precondition(first.sample(buttons: [], x: 0, y: 0).isEmpty)
        }
        for x in -10...10 {
            for y in -10...10 {
                let values = first.sample(buttons: [], x: Float(x)/10, y: Float(y)/10)
                precondition(values.isSubset(of: [79,80,81,82]))
                precondition(!values.isSuperset(of: [79,80]) && !values.isSuperset(of: [81,82]))
            }
        }
        print("Per-controller focus, new press, neutral, hysteresis, D-pad, invalid input and 441 axis pairs passed")
    }
}
