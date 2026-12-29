// Generated frames only. No window, user profile, keychain or permission request.
import Foundation
import Darwin
import CoreVideo
import CoreGraphics
import Metal
import CoreImage

private func fail(_ reason: String) -> Never {
    print("qa_failed=\(reason)")
    fflush(stdout)
    exit(10)
}
private func now() -> Int64 { Int64(DispatchTime.now().uptimeNanoseconds / 1000) }

private func frame(_ w: Int, _ h: Int, _ index: Int) -> CVPixelBuffer {
    let attrs = [kCVPixelBufferIOSurfacePropertiesKey: [:] as NSDictionary] as CFDictionary
    var pixel: CVPixelBuffer?
    let created = CVPixelBufferCreate(kCFAllocatorDefault,w,h,kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange,
                                      attrs,&pixel)
    guard created == kCVReturnSuccess else {fail("pixel_create_\(created)")}
    let image = pixel!
    let locked = CVPixelBufferLockBaseAddress(image, [])
    guard locked == kCVReturnSuccess else {fail("pixel_lock_\(locked)")}
    defer { CVPixelBufferUnlockBaseAddress(image, []) }
    for plane in 0...1 {
        let base = CVPixelBufferGetBaseAddressOfPlane(image,plane)!
        let stride = CVPixelBufferGetBytesPerRowOfPlane(image,plane)
        for row in 0..<(h >> plane) {
            let line = base.advanced(by: row*stride).assumingMemoryBound(to: UInt8.self)
            if plane != 0 {memset(line,128,w);continue}
            for x in 0..<w {
                let bright = abs(x-index*w/16) < w/32 && abs(row-h/2) < h/5
                let y = row+index*3
                line[x] = bright ? 224 : (x%12<9 && y%24<13 ? UInt8(135+((x^y)%64)) : UInt8(28+(x+y)/64%40))
            }
        }
    }
    return image
}

final class Sink: @unchecked Sendable {
    let device = MTLCreateSystemDefaultDevice()!
    let queue: MTLCommandQueue
    let texture: MTLTexture
    let context: CIContext
    let lock = NSLock()
    var ages = [Int64]()
    var outputs = 0
    var last: Int64 = -1
    var invalid = 0
    init(_ w:Int,_ h:Int) {
        queue = device.makeCommandQueue()!
        let desc=MTLTextureDescriptor.texture2DDescriptor(pixelFormat: .bgra8Unorm,width: w,height: h,mipmapped:false)
        desc.usage=[.shaderWrite,.shaderRead,.renderTarget]
        texture=device.makeTexture(descriptor: desc)!
        context=CIContext(mtlDevice: device,options:[.cacheIntermediates:false])
    }
    func receive(_ pixel: CVPixelBuffer,_ pts: Int64) -> Bool {
        guard CVPixelBufferGetWidth(pixel)==texture.width,CVPixelBufferGetHeight(pixel)==texture.height,
            let cmd=queue.makeCommandBuffer(),CVPixelBufferGetIOSurface(pixel) != nil else {return false}
        let image=CIImage(cvPixelBuffer:pixel)
        context.render(image,to:texture,commandBuffer:cmd,bounds:image.extent,colorSpace:CGColorSpaceCreateDeviceRGB())
        cmd.commit()
        cmd.waitUntilCompleted()
        guard cmd.status == .completed else {return false}
        lock.withLock {
            guard last < pts else {invalid += 1; return}
            last=pts
            outputs+=1
            ages.append(now()-pts)
        }
        return true
    }
}

func summary(_ data:[Int64]) -> String {
    let x=data.sorted()
    guard !x.isEmpty else {return "no_samples"}
    return "p50_us=\(x[(x.count-1)/2]) p95_us=\(x[(95*x.count+99)/100-1]) max_us=\(x.last!)"
}

// Loopback only. No microphone, speaker, event posting or account API.
// These callbacks verify complete payloads after Rust has checked both grants.
private final class ServiceProbe: @unchecked Sendable {
    static let edges: [[UInt8]] = [[4,0,2,0,3], [3,0,1], [3,0,0], [2,4,1], [2,4,0], [1]]
    private let lock = NSLock()
    private var received = 0
    private var packets = 0
    private var last: Int64 = -1
    func input(_ pts: Int64, _ bytes: Data) -> Bool {
        lock.withLock {
            guard pts == 0, received < Self.edges.count,
                  bytes.elementsEqual(Self.edges[received]) else {return false}
            received += 1
            return true
        }
    }
    func sound(_ pts: Int64, _ bytes: Data) -> Bool {
        lock.withLock {
            guard pts > last, bytes.count == 1920, bytes.allSatisfy({ $0 == 0 }) else {return false}
            packets += 1
            last = pts
            return true
        }
    }
    func verify() {
        lock.withLock {
            print("input_edges=\(received) silent_packets=\(packets)")
            guard received == Self.edges.count && packets > 0 else {fail("service_totals")}
        }
    }
}

#if !OWN_WINDOW
@main
#endif
struct NativeLoop {
    static func main() throws {
        let args = CommandLine.arguments
        let activity = ProcessInfo.processInfo.beginActivity(options: [.userInitiated, .latencyCritical], reason: "Measure paced native video")
        defer { ProcessInfo.processInfo.endActivity(activity) }
        Thread.current.qualityOfService = .userInteractive
        guard args.count >= 6, ["local", "reflect", "lan", "fallback"].contains(args[1]),
            let w = Int(args[2]), let h = Int(args[3]), let hz = Int(args[4]), let duration = Int(args[5]),
            w > 0, h > 0, w <= 4096, h <= 4096, w*h <= 4096*2304,
            w.isMultiple(of:2), h.isMultiple(of:2), (1...240).contains(hz), (1...3600).contains(duration)
        else {fail("arguments")}
        let local = args[1] == "local"
        let reflect = args[1] == "reflect"
        let dir=URL(fileURLWithPath:FileManager.default.currentDirectoryPath)
        var credentials=try Data(contentsOf:dir.appendingPathComponent("temporary.bin"))
        guard credentials.count==96 else {fail("fixture_length")}
        defer {credentials.resetBytes(in:0..<credentials.count)}
        let hs=credentials.subdata(in:0..<32), vs=credentials.subdata(in:32..<64), key=credentials.subdata(in:64..<96)
        let target=try Data(contentsOf:dir.appendingPathComponent("viewer.json"))
        let route=dir.appendingPathComponent("host.json")
        let approved = try JSONEncoder().encode((args[1] == "fallback" || reflect) ? ["https://usw1-1.relay.n0.iroh.link./"] : [])
        let saved = local && args.contains("saved")
        let hostProof = saved ? NativeRemoteVideo.savedKey(seed: hs, root: key, route: target, hosting: true)! : key
        if saved {
            guard hostProof != key else {fail("saved_root_reused")}
            guard NativeRemoteVideo.savedKey(seed: hs, root: key, route: target, hosting: false) != hostProof else {fail("saved_role_confusion")}
            guard NativeRemoteVideo.savedKey(seed: hs, root: key, route: Data(), hosting: true) == nil else {fail("saved_bad_route")}
        }
        let listening=DispatchSemaphore(value:0)
        let connected=DispatchSemaphore(value:0)
        let done=DispatchGroup()
        let pixels=(0..<16).map {frame(w,h,$0)}
        let sink=Sink(w,h)
        let probe = ServiceProbe()
        let testServices = local && args.contains("services")
        let features: NativeRemoteRights = testServices ? [.sound, .control] : []
        let capture = NativeRemoteVideo(offered: features, receive: probe.input, bound: { address in
            try! address.write(to:route,options:.atomic)
            listening.signal()
        }, ready: { kind, micros in
            if (local || args[1] == "lan") && kind != 0 {fail("unexpected_relay")}
            print("host_relayed=\(kind) handshake_us=\(micros)")
            connected.signal()
        })
        let output=NativeRemoteVideo(offered: features, receive: probe.sound, ready: { kind, micros in
            if (local || args[1] == "lan") && kind != 0 {fail("unexpected_relay")}
            print("viewer_relayed=\(kind) handshake_us=\(micros)")
        },present:{pixel,pts in sink.receive(pixel,pts)})
        let producer=NativeRemoteCapture(call:capture,fps:UInt32(hz))
        defer { withExtendedLifetime(producer) {} }
        DispatchQueue.global(qos:.userInteractive).async(group:done){
            let ok=capture.run(seed:hs,proofKey:hostProof,route:target,approvedRelays:approved,fps:UInt32(hz))
            print("host_completed_before_stop=\(ok)")
        }
        guard listening.wait(timeout:.now()+15) == .success else {capture.stop();exit(4)}
        if reflect {
            // Independent reverse Connect channel. The NAS returns only the
            // generated pictures, keeping the original host clock for timing.
            DispatchQueue.global(qos:.userInteractive).async(group:done) {
                let ok=output.run(seed:hs,proofKey:key,route:target,approvedRelays:approved,fps:0)
                print("return_completed_before_stop=\(ok)")
            }
        } else if local {
            // Explicit loopback on this machine. Keep the listener's actual
            // port and both identity pins. The LAN fixture uses unmodified hints.
            var target=try JSONSerialization.jsonObject(with: Data(contentsOf: route)) as! [String:Any]
            let sockets=target["direct_addresses"] as! [String]
            let port=sockets.first { !$0.contains("[") }!.split(separator:":").last!
            target["direct_addresses"] = ["127.0.0.1:" + port]
            let r=try JSONSerialization.data(withJSONObject:target)
            let viewerProof = saved ? NativeRemoteVideo.savedKey(seed: vs, root: key, route: r, hosting: false)! : key
            if saved {
                guard viewerProof == hostProof else {fail("saved_pair_mismatch")}
                print("pair_scoped=true")
            }
            DispatchQueue.global(qos:.userInteractive).async(group:done) {
                let ok=output.run(seed:vs,proofKey:viewerProof,route:r,approvedRelays:approved,fps:0)
                print("viewer_completed_before_stop=\(ok)")
            }
        }
        guard connected.wait(timeout:.now()+(local ? 24:60)) == .success else {capture.stop();output.stop();exit(5)}
        print("qa_stage=streaming width=\(w) height=\(h) target_hz=\(hz)")
        fflush(stdout)
        var samples=[Int64]()
        // In background QA jobs mach_wait_until can be coalesced over several
        // frames. Count missed source deadlines separately from raw frame skips.
        // This event source drives only generated pictures, never real capture.
        let strict = args.contains("strict")
        let signal = DispatchSemaphore(value: 0)
        let timer = DispatchSource.makeTimerSource(flags: .strict, queue: .global(qos: .userInteractive))
        timer.setEventHandler { @Sendable in signal.signal() }
        var scale = mach_timebase_info_data_t()
        guard mach_timebase_info(&scale) == KERN_SUCCESS else {fail("timebase")}
        let ticks = mach_absolute_time()
        let start=now()
        if strict {
            // Arm *after* taking the time origin. A dispatch tick just before a
            // Mach deadline would otherwise defer the sample a whole period.
            let period = (1_000_000_000 + hz - 1) / hz
            timer.schedule(deadline: .now() + .nanoseconds(period), repeating: .nanoseconds(period), leeway: .nanoseconds(0))
        }
        timer.resume()
        defer { timer.cancel() }
        var n=0
        var skipped=0
        var missed=0
        var sent = false
        var nextSound: Int64 = 0
        let silence = Data(count: 1920)
        var initial=0
        // A call can end between any two callbacks. Reject an incomplete
        // measurement with a reason rather than trapping in the producer.
        func disconnected(_ reason: String) -> Never {
            let count = sink.lock.withLock { sink.outputs }
            print("incomplete=\(reason) source_tick=\(n) rendered=\(count) backpressure=\(skipped) missed=\(missed)")
            capture.stop()
            output.stop()
            _ = done.wait(timeout: .now()+8)
            exit(10)
        }
        var decodedStart=0
        let warm=2
        while n<(duration+warm)*hz {
            let offset = UInt64(n) * 1_000_000_000 / UInt64(hz)
            let deadline = ticks + offset * UInt64(scale.denom) / UInt64(scale.numer)
            while mach_absolute_time() < deadline {
                if strict { signal.wait() }
                else { _ = mach_wait_until(deadline) }
            }
            let pts=now()
            let due = min((duration+warm)*hz, max(n,Int((pts-start)*Int64(hz)/1_000_000)))
            missed += due - n
            n = due
            if n == (duration+warm)*hz {break}
            if pts-start>=Int64(warm)*1_000_000 && initial==0 {
                initial=samples.count
                decodedStart=sink.lock.withLock {sink.outputs}
            }
            if testServices && sink.lock.withLock({sink.outputs > 2}) {
                guard capture.permissions == features else { disconnected("host_grant_ended") }
                guard output.permissions == features else { disconnected("viewer_grant_ended") }
                if !sent {
                    for action in ServiceProbe.edges {
                        guard output.input(action) else { disconnected("input_rejected") }
                    }
                    sent = true
                }
                if nextSound == 0 || pts - nextSound > 30_000 {nextSound = pts}
                while nextSound <= pts {
                    guard capture.audio(nextSound, silence) else { disconnected("audio_rejected") }
                    nextSound += 10_000
                }
            }
            let status=producer.encode(pixels[n%16],pts:pts)
            if status<0 {print("accepted=\(samples.count) skipped=\(skipped) missed=\(missed) failed_frame=\(n)");capture.stop();output.stop();exit(6)}
            if status==1 {samples.append(now()-pts)} else {skipped+=1}
            n+=1
        }
        let elapsed=Double(now()-start)/1e6-Double(warm)
        let rendered=sink.lock.withLock{sink.outputs}
        // A successful submission only admits work to the hardware window.
        // Flush the tail before waiting for transport and rendering to catch up.
        guard producer.drain() else { capture.stop(); output.stop(); fail("encoder_drain") }
        if local || reflect {
            // Ending the connection on a fixed delay can cut off valid frames in
            // transit. Count completion after the encoder flush, outside the FPS
            // interval. A missing picture must still fail the exact count below.
            let begin = now()
            let expected = samples.count - Int(producer.discarded)
            while sink.lock.withLock({ sink.outputs }) < expected && now() - begin < 3_000_000 {
                Thread.sleep(forTimeInterval: 0.002)
            }
            print("drain_us=\(now() - begin) expected=\(expected) finished=\(sink.lock.withLock { sink.outputs })")
        } else {
            Thread.sleep(forTimeInterval: 0.25)
        }
        capture.stop()
        output.stop()
        guard done.wait(timeout:.now()+8) == .success else {exit(7)}
        print("strict=\(strict) missed_deadlines=\(missed) planned=\((duration+warm)*hz)")
        print("width=\(w) height=\(h) target_hz=\(hz) duration_s=\(elapsed) warmup_s=\(warm) submitted=\(samples.count) backpressure=\(skipped)")
        print("submit_fps=\(Double(samples.count-initial)/elapsed) \(summary(Array(samples.dropFirst(initial))))")
        if local || reflect {
            print("metal_frames=\(sink.outputs) invalid=\(sink.invalid) fps=\(Double(rendered-decodedStart)/elapsed) \(summary(Array(sink.ages.dropFirst(decodedStart))))")
            let discarded = Int(producer.discarded)
            print("discarded_reference_frames=\(discarded)")
            guard sink.outputs + discarded == samples.count && sink.invalid==0 && sink.ages.allSatisfy({ $0 >= 0 }) else {exit(8)}
        }
        if testServices {
            probe.verify()
            guard !output.input([1]) && !capture.audio(now(), silence) else {fail("post_stop_services")}
        }
        if producer.discarded > 0 && !args.contains("exercise-recovery") {fail("encoded_frames_lost")}
        if samples.count <= hz {exit(9)}
    }
}
