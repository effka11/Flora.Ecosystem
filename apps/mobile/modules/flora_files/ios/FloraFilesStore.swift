import ExpoModulesCore
import Foundation
import UniformTypeIdentifiers

internal enum FloraFilesLimits {
  static let cacheDirectoryName = "flora_files"
  static let maxFileBytes: Int64 = 64 * 1024 * 1024
  static let maxSelectionBytes: Int64 = 256 * 1024 * 1024
  static let maxNameLength = 128
  static let defaultFileName = "file"
  static let defaultMimeType = "application/octet-stream"
}

internal final class FloraFilesError: Exception {
  init(code: String, message: String) {
    super.init(name: "FloraFilesError", description: message, code: code)
  }
}

/**
 Owns the `flora_files` cache directory: copies picked documents, describes cached files and
 enforces the cache-only URI boundary. No path or byte payload is ever logged.
 */
internal final class FloraFilesStore {
  private let fileManager = FileManager.default

  func importPicked(urls: [URL]) throws -> [[String: Any]] {
    guard !urls.isEmpty else {
      return []
    }

    let directory = try cacheDirectory()
    var imported: [URL] = []
    var assets: [[String: Any]] = []
    var totalBytes: Int64 = 0

    do {
      for source in urls {
        let values = try? source.resourceValues(forKeys: [.fileSizeKey, .isRegularFileKey, .contentTypeKey])
        guard values?.isRegularFile == true else {
          throw FloraFilesError(code: "read_failed", message: "The selected document could not be read.")
        }

        let declaredSize = Int64(values?.fileSize ?? 0)
        if declaredSize > FloraFilesLimits.maxFileBytes {
          throw tooLarge()
        }
        if declaredSize > FloraFilesLimits.maxSelectionBytes - totalBytes {
          throw selectionTooLarge()
        }

        let mimeType = values?.contentType?.preferredMIMEType
          ?? FloraFilesStore.mimeType(forExtension: source.pathExtension)
          ?? FloraFilesLimits.defaultMimeType
        let target = uniqueTarget(
          directory: directory,
          sanitized: FloraFilesStore.sanitize(source.lastPathComponent)
        )

        do {
          try fileManager.copyItem(at: source, to: target)
        } catch {
          try? fileManager.removeItem(at: target)
          throw FloraFilesError(code: "read_failed", message: "The selected document could not be imported.")
        }

        let copiedBytes = FloraFilesStore.fileSize(of: target)
        if copiedBytes > FloraFilesLimits.maxFileBytes {
          try? fileManager.removeItem(at: target)
          throw tooLarge()
        }
        totalBytes += copiedBytes
        if totalBytes > FloraFilesLimits.maxSelectionBytes {
          try? fileManager.removeItem(at: target)
          throw selectionTooLarge()
        }

        imported.append(target)
        assets.append([
          "uri": target.absoluteString,
          "name": target.lastPathComponent,
          "mimeType": mimeType,
          "sizeBytes": copiedBytes
        ])
      }
    } catch {
      for url in imported {
        try? fileManager.removeItem(at: url)
      }
      throw error
    }

    return assets
  }

  func getInfo(uri: String) throws -> [String: Any] {
    let file = try resolveCacheFile(uri)
    let exists = isRegularFile(file)
    var result: [String: Any] = [
      "exists": exists,
      "sizeBytes": exists ? FloraFilesStore.fileSize(of: file) : 0
    ]
    if exists {
      result["mimeType"] = FloraFilesStore.mimeType(forExtension: file.pathExtension)
        ?? FloraFilesLimits.defaultMimeType
    } else {
      result["mimeType"] = NSNull()
    }
    return result
  }

  func deleteCacheFile(uri: String) throws {
    let file = try resolveCacheFile(uri)
    guard isRegularFile(file) else {
      return
    }
    do {
      try fileManager.removeItem(at: file)
    } catch {
      throw FloraFilesError(code: "write_failed", message: "The cached file could not be deleted.")
    }
  }

  func clearCache() throws {
    let directory = try cacheDirectory()
    let entries: [URL]
    do {
      entries = try fileManager.contentsOfDirectory(at: directory, includingPropertiesForKeys: nil)
    } catch {
      throw FloraFilesError(code: "write_failed", message: "The flora_files cache directory could not be read.")
    }
    for entry in entries {
      do {
        try fileManager.removeItem(at: entry)
      } catch {
        throw FloraFilesError(code: "write_failed", message: "A cached file could not be deleted.")
      }
    }
  }

  private func cacheDirectory() throws -> URL {
    guard let base = fileManager.urls(for: .cachesDirectory, in: .userDomainMask).first else {
      throw FloraFilesError(code: "write_failed", message: "The application cache directory is unavailable.")
    }
    let directory = base.appendingPathComponent(FloraFilesLimits.cacheDirectoryName, isDirectory: true)
    var isDirectory: ObjCBool = false
    if fileManager.fileExists(atPath: directory.path, isDirectory: &isDirectory), isDirectory.boolValue {
      return directory
    }
    do {
      try fileManager.createDirectory(at: directory, withIntermediateDirectories: true)
    } catch {
      throw FloraFilesError(code: "write_failed", message: "The flora_files cache directory is unavailable.")
    }
    return directory
  }

  private func resolveCacheFile(_ raw: String) throws -> URL {
    guard let url = URL(string: raw), url.isFileURL else {
      throw outsideCache("Only file:// URIs inside the flora_files cache are accepted.")
    }
    if let host = url.host, !host.isEmpty {
      throw outsideCache("File URIs with a remote host are not accepted.")
    }
    guard !url.path.contains("\0") else {
      throw outsideCache("The file URI is malformed.")
    }

    let directory = try cacheDirectory().standardizedFileURL.resolvingSymlinksInPath()
    let candidate = URL(fileURLWithPath: url.path).standardizedFileURL.resolvingSymlinksInPath()
    let prefix = directory.path.hasSuffix("/") ? directory.path : directory.path + "/"
    guard candidate.path != directory.path, candidate.path.hasPrefix(prefix) else {
      throw outsideCache("The file URI points outside the flora_files cache.")
    }
    return candidate
  }

  private func isRegularFile(_ url: URL) -> Bool {
    var isDirectory: ObjCBool = false
    let exists = fileManager.fileExists(atPath: url.path, isDirectory: &isDirectory)
    return exists && !isDirectory.boolValue
  }

  private func uniqueTarget(directory: URL, sanitized: String) -> URL {
    let direct = directory.appendingPathComponent(sanitized, isDirectory: false)
    if !fileManager.fileExists(atPath: direct.path) {
      return direct
    }

    let name = sanitized as NSString
    let pathExtension = name.pathExtension
    let base = name.deletingPathExtension
    var index = 1
    while true {
      let candidateName = pathExtension.isEmpty ? "\(base)-\(index)" : "\(base)-\(index).\(pathExtension)"
      let candidate = directory.appendingPathComponent(candidateName, isDirectory: false)
      if !fileManager.fileExists(atPath: candidate.path) {
        return candidate
      }
      index += 1
    }
  }

  private func tooLarge() -> FloraFilesError {
    FloraFilesError(
      code: "file_too_large",
      message: "The selected document exceeds the \(FloraFilesLimits.maxFileBytes) byte per-file limit."
    )
  }

  private func selectionTooLarge() -> FloraFilesError {
    FloraFilesError(
      code: "selection_too_large",
      message: "The selection exceeds the \(FloraFilesLimits.maxSelectionBytes) byte total limit."
    )
  }

  private func outsideCache(_ message: String) -> FloraFilesError {
    FloraFilesError(code: "outside_cache", message: message)
  }

  static func fileSize(of url: URL) -> Int64 {
    if let values = try? url.resourceValues(forKeys: [.fileSizeKey]), let size = values.fileSize {
      return Int64(size)
    }
    if let attributes = try? FileManager.default.attributesOfItem(atPath: url.path),
       let size = attributes[.size] as? NSNumber {
      return size.int64Value
    }
    return 0
  }

  static func mimeType(forExtension pathExtension: String) -> String? {
    let trimmed = pathExtension.trimmingCharacters(in: .whitespacesAndNewlines)
    guard !trimmed.isEmpty, let type = UTType(filenameExtension: trimmed.lowercased()) else {
      return nil
    }
    return type.preferredMIMEType
  }

  static func contentTypes(for mimeTypes: [String]) -> [UTType] {
    let normalized = mimeTypes.isEmpty ? ["*/*"] : mimeTypes
    var types: [UTType] = []
    for raw in normalized {
      let mime = raw.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
      if mime.isEmpty {
        continue
      }
      let type: UTType?
      switch mime {
      case "*/*":
        type = .item
      case "image/*":
        type = .image
      case "video/*":
        type = .movie
      case "audio/*":
        type = .audio
      case "text/*":
        type = .text
      default:
        if let resolved = UTType(mimeType: mime), !resolved.isDynamic {
          type = resolved
        } else {
          type = nil
        }
      }
      if let type, !types.contains(type) {
        types.append(type)
      }
    }
    return types.isEmpty ? [.item] : types
  }

  /**
   Mirrors `sanitizeFloraFileName` in `src/flora_files.ts`: last path segment only, ISO
   control characters removed, runs of ASCII spaces collapsed, whitespace and dots
   trimmed at both edges, at most `maxNameLength` UTF-16 code units, and `file` as the
   fallback.
   */
  static func sanitize(_ raw: String) -> String {
    let segment = raw.split(whereSeparator: { $0 == "/" || $0 == "\\" }).last.map(String.init) ?? ""

    var cleaned = ""
    for scalar in segment.unicodeScalars {
      switch scalar.value {
      case 0x00...0x1F, 0x7F...0x9F:
        continue
      default:
        cleaned.unicodeScalars.append(scalar)
      }
    }

    var collapsed = ""
    var pendingSpace = false
    for character in cleaned {
      if Self.isNameWhitespace(character) {
        pendingSpace = !collapsed.isEmpty
        continue
      }
      if pendingSpace {
        collapsed.append(" ")
      }
      pendingSpace = false
      collapsed.append(character)
    }

    var bounded = collapsed.trimmingCharacters(in: Self.nameEdgeCharacters)
    if bounded.utf16.count > FloraFilesLimits.maxNameLength {
      var units = Array(bounded.utf16.prefix(FloraFilesLimits.maxNameLength))
      if let last = units.last, UTF16.isLeadSurrogate(last) {
        units.removeLast()
      }
      bounded = String(decoding: units, as: UTF16.self)
      bounded = bounded.trimmingCharacters(in: Self.nameEdgeCharacters)
    }

    return bounded.isEmpty ? FloraFilesLimits.defaultFileName : bounded
  }

  private static var nameEdgeCharacters: CharacterSet {
    CharacterSet(charactersIn: " \t\n\r\u{0B}\u{0C}.")
  }

  private static func isNameWhitespace(_ character: Character) -> Bool {
    character == " " || character == "\t" || character == "\n"
      || character == "\r" || character == "\u{0B}" || character == "\u{0C}"
  }
}
