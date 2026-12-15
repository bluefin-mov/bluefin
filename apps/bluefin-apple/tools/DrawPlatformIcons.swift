// Preserve the platform release command and share the original vector renderer.
import Foundation

guard CommandLine.arguments.count == 2 else { fatalError("Supply candidate root") }
let source = URL(fileURLWithPath: #filePath).deletingLastPathComponent().appendingPathComponent("DrawIcon.swift")
let process = Process()
process.executableURL = URL(fileURLWithPath: "/usr/bin/xcrun")
process.arguments = ["swift", source.path, "--platforms", CommandLine.arguments[1]]
try process.run()
process.waitUntilExit()
exit(process.terminationStatus)
