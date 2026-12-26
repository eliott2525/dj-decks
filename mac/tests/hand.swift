// Reads the screen and clicks on a text in it, as a person does. For the throwaway Macs of GitHub.
//   hand words PICTURE          every text in a picture of the whole screen
//   hand click PICTURE TEXT     clicks where that text is on the screen
//   hand double PICTURE TEXT    clicks there twice
//   hand middle PICTURE TEXT    clicks there, but only around the middle of the window of Decks, where a dialog is
//   hand where PICTURE TEXT     only says where it is, as "X Y"
//                               Up to one letter in five of a long name may be read wrong, as in "Qulet hour"
//   hand lowest PICTURE TEXT X  says where the lowest one is, right of X
//   hand press X Y              clicks at a place in the window of Decks, from its top left
//   hand drag X Y X2 Y2         pulls from there to another place in it
// It ends with 0 when it did so, 1 when the text isn't there, 2 when it can't read, and 3 with "at X Y" when macOS
// didn't let the click through.
import CoreGraphics
import Foundation
import ImageIO
import Vision

let given = CommandLine.arguments
if ["press", "drag"].contains(given.dropFirst().first) {
    let all = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]] ?? []
    let mine = all.first { $0[kCGWindowOwnerName as String] as? String == "Decks" && $0[kCGWindowLayer as String] as? Int == 0 }
    let n = given.dropFirst(2).compactMap { Double($0) }
    guard let box = mine?[kCGWindowBounds as String] as? [String: Double], n.count == (given[1] == "drag" ? 4 : 2) else {
        print("no window, or no place in: \(given.dropFirst().joined(separator: " "))")
        exit(1)
    }
    func send(_ kind: CGEventType, _ x: Double, _ y: Double) {
        CGEvent(mouseEventSource: nil, mouseType: kind, mouseCursorPosition: CGPoint(x: box["X"]! + x, y: box["Y"]! + y),
                mouseButton: .left)?.post(tap: .cghidEventTap)
        usleep(kind == .leftMouseDragged ? 16_000 : 100_000)
    }
    send(.mouseMoved, n[0], n[1])
    send(.leftMouseDown, n[0], n[1])
    if n.count == 4 {
        for step in 1...20 {
            send(.leftMouseDragged, n[0] + (n[2] - n[0]) * Double(step) / 20, n[1] + (n[3] - n[1]) * Double(step) / 20)
        }
    }
    send(.leftMouseUp, n[n.count - 2], n[n.count - 1])
    exit(0)
}
guard given.count >= 3,
      let source = CGImageSourceCreateWithURL(URL(fileURLWithPath: given[2]) as CFURL, nil),
      let small = CGImageSourceCreateImageAtIndex(source, 0, nil),
      let paper = CGContext(data: nil, width: small.width * 2, height: small.height * 2, bitsPerComponent: 8,
                            bytesPerRow: 0, space: CGColorSpaceCreateDeviceRGB(),
                            bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)
else {
    print("no picture")
    exit(2)
}
// The letters of the page are small for this reader.
paper.interpolationQuality = .high
paper.draw(small, in: CGRect(x: 0, y: 0, width: paper.width, height: paper.height))

var lines: [VNRecognizedText] = []
var trouble = ""
// A virtual Mac may lack what the accurate way needs.
for level in [VNRequestTextRecognitionLevel.accurate, .fast] where lines.isEmpty {
    let request = VNRecognizeTextRequest()
    request.recognitionLevel = level
    request.usesLanguageCorrection = false
    request.usesCPUOnly = true
    request.minimumTextHeight = 0.005
    do {
        try VNImageRequestHandler(cgImage: paper.makeImage()!, options: [:]).perform([request])
        lines = (request.results ?? []).compactMap { $0.topCandidates(1).first }
    } catch {
        trouble += " \(error)"
    }
}
if lines.isEmpty {
    print("nothing read.\(trouble)")
    exit(2)
}
let all = lines.map { $0.string }.joined(separator: " | ")
if given[1] == "words" {
    print(all)
    exit(0)
}

// The same words can also stand in the sidebar, behind an open dialog.
var around = -Double.infinity...Double.infinity
if given[1] == "middle" {
    let all = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]] ?? []
    let mine = all.first { $0[kCGWindowOwnerName as String] as? String == "Decks" && $0[kCGWindowLayer as String] as? Int == 0 }
    guard let box = mine?[kCGWindowBounds as String] as? [String: Double] else {
        print("no window")
        exit(1)
    }
    let middle = box["X"]! + box["Width"]! / 2
    around = middle - 300...middle + 300
}
if given[1] == "lowest" {
    let screen = CGDisplayBounds(CGMainDisplayID()), least = given.count > 4 ? Double(given[4]) ?? 0 : 0
    let places = lines.compactMap { line -> CGPoint? in
        guard let range = line.string.range(of: given[3], options: .caseInsensitive),
              let box = (try? line.boundingBox(for: range))?.boundingBox else { return nil }
        return CGPoint(x: box.midX * screen.width, y: (1 - box.midY) * screen.height)
    }.filter { $0.x >= least }
    guard let at = places.max(by: { $0.y < $1.y }) else { print("not on the screen, only: \(all)"); exit(1) }
    print("\(Int(at.x)) \(Int(at.y))")
    exit(0)
}
// A button has fewer words than a sentence that speaks about it.
for line in lines.sorted(by: { $0.string.count < $1.string.count }) {
    // Two buttons beside each other can come as one line, so only the place of the wanted words counts.
    guard given.count > 3, let range = line.string.range(of: given[3], options: .caseInsensitive),
          let found = try? line.boundingBox(for: range)
    else { continue }
    let box = found.boundingBox, screen = CGDisplayBounds(CGMainDisplayID())
    let at = CGPoint(x: box.midX * screen.width, y: (1 - box.midY) * screen.height)
    if !around.contains(at.x) { continue }
    if given[1] == "where" {
        print("\(Int(at.x)) \(Int(at.y))")
        exit(0)
    }
    let click = [CGEventType.leftMouseDown, .leftMouseUp]
    for (n, kind) in ([.mouseMoved] + click + (given[1] == "double" ? click : [])).enumerated() {
        let event = CGEvent(mouseEventSource: nil, mouseType: kind, mouseCursorPosition: at, mouseButton: .left)
        // The second click of two says so itself.
        if n > 2 { event?.setIntegerValueField(.mouseEventClickState, value: 2) }
        event?.post(tap: .cghidEventTap)
        usleep(80_000)
    }
    // Without the permission macOS drops the events and says nothing.
    let now = CGEvent(source: nil)?.location ?? .zero
    if abs(now.x - at.x) > 2 || abs(now.y - at.y) > 2 {
        print("at \(Int(at.x)) \(Int(at.y))")
        exit(3)
    }
    print("clicked on \(line.string) at \(Int(at.x)), \(Int(at.y))")
    exit(0)
}
// A Mac with Intel has only the simple reader, which takes some small letters for others.
if given[1] == "where", given.count > 3, given[3].count >= 10 {
    let wanted = given[3].lowercased()
    for line in lines {
        let start = line.string.lowercased().prefix(wanted.count)
        let wrong = zip(start, wanted).filter { $0.0 != $0.1 }.count
        guard start.count == wanted.count, wrong <= wanted.count / 5,
              let found = try? line.boundingBox(for: line.string.startIndex..<line.string.endIndex)
        else { continue }
        let box = found.boundingBox, screen = CGDisplayBounds(CGMainDisplayID())
        print("\(Int(box.midX * screen.width)) \(Int((1 - box.midY) * screen.height))")
        exit(0)
    }
}
print("not on the screen, only: \(all)")
exit(1)
