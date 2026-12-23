import AVFoundation
import CoreGraphics
import Foundation
import ImageIO
import UIKit
import UniformTypeIdentifiers

enum FloraCameraConstants {
  static let maxAssetBytes = 512 * 1024 * 1024
  static let cacheDirectoryName = "flora_camera"
  static let allowedMimeTypes: Set<String> = [
    "image/jpeg",
    "image/png",
    "image/webp",
    "image/heic",
    "video/mp4",
    "video/quicktime",
  ]
}

enum FloraCameraErrorCode {
  static let invalidOptions = "invalid_options"
  static let permissionDenied = "permission_denied"
  static let cameraUnavailable = "camera_unavailable"
  static let pickerBusy = "picker_busy"
  static let assetTooLarge = "asset_too_large"
  static let assetUnsupportedType = "asset_unsupported_type"
  static let assetCopyFailed = "asset_copy_failed"
  static let nativeFailure = "native_failure"
}

func floraCameraError(_ code: String, _ message: String, cause: Error? = nil) -> Exception {
  let exception = Exception(name: "FloraCamera", description: message, code: code)
  exception.cause = cause
  return exception
}

enum FloraCameraFileNames {
  /**
   Keeps only the final path segment, removes path separators and control
   characters, and guarantees a non-empty, non-traversal file name.
   */
  static func sanitize(_ raw: String?, mimeType: String) -> String {
    var name = raw ?? ""
    if let separator = name.lastIndex(where: { $0 == "/" || $0 == "\\" }) {
      name = String(name[name.index(after: separator)...])
    }
    var filtered = ""
    for scalar in name.unicodeScalars where !CharacterSet.controlCharacters.contains(scalar) {
      filtered.unicodeScalars.append(scalar)
    }
    name = filtered
      .replacingOccurrences(of: "/", with: "")
      .replacingOccurrences(of: "\\", with: "")
      .trimmingCharacters(in: .whitespacesAndNewlines)
    if name.count > 120 {
      name = String(name.prefix(120))
    }
    if name.isEmpty || name == "." || name == ".." {
      return "asset.\(fileExtension(for: mimeType))"
    }
    if !name.contains(".") {
      return "\(name).\(fileExtension(for: mimeType))"
    }
    return name
  }

  static func fileExtension(for mimeType: String) -> String {
    switch mimeType {
    case "image/jpeg": return "jpg"
    case "image/png": return "png"
    case "image/webp": return "webp"
    case "image/heic": return "heic"
    case "video/mp4": return "mp4"
    case "video/quicktime": return "mov"
    default: return "bin"
    }
  }

  static func mimeType(for typeIdentifier: String) -> String? {
    guard let type = UTType(typeIdentifier), let mimeType = type.preferredMIMEType else {
      return nil
    }
    let normalized = mimeType
      .split(separator: ";")
      .first
      .map { String($0) }?
      .trimmingCharacters(in: .whitespaces)
      .lowercased()
    return normalized?.isEmpty == false ? normalized : nil
  }
}

enum FloraCameraAssets {
  static func cacheDirectory() throws -> URL {
    let manager = FileManager.default
    guard let base = manager.urls(for: .cachesDirectory, in: .userDomainMask).first else {
      throw floraCameraError(
        FloraCameraErrorCode.assetCopyFailed,
        "The camera cache directory is unavailable."
      )
    }
    let directory = base.appendingPathComponent(
      FloraCameraConstants.cacheDirectoryName,
      isDirectory: true
    )
    do {
      try manager.createDirectory(at: directory, withIntermediateDirectories: true)
    } catch {
      throw floraCameraError(
        FloraCameraErrorCode.assetCopyFailed,
        "The camera cache directory could not be created.",
        cause: error
      )
    }
    return directory
  }

  static func importFile(
    at source: URL,
    suggestedName: String?,
    mimeType: String
  ) throws -> [String: Any] {
    let size = try fileSize(at: source)
    guard size <= FloraCameraConstants.maxAssetBytes else {
      throw floraCameraError(
        FloraCameraErrorCode.assetTooLarge,
        "The selected asset exceeds the 512 MiB limit."
      )
    }
    let fileName = FloraCameraFileNames.sanitize(
      suggestedName ?? source.lastPathComponent,
      mimeType: mimeType
    )
    let destination = try cacheDirectory()
      .appendingPathComponent("\(UUID().uuidString)_\(fileName)")
    do {
      try FileManager.default.copyItem(at: source, to: destination)
    } catch {
      throw floraCameraError(
        FloraCameraErrorCode.assetCopyFailed,
        "The selected asset could not be copied.",
        cause: error
      )
    }
    do {
      return try asset(at: destination, mimeType: mimeType, fileName: fileName)
    } catch {
      try? FileManager.default.removeItem(at: destination)
      throw error
    }
  }

  static func writeCapturedImage(_ image: UIImage) throws -> [String: Any] {
    guard let data = jpegData(from: image) else {
      throw floraCameraError(
        FloraCameraErrorCode.assetCopyFailed,
        "The captured photo could not be encoded."
      )
    }
    guard data.count <= FloraCameraConstants.maxAssetBytes else {
      throw floraCameraError(
        FloraCameraErrorCode.assetTooLarge,
        "The captured photo exceeds the 512 MiB limit."
      )
    }
    let fileName = "IMG_\(Int(Date().timeIntervalSince1970 * 1000)).jpg"
    let destination = try cacheDirectory()
      .appendingPathComponent("\(UUID().uuidString)_\(fileName)")
    do {
      try data.write(to: destination, options: .atomic)
    } catch {
      throw floraCameraError(
        FloraCameraErrorCode.assetCopyFailed,
        "The captured photo could not be saved.",
        cause: error
      )
    }
    return [
      "uri": destination.absoluteString,
      "fileName": fileName,
      "mimeType": "image/jpeg",
      "width": Int((image.size.width * image.scale).rounded()),
      "height": Int((image.size.height * image.scale).rounded()),
      "sizeBytes": data.count,
    ]
  }

  static func fileSize(at url: URL) throws -> Int {
    let values = try url.resourceValues(forKeys: [.fileSizeKey])
    return values.fileSize ?? 0
  }

  private static func asset(
    at url: URL,
    mimeType: String,
    fileName: String
  ) throws -> [String: Any] {
    let size = try fileSize(at: url)
    let dimensions = mimeType.hasPrefix("video/")
      ? videoDimensions(at: url)
      : imageDimensions(at: url)
    return [
      "uri": url.absoluteString,
      "fileName": fileName,
      "mimeType": mimeType,
      "width": dimensions.width,
      "height": dimensions.height,
      "sizeBytes": size,
    ]
  }

  private static func imageDimensions(at url: URL) -> (width: Int, height: Int) {
    guard let source = CGImageSourceCreateWithURL(url as CFURL, nil),
          let properties = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) else {
      return (0, 0)
    }
    let dictionary = properties as NSDictionary
    guard let width = dictionary[kCGImagePropertyPixelWidth] as? NSNumber,
          let height = dictionary[kCGImagePropertyPixelHeight] as? NSNumber else {
      return (0, 0)
    }
    return (max(width.intValue, 0), max(height.intValue, 0))
  }

  private static func videoDimensions(at url: URL) -> (width: Int, height: Int) {
    let asset = AVURLAsset(url: url)
    guard let track = asset.tracks(withMediaType: .video).first else {
      return (0, 0)
    }
    let size = track.naturalSize.applying(track.preferredTransform)
    return (
      Int(abs(size.width).rounded()),
      Int(abs(size.height).rounded())
    )
  }

  private static func jpegData(from image: UIImage) -> Data? {
    if image.imageOrientation == .up {
      return image.jpegData(compressionQuality: 1.0)
    }
    // Bake the orientation into the pixels so the copied JPEG is upright.
    let format = UIGraphicsImageRendererFormat.default()
    format.scale = image.scale
    format.opaque = true
    let renderer = UIGraphicsImageRenderer(size: image.size, format: format)
    let normalized = renderer.image { _ in
      image.draw(in: CGRect(origin: .zero, size: image.size))
    }
    return normalized.jpegData(compressionQuality: 1.0)
  }
}
