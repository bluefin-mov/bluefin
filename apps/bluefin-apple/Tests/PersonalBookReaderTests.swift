import XCTest
import CoreGraphics
#if os(tvOS)
@testable import BluefinTV
#else
@testable import Bluefin
#endif

final class PersonalBookReaderTests: XCTestCase {
    private let item = MediaItem(Id: "book-one", Type: "Book")
    func testSelectedTextIsDecodedAndWrongItemRejected() throws {
        let data = Data("Alice's complete text.\n\nChapter two.".utf8)
        let payload = PersonalBookFile(itemId: "book-one", mimeType: "text/plain", bytes: data.base64EncodedString())
        XCTAssertEqual(try payload.content(for: item), .text(String(decoding: data, as: UTF8.self)))
        XCTAssertThrowsError(try payload.content(for: MediaItem(Id: "book-two", Type: "Book")))
        XCTAssertThrowsError(try payload.content(for: MediaItem(Id: "book-one", Type: "Movie")))
        XCTAssertThrowsError(try payload.content(for: MediaItem(Id: "book-one", Type: "Book", IsFolder: true)))
    }
    func testUnsupportedAndMalformedPayloadsFailInsteadOfOpeningBlankVideo() {
        for (mime, content) in [("text/plain", ""), ("text/plain", " \n"),
                                ("application/pdf", "not a pdf"), ("text/plain", "%PDF-1.7"),
                                ("application/epub+zip", "PKzip"), ("text/html", "<script></script>")] {
            let payload = PersonalBookFile(itemId: "book-one", mimeType: mime,
                bytes: Data(content.utf8).base64EncodedString())
            XCTAssertThrowsError(try payload.content(for: item))
        }
        XCTAssertThrowsError(try PersonalBookFile(itemId: "book-one", mimeType: "text/plain", bytes: "invalid!").content(for: item))
    }
    func testPDFHasExplicitPDFHeader() throws {
        let pdf = Data("%PDF-1.7\nbody".utf8)
        XCTAssertEqual(try PersonalBookFile(itemId: "book-one", mimeType: "application/pdf",
            bytes: pdf.base64EncodedString()).content(for: item), .pdf(pdf))
    }

    func testPersonalTextLayoutPreservesTheEntireDocument() async throws {
        let text = String(repeating: "Chapter 1. First morning.\n", count: 420)
        let file = PersonalBookFile(itemId: item.Id, mimeType: "text/plain", bytes: Data(text.utf8).base64EncodedString())
        let result = try await NativeBookDocument().open(.personal(file, selected: item), saved: 0)
        guard case .text(let sections) = result else { return XCTFail("Expected native text") }
        XCTAssertGreaterThan(sections.count, 1)
        XCTAssertEqual(sections.map(\.text).joined(), text)
    }

    func testPageTurnClampsSavedProgressAndHonorsCancellation() async throws {
        let data = NSMutableData()
        let consumer = try XCTUnwrap(CGDataConsumer(data: data as CFMutableData))
        var rect = CGRect(x: 0, y: 0, width: 480, height: 640)
        let context = try XCTUnwrap(CGContext(consumer: consumer, mediaBox: &rect, nil))
        for _ in 0..<2 {
            context.beginPDFPage(nil)
            context.fill(rect)
            context.endPDFPage()
        }
        context.closePDF()
        let file = PersonalBookFile(itemId: item.Id, mimeType: "application/pdf", bytes: (data as Data).base64EncodedString())
        let reader = NativeBookDocument()
        let result = try await reader.open(.personal(file, selected: item), saved: Int.max)
        guard case .pdf(let image, let number, let total) = result else { return XCTFail("Expected a PDF") }
        XCTAssertEqual(number, 2)
        XCTAssertEqual(total, 2)
        XCTAssertLessThanOrEqual(image.height, 2200)
        let first = try await reader.render(1)
        XCTAssertEqual(first.width, image.width)
        do { _ = try await reader.render(3); XCTFail("Opened an out-of-range page") } catch {}
        let stopped = Task {
            withUnsafeCurrentTask { $0?.cancel() }
            return try await reader.render(2)
        }
        do { _ = try await stopped.value; XCTFail("Published a cancelled frame") }
        catch is CancellationError {}
    }
}
