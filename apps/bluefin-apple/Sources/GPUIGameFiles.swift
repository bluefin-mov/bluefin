#if os(iOS)
import CoreFoundation
import CryptoKit
import Foundation
import UIKit
import WebKit

enum GPUIGameFileRules {
    struct Record: Sendable { let title: String; let url: URL; let digest: String; let kind: String; let limit: Int }
    static func sourceURL(_ raw: String, relativeTo base: URL? = nil) -> URL? {
        guard !raw.isEmpty, raw.utf8.count <= 2048, !raw.contains("\\"),
              !raw.unicodeScalars.contains(where: { CharacterSet.whitespacesAndNewlines.contains($0) || CharacterSet.controlCharacters.contains($0) }),
              let url = URL(string:raw,relativeTo:base)?.absoluteURL, url.scheme == "https", url.host?.isEmpty == false,
              url.user == nil, url.password == nil, url.query == nil, url.fragment == nil else { return nil }
        if let base, (url.host?.lowercased() != base.host?.lowercased() || (url.port ?? 443) != (base.port ?? 443)) { return nil }
        return url
    }
    private static func safeTitle(_ title: String, limit: Int) -> Bool {
        !title.trimmingCharacters(in:.whitespacesAndNewlines).isEmpty && title.utf16.count <= limit &&
            !title.unicodeScalars.contains { CharacterSet.controlCharacters.contains($0) || (0x202A...0x202E).contains($0.value) || (0x2066...0x2069).contains($0.value) }
    }
    private static func versionOne(_ value: Any?) -> Bool {
        guard let n = value as? NSNumber, CFGetTypeID(n) != CFBooleanGetTypeID() else { return false }
        return n.doubleValue == 1
    }
    static func records(_ data: Data, base: URL) throws -> [Record] {
        guard data.count <= 65536, let obj = try JSONSerialization.jsonObject(with:data) as? [String:Any],
              Set(obj.keys) == ["version","games"], versionOne(obj["version"]),
              let games = obj["games"] as? [[String:Any]], games.count <= 128 else { throw URLError(.cannotParseResponse) }
        return try games.map { game in
            guard Set(game.keys) == ["title","url","sha256"], let title = game["title"] as? String, safeTitle(title,limit:72),
                  let raw = game["url"] as? String, let url = sourceURL(raw,relativeTo:base),
                  let digest = game["sha256"] as? String, digest.count == 64,
                  digest.utf8.allSatisfy({ (48...57).contains($0) || (97...102).contains($0) }) else { throw URLError(.cannotParseResponse) }
            let kind: String, limit: Int
            switch url.pathExtension.lowercased() {
            case "ch8": kind = "chip"; limit = 3584
            case "sc8", "sch8": kind = "schip"; limit = 3584
            case "nes": kind = "nes"; limit = 2097168
            case "gb", "gbc": kind = "handheld"; limit = 8388608
            case "sms": kind = "sms"; limit = 4194304
            case "gg": kind = "gamegear"; limit = 4194304
            case "sg", "sg1000": kind = "sg1000"; limit = 4194304
            case "pce": kind = "pce"; limit = 4194304
            case "bluefin-level": kind = "level"; limit = 4096
            default: throw URLError(.unsupportedURL)
            }
            return Record(title:title,url:url,digest:digest,kind:kind,limit:limit)
        }
    }
    private static func integer(_ value: Any, maximum: UInt64) -> UInt64? {
        guard let n = value as? NSNumber, CFGetTypeID(n) != CFBooleanGetTypeID(),
              !["d","f"].contains(String(cString:n.objCType)),
              (String(cString:n.objCType) == "Q" || n.int64Value >= 0), n.uint64Value <= maximum else { return nil }
        return n.uint64Value
    }
    static func progress(_ text: String) -> Bool {
        guard text.utf8.count <= 65536,
              let values = try? JSONSerialization.jsonObject(with:Data(text.utf8)) as? [Any],
              (2...6).contains(values.count), integer(values[1],maximum:UInt64(UInt32.max)) != nil else { return false }
        if !(values[0] is NSNull) {
            guard let light = values[0] as? [Any], light.count == 3,
                  integer(light[0],maximum:UInt64(UInt32.max)) != nil,
                  let moves = integer(light[1],maximum:UInt64(UInt32.max)),
                  let turns = light[2] as? [Any], turns.count == 16 else { return false }
            let rotations = turns.compactMap { integer($0,maximum:3) }
            guard rotations.count == 16 else { return false }
            let total = rotations.reduce(0,+)
            guard moves >= total, (moves-total)%4 == 0 else { return false }
        }
        if values.count > 2 && integer(values[2],maximum:UInt64.max) == nil { return false }
        if values.count > 3 {
            guard let draft = values[3] as? String, draft.isEmpty || level(draft,playable:false) != nil else { return false }
        }
        if values.count > 4 {
            guard let levels = values[4] as? [String], levels.count <= 24,
                  levels.allSatisfy({ level($0) != nil }) else { return false }
        }
        if values.count > 5 {
            guard let links = values[5] as? [Any], links.count <= 16,
                  links.allSatisfy({ value in
                      if let raw = value as? String { return sourceURL(raw) != nil }
                      guard let entry = value as? [String:Any], Set(entry.keys) == ["address","automatic"],
                            let raw = entry["address"] as? String, sourceURL(raw) != nil,
                            let automatic = entry["automatic"] as? NSNumber,
                            CFGetTypeID(automatic) == CFBooleanGetTypeID() else { return false }
                      return automatic.boolValue
                  }) else { return false }
        }
        return true
    }
    static func level(_ text: String, playable: Bool = true) -> Data? {
        let data = Data(text.utf8)
        guard data.count <= 4096, let obj = try? JSONSerialization.jsonObject(with:data) as? [String:Any],
              Set(obj.keys) == ["version","kind","title","rows"], versionOne(obj["version"]),
              obj["kind"] as? String == "bluefin-maze", let title = obj["title"] as? String, safeTitle(title,limit:48),
              let rows = obj["rows"] as? [String], rows.count == 8,
              rows.allSatisfy({ $0.utf8.count == 8 && $0.utf8.allSatisfy { [UInt8(46),35,42,83,69].contains($0) } }) else { return nil }
        if !playable { return data }
        let cells = rows.flatMap { Array($0.utf8) }
        guard cells.filter({ $0 == 83 }).count == 1, cells.filter({ $0 == 69 }).count == 1,
              cells.contains(42), let start = cells.firstIndex(of:83) else { return nil }
        var visited: Set<Int> = [start], pending = [start]
        while let i = pending.popLast() {
            for j in [i-8,i+8,i-1,i+1] where (0..<64).contains(j) && abs(i%8-j%8) <= 1 && cells[j] != 35 {
                if visited.insert(j).inserted { pending.append(j) }
            }
        }
        guard cells.indices.allSatisfy({ ![UInt8(42),69].contains(cells[$0]) || visited.contains($0) }) else { return nil }
        return data
    }
}

// Restoring preferences cannot authorize network reads. Only a native
// confirmation writes this separate local grant, bound to exact address bytes.
@MainActor final class GPUIGameSyncGrants {
    private let defaults: UserDefaults
    private let storage = "bluefin.gpui.gameSourceSync.v1"
    init(defaults: UserDefaults = .standard) { self.defaults = defaults }
    private func digest(_ address: String) -> String? {
        guard GPUIGameFileRules.sourceURL(address) != nil else { return nil }
        return SHA256.hash(data:Data(address.utf8)).map { String(format:"%02x",$0) }.joined()
    }
    private var keys: [String] {
        guard let saved = defaults.array(forKey:storage) as? [String], saved.count <= 16,
              saved.allSatisfy({ $0.count == 64 && $0.utf8.allSatisfy { (48...57).contains($0) || (97...102).contains($0) } }) else { return [] }
        return saved
    }
    func permits(_ address: String) -> Bool {
        guard let key = digest(address) else { return false }
        return keys.contains(key)
    }
    @discardableResult func approve(_ address: String) -> Bool {
        guard let key = digest(address) else { return false }
        var saved = keys
        if saved.contains(key) { return true }
        guard saved.count < 16 else { return false }
        saved.append(key); defaults.set(saved,forKey:storage)
        return true
    }
    func revoke(_ address: String) {
        guard let key = digest(address) else { return }
        defaults.set(keys.filter { $0 != key },forKey:storage)
    }
}

private final class GPUIGameRedirects: NSObject, URLSessionTaskDelegate, @unchecked Sendable {
    func urlSession(_ session: URLSession, task: URLSessionTask, willPerformHTTPRedirection response: HTTPURLResponse,
                    newRequest request: URLRequest, completionHandler: @escaping (URLRequest?) -> Void) { completionHandler(nil) }
}

@MainActor final class GPUIGameFiles {
    private var task: Task<Void,Never>?
    private let syncGrants = GPUIGameSyncGrants()
    private var syncingAddress: String?
    private var generation = UUID()
    private weak var dialog: UIViewController?
    private var exportFolder: URL?
    private var promptReply: ((String?) -> Void)?
    func cancel(includeShare: Bool = true) {
        generation = UUID(); task?.cancel(); task = nil; syncingAddress = nil
        let reply = promptReply; promptReply = nil; reply?(nil)
        if includeShare || exportFolder == nil {
            dialog?.dismiss(animated:false); dialog = nil; removeExport()
        }
    }
    private func removeExport() {
        if let exportFolder { try? FileManager.default.removeItem(at:exportFolder) }
        exportFolder = nil
    }
    private func presenter(_ view: WKWebView) -> UIViewController? {
        guard view.window?.isKeyWindow == true, UIApplication.shared.applicationState == .active,
              let root = view.window?.rootViewController else { return nil }
        var top = root
        while let shown = top.presentedViewController { top = shown }
        return top.isBeingDismissed ? nil : top
    }
    private func ask(_ view: WKWebView, address: String?, automatic: Bool = false) async -> String? {
        guard let presenter = presenter(view), dialog == nil else { return nil }
        return await withCheckedContinuation { continuation in
            promptReply = { continuation.resume(returning:$0) }
            let source = address.flatMap { GPUIGameFileRules.sourceURL($0) }
            let message = automatic ? "Read games from \(address ?? "") when Games opens and periodically while browsing? You can stop updates in My games. Use games you have permission to play." : source.map { "Read games from \($0.host ?? "")? Use games you have permission to play." } ?? "Enter the HTTPS address of a .bluefin-games source you have permission to use."
            let alert = UIAlertController(title:automatic ? "Keep this game source up to date?" : address == nil ? "Add game source" : "Import games?",
                message:message,preferredStyle:.alert)
            if address == nil { alert.addTextField { field in field.placeholder = "https://games.example.org/library.bluefin-games"; field.keyboardType = .URL; field.autocapitalizationType = .none; field.autocorrectionType = .no } }
            let finish: (String?) -> Void = { [weak self] value in
                guard let self else { return }
                let reply = self.promptReply; self.promptReply = nil; self.dialog = nil; reply?(value)
            }
            alert.addAction(UIAlertAction(title:"Cancel",style:.cancel) { _ in finish(nil) })
            alert.addAction(UIAlertAction(title:automatic ? "Allow updates" : "Import",style:.default) { [weak alert] _ in finish(address ?? alert?.textFields?.first?.text) })
            dialog = alert; presenter.present(alert,animated:true)
        }
    }
    nonisolated private static func read(_ url: URL, limit: Int, session: URLSession) async throws -> Data {
        try Task.checkCancellation()
        var request = URLRequest(url:url); request.timeoutInterval = 15; request.cachePolicy = .reloadIgnoringLocalCacheData
        let (bytes,response) = try await session.bytes(for:request)
        guard let response = response as? HTTPURLResponse, response.statusCode == 200,
              response.url == url, response.expectedContentLength <= Int64(limit) else { throw URLError(.badServerResponse) }
        var data = Data()
        for try await byte in bytes {
            guard data.count < limit else { throw URLError(.dataLengthExceedsMaximum) }
            data.append(byte)
            if data.count % 16384 == 0 { try Task.checkCancellation() }
        }
        try Task.checkCancellation(); return data
    }
    func receive(_ input: [String:Any], view: WKWebView, reply: @escaping (Any?,String?) -> Void) {
        guard let op = input["op"] as? String else { reply(nil,"Invalid game action"); return }
        if op == "cancel" { cancel(includeShare:false); reply(["ok":true],nil); return }
        if op == "export" {
            guard Set(input.keys) == ["op","data"], let text = input["data"] as? String,
                  let data = GPUIGameFileRules.level(text), let presenter = presenter(view), dialog == nil else { reply(nil,"No playable level to share"); return }
            do {
                removeExport()
                let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString,isDirectory:true)
                try FileManager.default.createDirectory(at:folder,withIntermediateDirectories:true); exportFolder = folder
                let file = folder.appendingPathComponent("maze.bluefin-level"); try data.write(to:file,options:.atomic)
                let share = UIActivityViewController(activityItems:[file],applicationActivities:nil)
                share.popoverPresentationController?.sourceView = view
                share.popoverPresentationController?.sourceRect = CGRect(x:view.bounds.midX,y:view.bounds.midY,width:1,height:1)
                share.completionWithItemsHandler = { [weak self] _,_,_,_ in Task { @MainActor in self?.removeExport(); self?.dialog = nil } }
                dialog = share; presenter.present(share,animated:true); reply(["ok":true],nil)
            } catch { removeExport(); reply(nil,"Could not share this level") }
            return
        }
        let allowedKeys: Set<String> = op == "sync" ? ["op","address","revision"] : ["op","address"]
        guard ["source","allowSync","stopSync","sync"].contains(op), Set(input.keys).isSubset(of:allowedKeys),
              input["address"] == nil || input["address"] is String else { reply(nil,"Invalid game source"); return }
        let address = input["address"] as? String
        let revision = input["revision"] as? String
        if input["revision"] != nil && (revision == nil || revision!.count != 64 || !revision!.utf8.allSatisfy({ (48...57).contains($0) || (97...102).contains($0) })) { reply(nil,"Invalid game source revision"); return }
        if op != "source" && address == nil { reply(nil,"A game source address is required"); return }
        if let address, GPUIGameFileRules.sourceURL(address) == nil { reply(nil,"Use an HTTPS source without credentials"); return }
        if op == "stopSync", let address {
            syncGrants.revoke(address)
            if syncingAddress == address { cancel(includeShare:false) }
            reply(["approved":true],nil); return
        }
        if op == "sync", let address, !syncGrants.permits(address) { reply(nil,"Automatic updates need approval on this device"); return }
        guard exportFolder == nil else { reply(nil,"Finish sharing this level first"); return }
        cancel(includeShare:false); let run = generation
        if op == "sync" { syncingAddress = address }
        task = Task { [weak self,weak view] in
            guard let self, let view else { reply(nil,"Closed"); return }
            defer { if self.generation == run { self.task = nil; self.syncingAddress = nil } }
            do {
                if op == "allowSync", let address {
                    guard await ask(view,address:address,automatic:true) != nil else { reply(["cancelled":true],nil); return }
                    try Task.checkCancellation()
                    guard self.generation == run, presenter(view) != nil else { throw CancellationError() }
                    guard syncGrants.approve(address) else { reply(nil,"Too many automatic game sources"); return }
                    reply(["approved":true],nil); return
                }
                let raw: String
                if op == "sync", let address { raw = address }
                else {
                    guard let selected = await ask(view,address:address) else { throw CancellationError() }
                    raw = selected
                }
                try Task.checkCancellation()
                guard self.generation == run, presenter(view) != nil,
                      op != "sync" || syncGrants.permits(raw) else { throw CancellationError() }
                guard let url = GPUIGameFileRules.sourceURL(raw) else { reply(nil,"Use an HTTPS source without a query, fragment or credentials"); return }
                let config = URLSessionConfiguration.ephemeral
                config.httpCookieStorage = nil; config.httpShouldSetCookies = false; config.urlCredentialStorage = nil
                config.timeoutIntervalForRequest = 15; config.timeoutIntervalForResource = 45
                let session = URLSession(configuration:config,delegate:GPUIGameRedirects(),delegateQueue:nil)
                let deadline = Task {
                    do { try await Task.sleep(nanoseconds:45_000_000_000); session.invalidateAndCancel() }
                    catch { }
                }
                defer { deadline.cancel(); session.invalidateAndCancel() }
                let source = try await Self.read(url,limit:65536,session:session)
                let records = try GPUIGameFileRules.records(source,base:url)
                let sourceRevision = SHA256.hash(data:source).map { String(format:"%02x",$0) }.joined()
                if op == "sync", revision == sourceRevision {
                    guard self.generation == run, presenter(view) != nil, syncGrants.permits(raw) else { throw CancellationError() }
                    reply(["sourceAddress":url.absoluteString,"sourceRevision":sourceRevision,"unchanged":true,"games":[]] as [String:Any],nil); return
                }
                var result: [[Any]] = [], seen: Set<String> = [], budget = 64 * 1024 * 1024
                for record in records {
                    guard self.generation == run, presenter(view) != nil, op != "sync" || syncGrants.permits(raw) else { throw CancellationError() }
                    let key = record.kind + ":" + record.digest
                    if !seen.insert(key).inserted { continue }
                    let data = try await Self.read(record.url,limit:min(record.limit,budget),session:session)
                    guard data.count >= 2, SHA256.hash(data:data).map({ String(format:"%02x",$0) }).joined() == record.digest else { throw URLError(.cannotDecodeContentData) }
                    budget -= data.count; result.append([record.title,data.base64EncodedString(),record.kind])
                }
                guard self.generation == run, presenter(view) != nil, op != "sync" || syncGrants.permits(raw) else { throw CancellationError() }
                reply(["sourceAddress":url.absoluteString,"sourceRevision":sourceRevision,"games":result],nil)
            } catch { reply(nil,error is CancellationError ? "Game import cancelled" : "Could not verify game source") }
        }
    }
}
#endif
