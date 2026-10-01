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

