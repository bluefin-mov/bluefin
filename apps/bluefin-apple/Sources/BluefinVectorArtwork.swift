import SwiftUI
import CoreGraphics

/// A bounded drawing description from the same Rust encoder used for PNG/SVG exports.
/// Cell coordinates are relative to origin, in units of step. They never encode a new invitation.
struct BluefinQrVector: Decodable, Sendable {
    let version: Int
    let viewBox: [Double]
    let origin: [Double]
    let step: Double
    let decorations: [[Int]]
    let squareModules: [[Int]]
    let roundedModules: [[Int]]
    let background: [Int]
    let paper: [Int]
    let ink: [Int]
    let accent: [Int]
}

enum BluefinQrVectorError: LocalizedError {
    case invalidDrawing
    var errorDescription: String? { "The connection image could not be displayed." }
}

/// Immutable paths and cell origins are prepared when the QR response arrives.
/// Payload boundaries are aligned to the current device pixel grid while drawing.
struct BluefinQrDrawing {
    let origin: CGPoint
    let step: CGFloat
    let decorations: CGPath
    let squareModules: CGPath
    let roundedModules: CGPath
    let moduleOrigins: [CGPoint]
    let background: CGColor
    let paper: CGColor
    let ink: CGColor
    let accent: CGColor

    init(_ vector: BluefinQrVector) throws {
        let groups = [vector.decorations, vector.squareModules, vector.roundedModules]
        let colors = [vector.background, vector.paper, vector.ink, vector.accent]
        guard vector.version == 1, vector.viewBox == [200, 210, 610, 610],
              vector.origin.count == 2, vector.origin.allSatisfy({ $0.isFinite }),
              (200...810).contains(vector.origin[0]), (210...820).contains(vector.origin[1]),
              vector.step.isFinite, vector.step > 0, vector.step <= 20,
              groups.reduce(0, { $0 + $1.count }) <= 262_144,
              !vector.squareModules.isEmpty,
              groups.allSatisfy({ $0.allSatisfy { $0.count == 2 && $0.allSatisfy { (-4096...4096).contains($0) } } }),
              colors.allSatisfy({ $0.count == 3 && $0.allSatisfy { (0...255).contains($0) } }) else {
            throw BluefinQrVectorError.invalidDrawing
        }
        origin = CGPoint(x: vector.origin[0], y: vector.origin[1])
        step = vector.step
        decorations = Self.cells(vector.decorations, rounded: true)
        squareModules = Self.cells(vector.squareModules, rounded: false)
        // At display densities near one pixel per module, square payload cells
        // preserve their full encoded area. Decorative cells remain rounded.
        roundedModules = Self.cells(vector.roundedModules, rounded: false)
        moduleOrigins = (vector.squareModules + vector.roundedModules).map {
            CGPoint(x: $0[0], y: $0[1])
        }
        background = Self.color(vector.background)
        paper = Self.color(vector.paper)
        ink = Self.color(vector.ink)
        accent = Self.color(vector.accent)
    }

    /// Render only the encoded matrix. Both the displayed image and the exported PNG
    /// use whole black cells and a white, four-module margin on every side.
    static let pixelsPerModule = 8
    func scanImage() throws -> CGImage {
        let pixelsPerModule = Self.pixelsPerModule
        let bounds = squareModules.boundingBoxOfPath.union(roundedModules.boundingBoxOfPath)
        let modules = Int(bounds.width)
        guard bounds.origin == .zero, bounds.width == bounds.height,
              (21...177).contains(modules), (modules - 21).isMultiple(of: 4) else { throw BluefinQrVectorError.invalidDrawing }
        let side = (modules + 8) * pixelsPerModule
        guard let context = CGContext(data: nil, width: side, height: side, bitsPerComponent: 8,
                                      bytesPerRow: 0, space: CGColorSpaceCreateDeviceGray(),
                                      bitmapInfo: CGImageAlphaInfo.none.rawValue) else {
            throw BluefinQrVectorError.invalidDrawing
        }
        context.setShouldAntialias(false)
        context.setFillColor(gray: 1, alpha: 1)
        context.fill(CGRect(x: 0, y: 0, width: side, height: side))
        context.translateBy(x: 0, y: CGFloat(side))
        context.scaleBy(x: CGFloat(pixelsPerModule), y: -CGFloat(pixelsPerModule))
        context.translateBy(x: 4, y: 4)
        context.setFillColor(gray: 0, alpha: 1)
        context.addPath(squareModules)
        context.addPath(roundedModules)
        context.fillPath()
        guard let image = context.makeImage() else { throw BluefinQrVectorError.invalidDrawing }
        return image
    }

    private static func cells(_ coordinates: [[Int]], rounded: Bool) -> CGPath {
        let path = CGMutablePath()
        for cell in coordinates {
            let rect = CGRect(x: cell[0], y: cell[1], width: 1, height: 1)
            if rounded { path.addRoundedRect(in: rect, cornerWidth: 0.32, cornerHeight: 0.32) }
            else { path.addRect(rect) }
        }
        return path
    }

    private static func color(_ rgb: [Int]) -> CGColor {
        CGColor(srgbRed: CGFloat(rgb[0]) / 255, green: CGFloat(rgb[1]) / 255,
                blue: CGFloat(rgb[2]) / 255, alpha: 1)
    }
}

/// The original cubic paths, using the Rust QR renderer's cropped canvas for both states.
/// Keeping one transform also keeps the waves stationary when the fin becomes a QR code.
enum BluefinBrandDrawing {
    static let canvas = CGRect(x: 200, y: 210, width: 610, height: 610)
    static let ink = BluefinStyle.uiColor(BluefinStyle.navy).cgColor
    static let paper = BluefinStyle.uiColor(BluefinStyle.silver).cgColor
    static let accent = BluefinStyle.uiColor(BluefinStyle.periwinkle).cgColor

    static let fin: CGPath = {
        let path = CGMutablePath()
        path.move(to: CGPoint(x: 225, y: 604))
        path.addCurve(to: CGPoint(x: 620, y: 239), control1: CGPoint(x: 388, y: 534), control2: CGPoint(x: 410, y: 344))
        path.addCurve(to: CGPoint(x: 790, y: 604), control1: CGPoint(x: 580, y: 399), control2: CGPoint(x: 670, y: 554))
        path.addCurve(to: CGPoint(x: 225, y: 604), control1: CGPoint(x: 560, y: 554), control2: CGPoint(x: 420, y: 687))
        path.closeSubpath()
        return path
    }()

    static let waves: CGPath = {
        let path = CGMutablePath()
        for baseline in [724.0, 784.0] {
            path.move(to: CGPoint(x: 235, y: baseline))
            path.addCurve(to: CGPoint(x: 790, y: baseline - 12),
                          control1: CGPoint(x: 430, y: baseline + 65),
                          control2: CGPoint(x: 575, y: baseline - 80))
        }
        return path
    }()

    /// Center a regular pitch in the mark. Dense symbols need fractional
    /// pitches on compact displays. Round to whole pixels when space permits.
    private static func matrixPlacement(_ qr: BluefinQrDrawing, in context: CGContext) -> (origin: CGPoint, step: CGFloat) {
        let cells = qr.squareModules.boundingBoxOfPath.union(qr.roundedModules.boundingBoxOfPath)
        let original = CGRect(x: qr.origin.x + cells.minX * qr.step,
                              y: qr.origin.y + cells.minY * qr.step,
                              width: cells.width * qr.step, height: cells.height * qr.step)
        let first = context.convertToDeviceSpace(CGPoint(x: original.minX, y: original.minY))
        let xUnit = context.convertToDeviceSpace(CGPoint(x: original.minX + 1, y: original.minY))
        let yUnit = context.convertToDeviceSpace(CGPoint(x: original.minX, y: original.minY + 1))
        let xAxis = CGPoint(x: xUnit.x - first.x, y: xUnit.y - first.y)
        let yAxis = CGPoint(x: yUnit.x - first.x, y: yUnit.y - first.y)
        let scale = abs(xAxis.x)
        guard scale.isFinite, scale > 0, abs(xAxis.y) < 0.000001, abs(yAxis.x) < 0.000001,
              abs(abs(yAxis.y) - scale) < 0.000001 else { return (qr.origin, qr.step) }
        let pitch = qr.step * scale
        let candidate: CGFloat = pitch < 1.5 ? 10.0 / 7.0 : pitch.rounded()
        guard abs(pitch - candidate) / pitch <= 0.12 else { return (qr.origin, qr.step) }
        let size = CGSize(width: cells.width * candidate, height: cells.height * candidate)
        let center = context.convertToDeviceSpace(CGPoint(x: original.midX, y: original.midY))
        let corner = CGPoint(x: (center.x - (xAxis.x > 0 ? 1 : -1) * size.width / 2).rounded(),
                             y: (center.y - (yAxis.y > 0 ? 1 : -1) * size.height / 2).rounded())
        let origin = context.convertToUserSpace(corner)
        let step = candidate / scale
        let adjusted = CGRect(x: origin.x, y: origin.y,
                              width: cells.width * step, height: cells.height * step)
        guard canvas.contains(adjusted.insetBy(dx: -4 * step, dy: -4 * step)) else {
            return (qr.origin, qr.step)
        }
        return (CGPoint(x: origin.x - cells.minX * step, y: origin.y - cells.minY * step), step)
    }

    /// Adjacent cells use the same rounded device boundary, keeping white gaps
    /// open when the chosen matrix pitch falls between device pixels.
    private static func pixelAlignedModules(_ qr: BluefinQrDrawing, in context: CGContext) -> CGPath? {
        let placement = matrixPlacement(qr, in: context)
        let first = context.convertToDeviceSpace(placement.origin)
        let xUnit = context.convertToDeviceSpace(CGPoint(x: placement.origin.x + 1, y: placement.origin.y))
        let yUnit = context.convertToDeviceSpace(CGPoint(x: placement.origin.x, y: placement.origin.y + 1))
        let xAxis = CGPoint(x: xUnit.x - first.x, y: xUnit.y - first.y)
        let yAxis = CGPoint(x: yUnit.x - first.x, y: yUnit.y - first.y)
        guard first.x.isFinite, first.y.isFinite, xAxis.x.isFinite, yAxis.y.isFinite,
              abs(xAxis.x) > 0, abs(yAxis.y) > 0,
              abs(xAxis.y) < 0.000001, abs(yAxis.x) < 0.000001 else { return nil }
        let path = CGMutablePath()
        for cell in qr.moduleOrigins {
            // Compute shared boundaries from their integer index, never by
            // repeatedly adding a rounded pitch or a preceding cell's edge.
            let lower = context.convertToDeviceSpace(CGPoint(
                x: placement.origin.x + cell.x * placement.step,
                y: placement.origin.y + cell.y * placement.step))
            let upper = context.convertToDeviceSpace(CGPoint(
                x: placement.origin.x + (cell.x + 1) * placement.step,
                y: placement.origin.y + (cell.y + 1) * placement.step))
            let a = context.convertToUserSpace(CGPoint(x: lower.x.rounded(), y: lower.y.rounded()))
            let b = context.convertToUserSpace(CGPoint(x: upper.x.rounded(), y: upper.y.rounded()))
            let rect = CGRect(x: min(a.x, b.x), y: min(a.y, b.y),
                              width: abs(b.x - a.x), height: abs(b.y - a.y))
            if rect.width > 0 && rect.height > 0 { path.addRect(rect) }
        }
        return path
    }

    static func draw(in context: CGContext, rect: CGRect, dark: Bool, qr: BluefinQrDrawing? = nil) {
        let side = min(rect.width, rect.height)
        guard side > 0 else { return }
        context.saveGState()
        defer { context.restoreGState() }
        context.translateBy(x: rect.midX - side / 2, y: rect.midY - side / 2)
        context.scaleBy(x: side / canvas.width, y: side / canvas.height)
        context.translateBy(x: -canvas.minX, y: -canvas.minY)
        context.setAllowsAntialiasing(true)
        context.setShouldAntialias(true)
        // A plain mark floats on the current material. Only a QR needs a paper field.
        if let qr {
            context.setFillColor(qr.background)
            context.fill(canvas)
        }
        context.setFillColor(qr?.paper ?? (dark ? paper : ink))
        context.addPath(fin)
        context.fillPath()

        if let qr {
            // Only ornament is clipped. Square payload cells share pixel-aligned
            // boundaries while the fin, ornament and waves retain their transform.
            context.saveGState()
            context.addPath(fin)
            context.clip()
            context.translateBy(x: qr.origin.x, y: qr.origin.y)
            context.scaleBy(x: qr.step, y: qr.step)
            // Preserve the original outline without competing with the three
            // finder patterns. Decorative cells never enter the quiet zone.
            context.setAlpha(0.24)
            context.setFillColor(qr.ink)
            context.addPath(qr.decorations)
            context.fillPath()
            context.restoreGState()

            context.saveGState()
            let bounds = qr.squareModules.boundingBoxOfPath.union(qr.roundedModules.boundingBoxOfPath)
            let placement = matrixPlacement(qr, in: context)
            let clear = bounds.insetBy(dx: -4, dy: -4)
            context.setFillColor(qr.paper)
            context.fill(CGRect(x: placement.origin.x + clear.minX * placement.step,
                                y: placement.origin.y + clear.minY * placement.step,
                                width: clear.width * placement.step, height: clear.height * placement.step))
            context.setFillColor(qr.ink)
            context.setShouldAntialias(false)
            if let modules = pixelAlignedModules(qr, in: context) {
                context.addPath(modules)
            } else {
                context.translateBy(x: qr.origin.x, y: qr.origin.y)
                context.scaleBy(x: qr.step, y: qr.step)
                context.addPath(qr.roundedModules)
                context.addPath(qr.squareModules)
            }
            context.fillPath()
            context.restoreGState()
        }

        context.setShouldAntialias(true)
        context.setStrokeColor(qr?.accent ?? accent)
        context.setLineWidth(20)
        context.setLineCap(.round)
        context.addPath(waves)
        context.strokePath()
    }
}

struct BluefinVectorArtwork: View {
    var qr: BluefinQrDrawing? = nil
    @Environment(\.colorScheme) private var colorScheme

    var body: some View {
        Canvas { context, size in
            context.withCGContext { cg in
                BluefinBrandDrawing.draw(in: cg, rect: CGRect(origin: .zero, size: size),
                                         dark: colorScheme == .dark, qr: qr)
            }
        }
        .aspectRatio(1, contentMode: .fit)
        .accessibilityHidden(true)
    }
}
