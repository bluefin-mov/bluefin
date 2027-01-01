import XCTest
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
        XCTAssertEqual(try payload.content(for: item), data)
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
            bytes: pdf.base64EncodedString()).content(for: item), pdf)
    }
}
