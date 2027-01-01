import XCTest
#if os(tvOS)
@testable import BluefinTV
#else
@testable import Bluefin
#endif

final class NativeBookTextTests: XCTestCase {
    func testNovelHasOnlyBoundedLayoutUnitsAndNoLostText() {
        let novel = String(repeating: "Alice was beginning to get very tired.\n\n", count: 8_000)
        let sections = NativeBookSection.split(novel)
        XCTAssertGreaterThan(sections.count, 100)
        XCTAssertEqual(sections.map(\.text).joined(), novel)
        XCTAssertTrue(sections.allSatisfy { !$0.text.isEmpty && $0.text.count <= 2048 })
        XCTAssertEqual(sections.map(\.id), Array(sections.indices))
    }
    func testShortLinesAreAlsoBounded() {
        let text = String(repeating: "a\r\n", count: 1800)
        let parts = NativeBookSection.split(text)
        XCTAssertTrue(parts.allSatisfy { $0.text.filter(\.isNewline).count <= 32 })
        XCTAssertEqual(parts.map(\.text).joined(), text)
    }
    func testLongParagraphAndUnicodeRemainComplete() {
        let text = String(repeating: "👨‍👩‍👧‍👦a\u{301}漢", count: 3_000)
        let sections = NativeBookSection.split(text, maximumCharacters: 127)
        XCTAssertEqual(sections.map(\.text).joined(), text)
        XCTAssertTrue(sections.allSatisfy { $0.text.count <= 127 })
        XCTAssertTrue(NativeBookSection.split("").isEmpty)
    }
    func testReadingPositionIsClampedAndSourceScoped() throws {
        let name = "reader-test-" + UUID().uuidString
        let defaults = try XCTUnwrap(UserDefaults(suiteName: name))
        defer { defaults.removePersistentDomain(forName: name) }
        let key = NativeBookProgress.key(scope: "source-a", item: "book-1", kind: "text")
        XCTAssertNotEqual(key, NativeBookProgress.key(scope: "source-b", item: "book-1", kind: "text"))
        XCTAssertNotEqual(key, NativeBookProgress.key(scope: "source-a", item: "book-2", kind: "text"))
        XCTAssertNotEqual(key, NativeBookProgress.key(scope: "source-a", item: "book-1", kind: "pdf"))
        defaults.set(42, forKey: key)
        XCTAssertEqual(NativeBookProgress.position(key: key, count: 100, defaults: defaults), 42)
        XCTAssertEqual(NativeBookProgress.position(key: key, count: 10, defaults: defaults), 9)
        defaults.set(-7, forKey: key)
        XCTAssertEqual(NativeBookProgress.position(key: key, count: 10, defaults: defaults), 0)
        XCTAssertEqual(NativeBookProgress.position(key: key, count: 0, defaults: defaults), 0)
    }
}
