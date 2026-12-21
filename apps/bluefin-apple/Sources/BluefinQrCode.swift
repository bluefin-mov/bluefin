import SwiftUI
import UIKit

/// Pure presentation of an already-issued payload. Rendering and exporting
/// never create an invitation or start/cancel a sign-in ceremony.
struct BluefinQrCode: View {
    let text: String?
    var expiresAt: Date? = nil
    var compactControls = false
    var maximumArtworkWidth: CGFloat = 320
    var connectionCode: String? = nil
    var showCode: (() -> Void)? = nil
    var sharesLibrary = false
    var preparingCode = false
    var showCodeDisabled = false
    @Environment(\.displayScale) private var scale
    @Environment(\.colorScheme) private var colorScheme
    @State private var image: BluefinQrImage?
    @State private var renderedKey: RenderKey?
    @State private var problem: String?
    @State private var retry = UUID()
    @State private var enlarged = false
    private enum Share: Int, Identifiable {
        case link, code, image
        var id: Int { rawValue }
    }
    @State private var share: Share?
    @State private var copyMessage: String?

    private struct RenderKey: Hashable {
        let text: String
        let appearance: BluefinQrAppearance
        let retry: UUID
    }

    // Only MC1 / BR1 / BR2 capsule grouping is optional. Leave passkey URLs and
    // web links intact because their punctuation is part of the credential.
    static func scanPayload(_ text: String) -> String {
        let prefix = "bluefin://connect/"
        guard ["MC1-", "BR1-", "BR2-"].contains(where: { text.hasPrefix(prefix + $0) }) else { return text }
        return text.replacingOccurrences(of: "-", with: "")
    }

    private var renderKey: RenderKey? {
        text.map { RenderKey(text: $0, appearance: colorScheme == .dark ? .dark : .light, retry: retry) }
    }
    private var currentImage: BluefinQrImage? {
        guard let renderKey, renderedKey == renderKey else { return nil }
        return image
    }

    // Only offer a browser launch for our own device invitations. Account
    // recovery capsules and third-party login URLs keep their original QR.
    static func browserInvitation(_ text: String) -> URL? {
        let prefix = "bluefin://connect/"
        guard text.hasPrefix(prefix + "MC1-") else { return nil }
        let code = text.dropFirst(prefix.count)
        guard code.utf8.count <= 8192,
              code.utf8.allSatisfy({ (48...57).contains($0) || (65...90).contains($0) || $0 == 45 })
        else { return nil }
        return URL(string: "https://bluefin.mov/#bluefin-connect=" + String(code))
    }

    // A short locator alone needs a live comparison on both screens.
    // The local clipboard can carry the same single-use invitation as the QR.
    static func copyInvitation(_ text: String?, code: String?, compact: Bool = false) -> String? {
        guard let text else { return nil }
        if let code {
            guard BluefinShortCode.locator(code)?.count == 6 else { return nil }
        } else if !compact { return nil }
        // A library can own the invitation while this screen is asleep.
        // Its private link does not depend on a phone's public locator.
        return browserInvitation(text)?.absoluteString
    }

    #if !os(tvOS)
    @ViewBuilder private func shareInvitation(_ text: String) -> some View {
        if Self.browserInvitation(text) != nil {
            Button("Share private link") { share = .link }
            if displayCode != nil { Button("Share code") { share = .code } }
        }
    }
    #endif

    private var displayCode: String? {
        guard let connectionCode, BluefinShortCode.peer(connectionCode) != nil ||
                BluefinShortCode.locator(connectionCode) != nil else { return nil }
        return connectionCode
    }

    private func manualCode(_ code: String) -> some View {
        Text(code)
            .font(.system(.title2, design: .monospaced).bold())
            .multilineTextAlignment(.center)
            .fixedSize(horizontal: false, vertical: true)
            .privacySensitive()
            .accessibilityIdentifier("bluefinManualCode")
    }

    var body: some View {
        VStack(spacing: 12) {
            Group {
                if let image = currentImage {
                    // Show the same full-size, high contrast matrix we export.
                    // A dense invitation cannot be shrunk into a logo on TV.
                    artwork(image)
                } else {
                    BluefinVectorArtwork()
                }
            }
                .frame(maxWidth: maximumArtworkWidth)
                .padding(compactControls ? 0 : 12)
                .background(BluefinStyle.background)
                .contentShape(Rectangle())
                #if !os(tvOS)
                .onTapGesture {
                    if currentImage != nil { enlarged = true }
                    else if text == nil, !sharesLibrary, !preparingCode, !showCodeDisabled { showCode?() }
                }
                #endif
            if let connectionCode = displayCode {
                manualCode(connectionCode)
                if let expiresAt {
                    Text("Code expires at \(expiresAt, style: .time)")
                        .font(.footnote).foregroundStyle(.secondary)
                }
            } else if let expiresAt, text != nil {
                Text("Invitation expires at \(expiresAt, style: .time)")
                    .font(.footnote).foregroundStyle(.secondary)
            }
            #if !os(tvOS)
            if let invitation = Self.copyInvitation(text, code: displayCode, compact: compactControls) {
                Button("Copy for Bluefin") {
                    copyText(invitation, message: "Private invitation copied. Paste in Bluefin and tap Connect.")
                }
                .accessibilityIdentifier("bluefinCopyInvitation")
                Text("Copies a private, single-use link on this device. Only paste it into Bluefin.")
                    .font(.footnote).foregroundStyle(.secondary)
            } else if let connectionCode = displayCode {
                Button("Copy connection code") { copyText(connectionCode, message: "Connection code copied.") }
            }
            #endif
            if let image = currentImage, let text {
                if compactControls { Text("Scan with bluefin Connect").font(.headline) }
                else { wordmark }
                if compactControls {
                    #if !os(tvOS)
                    Menu {
                        shareInvitation(text)
                        if let code = displayCode, Self.copyInvitation(text, code: code) != nil {
                            Button("Copy six characters only") { copyText(code, message: "Code copied. Compare both screens.") }
                        }
                        Button("Enlarge QR code") { enlarged = true }
                        Button("Share QR image") { share = .image }
                        Button("Copy QR image") { copyImage(image.png) }
                        Button("Copy invitation link") { copyText(Self.browserInvitation(text)?.absoluteString ?? text, message: "Invitation link copied.") }
                    } label: { Label("QR options", systemImage: "ellipsis.circle") }
                    #else
                    Button("Enlarge QR code") { enlarged = true }
                    #endif
                } else {
                    Button("Enlarge QR code") { enlarged = true }
                    #if !os(tvOS)
                    shareInvitation(text)
                    Button("Share QR image") { share = .image }
                    Button("Copy QR image") { copyImage(image.png) }
                    #endif
                }
            } else if text == nil, let showCode {
                Button(action: showCode) {
                    if preparingCode { ProgressView("Preparing code") }
                    else { Text(sharesLibrary ? "Show code and share library" : "Show my code").font(.headline) }
                }
                .disabled(preparingCode || showCodeDisabled)
                .accessibilityLabel(sharesLibrary ? "Show code and share library" : "Show my device code")
                .accessibilityIdentifier("bluefinConnectShowCode")
            } else {
                imageStatus
            }
            if let copyMessage { Text(copyMessage).font(.footnote).foregroundStyle(.secondary) }
        }
        .bluefinActionStyle()
        .task(id: renderKey) {
            guard !Task.isCancelled else { return }
            if let renderKey { await render(renderKey) }
            else { image = nil; renderedKey = nil; problem = nil; copyMessage = nil }
        }
        .onChange(of: text) { _ in
            enlarged = false; share = nil
        }
        .sheet(isPresented: $enlarged) {
            expandedCode
        }
        #if !os(tvOS)
        .sheet(item: $share) { choice in
            switch choice {
            case .link:
                if let text, let link = Self.browserInvitation(text) { BluefinQrShare(item: link) }
            case .code:
                if let code = displayCode { BluefinQrShare(item: code) }
            case .image:
                if let image = currentImage { BluefinQrShare(item: BluefinQrPngShareItem(png: image.png)) }
            }
        }
        #endif
    }

    private var wordmark: some View {
        Text("bluefin").font(.system(.headline, design: .rounded).bold())
            .foregroundStyle(BluefinStyle.text).accessibilityHidden(true)
    }

    private func artwork(_ image: BluefinQrImage) -> some View {
        GeometryReader { proxy in
            let available = min(proxy.size.width, proxy.size.height)
            let modules = CGFloat(image.image.width) / CGFloat(BluefinQrDrawing.pixelsPerModule)
            let pitch = floor(available * scale / modules)
            let size = pitch >= 3 ? pitch * modules / scale : available
            Image(decorative: image.image, scale: 1)
                .resizable().interpolation(.none)
                .frame(width: size, height: size)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .aspectRatio(1, contentMode: .fit)
        .accessibilityHidden(true)
    }

    @ViewBuilder private var imageStatus: some View {
        if let problem {
            Text(problem).font(.footnote).foregroundStyle(.secondary)
            Button("Try again") { retry = UUID() }
        } else {
            ProgressView("Preparing connection code")
        }
    }

    private var expandedCode: some View {
        VStack(spacing: 16) {
            HStack {
                wordmark
                Spacer()
                Button("Done") { enlarged = false }.bluefinActionStyle()
            }.padding(.horizontal, 20).padding(.top, 16)
            if let image = currentImage {
                artwork(image).frame(maxWidth: .infinity, maxHeight: .infinity)
                if let displayCode { manualCode(displayCode) }
            } else {
                imageStatus.frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .padding(.bottom, 16)
        #if os(tvOS)
        // Keep the enlarged symbol inside the TV sheet.
        .frame(
            width: min(640, max(1, UIScreen.main.bounds.width - 80)),
            height: min(800, max(1, UIScreen.main.bounds.height - 80))
        )
        #endif
        .background(BluefinBackground())
        .foregroundStyle(BluefinStyle.text).tint(BluefinStyle.accent)
    }

    @MainActor private func render(_ key: RenderKey) async {
        guard !Task.isCancelled else { return }
        if renderedKey == key, image != nil { return }
        image = nil; renderedKey = nil; problem = nil; copyMessage = nil
        do {
            // The stock camera on a phone without Bluefin can open the same
            // one-time invitation displayed on an Apple TV or another phone.
            let payload = Self.browserInvitation(key.text)?.absoluteString ?? Self.scanPayload(key.text)
            let rendered = try await RustBridge.qrPresentation(for: payload, appearance: key.appearance)
            try Task.checkCancellation()
            guard key == renderKey else { return }
            let symbol = try rendered.vector.scanImage()
            guard let png = UIImage(cgImage: symbol).pngData() else { throw BluefinQrVectorError.invalidDrawing }
            image = BluefinQrImage(image: symbol, png: png, vector: rendered.vector)
            renderedKey = key
        } catch is CancellationError {} catch {
            guard !Task.isCancelled, key == renderKey else { return }
            problem = error.localizedDescription
        }
    }

    #if !os(tvOS)
    @MainActor private func copyText(_ value: String, message: String) {
        // Only the public locator may travel via Universal Clipboard.
        let local = BluefinShortCode.locator(value)?.count != 6
        var options: [UIPasteboard.OptionsKey: Any] = [.localOnly: local]
        if let expiresAt { options[.expirationDate] = expiresAt }
        UIPasteboard.general.setItems([["public.utf8-plain-text": value]], options: options)
        copyMessage = message
    }
    @MainActor private func copyImage(_ png: Data) {
        var options: [UIPasteboard.OptionsKey: Any] = [.localOnly: true]
        if let expiresAt { options[.expirationDate] = expiresAt }
        UIPasteboard.general.setItems([["public.png": png]], options: options)
        copyMessage = "QR image copied."
    }
    #endif
}

#if !os(tvOS)
/// Supplies the original PNG to the chosen share action without re-encoding it.
@MainActor final class BluefinQrPngShareItem: NSObject, UIActivityItemSource {
    let png: Data

    init(png: Data) {
        self.png = png
        super.init()
    }

    func activityViewControllerPlaceholderItem(_ activityViewController: UIActivityViewController) -> Any {
        png
    }

    func activityViewController(_ activityViewController: UIActivityViewController,
                                itemForActivityType activityType: UIActivity.ActivityType?) -> Any? {
        png
    }

    func activityViewController(_ activityViewController: UIActivityViewController,
                                dataTypeIdentifierForActivityType activityType: UIActivity.ActivityType?) -> String {
        "public.png"
    }
}

private struct BluefinQrShare: UIViewControllerRepresentable {
    let item: Any
    func makeUIViewController(context: Context) -> UIActivityViewController {
        UIActivityViewController(activityItems: [item], applicationActivities: nil)
    }
    func updateUIViewController(_ controller: UIActivityViewController, context: Context) {}
}
#endif
