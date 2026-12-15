// One vector master for the app icons, official logos and platform layers.
import AppKit

private let navy = 0x071828, silver = 0xA2ACB0, periwinkle = 0x8088A5
private func color(_ rgb: Int) -> NSColor {
    NSColor(srgbRed: CGFloat(rgb >> 16) / 255, green: CGFloat((rgb >> 8) & 255) / 255,
            blue: CGFloat(rgb & 255) / 255, alpha: 1)
}

private func grain(_ accent: Bool) -> [Int] {
    let side = 256
    var field = [Double](repeating: 0, count: side * side)
        var seed: UInt32 = 0xd31f7a6b

        let octaves = accent ? [(1, 1.14), (4, 5.3), (8, 5.7), (32, 1.3)]
                              : [(1, 0.52), (4, 0.98), (16, 1.05), (64, 1.51)]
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

    let mean = field.reduce(0, +) / Double(field.count)
    return field.map { Int(($0 - mean).rounded()) }
}
private let surfaceGrain = grain(false), waveGrain = grain(true)

func image(width: Int, height: Int, foreground: Int, background: Bool, dark: Bool = true, round: Bool = false) -> Data {
    let context = CGContext(data: nil, width: width, height: height, bitsPerComponent: 8,
        bytesPerRow: 0, space: CGColorSpace(name: CGColorSpace.sRGB)!,
        bitmapInfo: background ? CGImageAlphaInfo.noneSkipLast.rawValue : CGImageAlphaInfo.premultipliedLast.rawValue)!
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = NSGraphicsContext(cgContext: context, flipped: false)
    if background {
        color(dark ? navy : silver).setFill()
        NSRect(x: 0, y: 0, width: width, height: height).fill()
    } else {
        context.clear(CGRect(x: 0, y: 0, width: width, height: height))
    }
    if foreground != 0 {
        let transform = NSAffineTransform()
        transform.translateX(by: Double(width) / 2, yBy: Double(height) / 2)
        transform.scale(by: Double(min(width, height)) / 1024 * (round ? 1.07 : 1.14))
        transform.translateX(by: -512, yBy: -497)
        transform.concat()
        if foreground == 1 || foreground == 3 {
        let fin = NSBezierPath()
        fin.move(to: NSPoint(x: 225, y: 420))
        fin.curve(to: NSPoint(x: 620, y: 785), controlPoint1: NSPoint(x: 388, y: 490), controlPoint2: NSPoint(x: 410, y: 680))
        fin.curve(to: NSPoint(x: 790, y: 420), controlPoint1: NSPoint(x: 580, y: 625), controlPoint2: NSPoint(x: 670, y: 470))
        fin.curve(to: NSPoint(x: 225, y: 420), controlPoint1: NSPoint(x: 560, y: 470), controlPoint2: NSPoint(x: 420, y: 337))
        color(dark ? silver : navy).setFill()
        fin.fill()
        }
        if foreground == 2 || foreground == 3 {
        for baseline in [300.0, 240.0] {
            let wave = NSBezierPath(); wave.move(to: NSPoint(x: 235, y: baseline))
            wave.curve(to: NSPoint(x: 790, y: baseline + 12), controlPoint1: NSPoint(x: 430, y: baseline - 65), controlPoint2: NSPoint(x: 575, y: baseline + 80))
            wave.lineWidth = 20; wave.lineCapStyle = .round
            color(periwinkle).setStroke()
            wave.stroke()
        }
    }
        }
    NSGraphicsContext.restoreGraphicsState()
    // Keep alpha, edges, parallax and system corner masks independent of the texture.
    if min(width, height) > 64, let data = context.data {
        let bytes = data.assumingMemoryBound(to: UInt8.self)
        for y in 0..<height {
            for x in 0..<width {
                let pixel = bytes.advanced(by: y * context.bytesPerRow + 4 * x)
                if !background && pixel[3] < 255 { continue }
                let wave = Int(pixel[2]) - Int(pixel[1]) > 21
                let index = (y % 256) * 256 + x % 256
                let offset = wave ? waveGrain[index] : surfaceGrain[index]
                for channel in 0...2 {
                    let delta = channel == 2 && wave ? Int((Double(offset) * 0.78).rounded()) : offset
                    pixel[channel] = UInt8(clamping: Int(pixel[channel]) + delta)
                }
            }
        }
    }
    return NSBitmapImageRep(cgImage: context.makeImage()!).representation(using: .png, properties: [:])!
}
func json(_ value: Any, at path: URL) throws {
    try FileManager.default.createDirectory(at: path.deletingLastPathComponent(), withIntermediateDirectories: true)
    try JSONSerialization.data(withJSONObject: value, options: [.prettyPrinted, .sortedKeys]).write(to: path)
}
let info: [String: Any] = ["author": "org.glopyglerky.bluefin", "version": 1]
func platforms(_ root: URL) throws {
func catalog(_ path: String) throws -> URL {
    let url = root.appendingPathComponent("apps/bluefin-apple/" + path)
    try json(["info":info], at: url.appendingPathComponent("Contents.json"))
    return url
}
let mac = try catalog("Mac/Resources/Assets.xcassets").appendingPathComponent("BluefinMacIcon.appiconset")
var macImages: [[String: Any]] = []
for size in [16,32,128,256,512] {
    for scale in [1,2] {
        let filename = "Icon-\(size)@\(scale)x.png"
        try json(["info":info], at: mac.appendingPathComponent("Contents.json"))
        try image(width:size*scale,height:size*scale,foreground:3,background:true).write(to:mac.appendingPathComponent(filename))
        macImages.append(["idiom":"mac","size":"\(size)x\(size)","scale":"\(scale)x","filename":filename])
    }
}
// Catalyst uses its iPad idiom for the source icon as well as native Mac slots.
try image(width:1024,height:1024,foreground:3,background:true).write(to:mac.appendingPathComponent("Bluefin.png"))
macImages.append(["idiom":"universal","platform":"ios","size":"1024x1024","filename":"Bluefin.png"])
try json(["info":info,"images":macImages], at: mac.appendingPathComponent("Contents.json"))
let watch = try catalog("Watch/Resources/Assets.xcassets").appendingPathComponent("BluefinWatchIcon.appiconset")
try json(["info":info,"images":[["idiom":"universal","platform":"watchos","size":"1024x1024","filename":"Bluefin.png"]]], at: watch.appendingPathComponent("Contents.json"))
try image(width:1024,height:1024,foreground:3,background:true,round:true).write(to:watch.appendingPathComponent("Bluefin.png"))
let vision = try catalog("Vision/Resources/Assets.xcassets").appendingPathComponent("BluefinVisionIcon.solidimagestack")
try json(["info":info,"layers":[["filename":"Front.solidimagestacklayer"],["filename":"Middle.solidimagestacklayer"],["filename":"Back.solidimagestacklayer"]]], at:vision.appendingPathComponent("Contents.json"))
for (name, foreground, background) in [("Front",1,false),("Middle",2,false),("Back",0,true)] {
    let layer = vision.appendingPathComponent(name + ".solidimagestacklayer")
    try json(["info":info], at:layer.appendingPathComponent("Contents.json"))
    let content = layer.appendingPathComponent("Content.imageset")
    try json(["info":info,"images":[["idiom":"vision","scale":"2x","filename":name + ".png"]]], at:content.appendingPathComponent("Contents.json"))
    try image(width:1024,height:1024,foreground:foreground,background:background,round:true).write(to:content.appendingPathComponent(name + ".png"))
}

}

func appIcons(_ destination: URL, brand: URL?) throws {
try FileManager.default.createDirectory(at: destination, withIntermediateDirectories: true)
try image(width: 1024, height: 1024, foreground: 3, background: true, dark: false).write(to: destination.appendingPathComponent("Bluefin.png"))
try image(width: 1024, height: 1024, foreground: 3, background: true).write(to: destination.appendingPathComponent("Bluefin-dark.png"))
try json(["info": info, "images": [
    ["filename": "Bluefin.png", "idiom": "universal", "platform": "ios", "size": "1024x1024"],
    ["filename": "Bluefin-dark.png", "idiom": "universal", "platform": "ios", "size": "1024x1024",
     "appearances": [["appearance": "luminosity", "value": "dark"]]]
]], at: destination.appendingPathComponent("Contents.json"))
if let brand {
    var assets: [[String: Any]] = []
    for (name, width, height, scales) in [("Small", 400, 240, [1,2]), ("Large", 1280, 768, [1])] {
        let stack = brand.appendingPathComponent(name + ".imagestack", isDirectory: true)
        try json(["info": info, "layers": [["filename":"Foreground.imagestacklayer"],["filename":"Background.imagestacklayer"]]], at: stack.appendingPathComponent("Contents.json"))
        for layer in ["Foreground", "Background"] {
            let folder = stack.appendingPathComponent(layer + ".imagestacklayer/Content.imageset", isDirectory: true)
            var images: [[String:Any]] = []
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            for scale in scales {
                let filename = layer + "@\(scale)x.png"
                try image(width: width * scale, height: height * scale, foreground: layer == "Foreground" ? 3 : 0, background: layer == "Background").write(to: folder.appendingPathComponent(filename))
                images.append(["filename":filename,"idiom":"tv","scale":"\(scale)x"])
            }
            try json(["images":images,"info":info], at: folder.appendingPathComponent("Contents.json"))
        }
        assets.append(["filename":name + ".imagestack","idiom":"tv","role":"primary-app-icon","size":"\(width)x\(height)"])
    }
    let shelf = brand.appendingPathComponent("TopShelf.imageset", isDirectory: true)
    try FileManager.default.createDirectory(at: shelf, withIntermediateDirectories: true)
    var images: [[String: Any]] = []
    for scale in [1,2] {
        let filename = "TopShelf@\(scale)x.png"
        try image(width: 1920 * scale, height: 720 * scale, foreground: 3, background: true).write(to: shelf.appendingPathComponent(filename))
        images.append(["filename":filename,"idiom":"tv","scale":"\(scale)x"])
    }
    try json(["images":images,"info":info], at: shelf.appendingPathComponent("Contents.json"))
    assets.append(["filename":"TopShelf.imageset","idiom":"tv","role":"top-shelf-image","size":"1920x720"])
    try json(["assets":assets,"info":info], at: brand.appendingPathComponent("Contents.json"))
}
}

func exportAll(_ root: URL) throws {
    let apps = root.appendingPathComponent("apps")
    let assets = apps.appendingPathComponent("bluefin-apple/Resources/Assets.xcassets")
    let icons = assets.appendingPathComponent("BluefinIcon.appiconset")
    try appIcons(icons, brand: assets.appendingPathComponent("BluefinTV.brandassets"))
    try platforms(root)
    func write(_ data: Data, _ path: String) throws {
        let output = apps.appendingPathComponent(path)
        try FileManager.default.createDirectory(at: output.deletingLastPathComponent(), withIntermediateDirectories: true)
        try data.write(to: output, options: .atomic)
    }
    for dark in [false, true] {
        let file = dark ? "Bluefin-dark.png" : "Bluefin.png"
        let name = dark ? "dark" : "light"
        let icon = try Data(contentsOf: icons.appendingPathComponent(file))
        try write(icon, "bluefin-apple/Resources/Assets.xcassets/BluefinOfficialLogo.imageset/\(file)")
        try write(icon, "bluefin-universal/assets/bluefin-connect-\(name).png")
        try write(icon, "bluefin-smarttv/vega/assets/image/bluefin-\(name).png")
        try write(icon, "bluefin-smarttv/roku/images/bluefin-mark-\(name).png")
        let resource = dark ? "drawable-night-nodpi" : "drawable-nodpi"
        try write(image(width: 1024, height: 1024, foreground: 3, background: false, dark: dark),
                  "bluefin-android/app/src/main/res/\(resource)/bluefin_official_logo.png")
    }
    for path in ["bluefin-smarttv/web/icon.png", "bluefin-smarttv/vega/assets/image/bluefin.png", "bluefin-universal/assets/bluefin-app-512.png"] {
        try write(image(width: 512, height: 512, foreground: 3, background: true), path)
    }
    for path in ["bluefin-universal/assets/bluefin-mark.png", "bluefin-smarttv/roku/images/bluefin-mark.png"] {
        try write(image(width: 64, height: 64, foreground: 3, background: false), path)
    }
}

let arguments = CommandLine.arguments.dropFirst().map { URL(fileURLWithPath: $0, isDirectory: true) }
guard (1...2).contains(arguments.count) else { fatalError("Supply icon and optional tvOS directories, or --all ROOT") }
switch CommandLine.arguments[1] {
case "--all": try exportAll(arguments[1])
case "--platforms": try platforms(arguments[1])
default: try appIcons(arguments[0], brand: arguments.count == 2 ? arguments[1] : nil)
}
