// HarDeep native document OCR helper for macOS: PDFKit + Vision.
// Usage: swift ocr-native.swift <file> [--pages 1,3-5]
import Foundation
import AppKit
import Vision
import PDFKit

func parsePages(_ raw: String) -> [Int]? {
    let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
    if trimmed.isEmpty { return nil }
    var out = Set<Int>()
    for part in trimmed.split(separator: ",") {
        let piece = part.trimmingCharacters(in: .whitespaces)
        if let dash = piece.firstIndex(of: "-") {
            let a = Int(piece[..<dash]) ?? 0
            let b = Int(piece[piece.index(after: dash)...]) ?? 0
            if a > 0 && b >= a { for i in a...min(b, 5000) { out.insert(i) } }
        } else if let n = Int(piece), n > 0 {
            out.insert(n)
        }
    }
    return out.isEmpty ? nil : Array(out).sorted()
}

func recognize(_ cgImage: CGImage, languages: [String]) -> [String] {
    let request = VNRecognizeTextRequest()
    request.recognitionLevel = .accurate
    request.usesLanguageCorrection = true
    request.recognitionLanguages = languages
    let handler = VNImageRequestHandler(cgImage: cgImage, options: [:])
    do {
        try handler.perform([request])
    } catch {
        return []
    }
    let observations = (request.results ?? []).sorted { a, b in
        if abs(a.boundingBox.midY - b.boundingBox.midY) > 0.015 { return a.boundingBox.midY > b.boundingBox.midY }
        return a.boundingBox.minX < b.boundingBox.minX
    }
    var lines: [String] = []
    for obs in observations {
        if let top = obs.topCandidates(1).first { lines.append(top.string) }
    }
    return lines
}

func imageFromNSImage(_ image: NSImage) -> CGImage? {
    var rect = NSRect(origin: .zero, size: image.size)
    return image.cgImage(forProposedRect: &rect, context: nil, hints: nil)
}

let args = CommandLine.arguments
guard args.count >= 2 else {
    FileHandle.standardError.write("usage: ocr-native <file> [--pages 1,3-5]\n".data(using: .utf8)!)
    exit(2)
}
let target = URL(fileURLWithPath: args[1])
var pageFilter: [Int]? = nil
if let idx = args.firstIndex(of: "--pages"), idx + 1 < args.count { pageFilter = parsePages(args[idx + 1]) }
let languages = ["zh-Hans", "zh-Hant", "en-US", "ja-JP", "ko-KR"]

if target.pathExtension.lowercased() == "pdf" {
    guard let doc = PDFDocument(url: target) else {
        FileHandle.standardError.write("cannot open PDF\n".data(using: .utf8)!)
        exit(1)
    }
    let pageCount = doc.pageCount
    let selected = (pageFilter ?? Array(1...max(1, pageCount))).filter { $0 >= 1 && $0 <= pageCount }
    var outputs: [String] = []
    for number in selected {
        guard let page = doc.page(at: number - 1) else { continue }
        let bounds = page.bounds(for: .mediaBox)
        let scale: CGFloat = 2.0
        let size = NSSize(width: max(64, bounds.width * scale), height: max(64, bounds.height * scale))
        let thumb = page.thumbnail(of: size, for: .mediaBox)
        guard let cg = imageFromNSImage(thumb) else { continue }
        let lines = recognize(cg, languages: languages)
        if !lines.isEmpty {
            outputs.append("--- page \(number) ---\n" + lines.joined(separator: "\n"))
        }
    }
    print(outputs.joined(separator: "\n\n"))
    exit(0)
} else {
    guard let image = NSImage(contentsOf: target), let cg = imageFromNSImage(image) else {
        FileHandle.standardError.write("cannot open image\n".data(using: .utf8)!)
        exit(1)
    }
    print(recognize(cg, languages: languages).joined(separator: "\n"))
    exit(0)
}
