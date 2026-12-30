import AVFoundation
import ExpoModulesCore
import PhotosUI
import UIKit
import UniformTypeIdentifiers

struct FloraCameraPickOptions: Record {
  @Field
  var source: String = "gallery"

  @Field
  var allowsMultiple: Bool = false

  @Field
  var mediaType: String = "images"
}

private struct FloraCameraPickRequest {
  enum Source {
    case camera
    case gallery
  }

  enum MediaType {
    case images
    case videos
    case all
  }

  let source: Source
  let mediaType: MediaType
  let allowsMultiple: Bool

  init(options: FloraCameraPickOptions) throws {
    switch options.source {
    case "camera":
      source = .camera
    case "gallery":
      source = .gallery
    default:
      throw floraCameraError(
        FloraCameraErrorCode.invalidOptions,
        "Unknown camera source."
      )
    }
    switch options.mediaType {
    case "images":
      mediaType = .images
    case "videos":
      mediaType = .videos
    case "all":
      mediaType = .all
    default:
      throw floraCameraError(
        FloraCameraErrorCode.invalidOptions,
        "Unknown media type."
      )
    }
    // The camera path captures a single photo on iOS.
    if source == .camera && mediaType == .videos {
      throw floraCameraError(
        FloraCameraErrorCode.invalidOptions,
        "The camera path captures photos only."
      )
    }
    allowsMultiple = source == .gallery && options.allowsMultiple
  }

  var pickerFilter: PHPickerFilter {
    switch mediaType {
    case .images:
      return .images
    case .videos:
      return .videos
    case .all:
      return .any(of: [.images, .videos])
    }
  }
}

public final class FloraCameraModule: Module {
  private var activePicker: FloraCameraPickerCoordinator?

  public func definition() -> ModuleDefinition {
    Name("FloraCamera")

    AsyncFunction("pickImage") { (options: FloraCameraPickOptions, promise: Promise) in
      self.pickImage(options: options, promise: promise)
    }
    .runOnQueue(DispatchQueue.main)

    AsyncFunction("getCameraPermissions") { (promise: Promise) in
      promise.resolve(self.cameraPermissionSnapshot())
    }

    AsyncFunction("requestCameraPermissions") { (promise: Promise) in
      self.requestCameraPermission(promise: promise)
    }
  }

  private func pickImage(options: FloraCameraPickOptions, promise: Promise) {
    do {
      let request = try FloraCameraPickRequest(options: options)
      guard activePicker == nil else {
        throw floraCameraError(
          FloraCameraErrorCode.pickerBusy,
          "Another Flora camera picker is already open."
        )
      }
      switch request.source {
      case .camera:
        try presentCamera(promise: promise)
      case .gallery:
        try presentGallery(request: request, promise: promise)
      }
    } catch {
      promise.reject(error)
    }
  }

  private func presentGallery(request: FloraCameraPickRequest, promise: Promise) throws {
    let presenter = try presentingViewController()
    var configuration = PHPickerConfiguration()
    configuration.filter = request.pickerFilter
    configuration.selectionLimit = request.allowsMultiple ? 0 : 1
    configuration.preferredAssetRepresentationMode = .current
    let picker = PHPickerViewController(configuration: configuration)
    let coordinator = FloraCameraPickerCoordinator(promise: promise) { [weak self] in
      self?.activePicker = nil
    }
    activePicker = coordinator
    coordinator.present(picker, from: presenter)
  }

  private func presentCamera(promise: Promise) throws {
    guard UIImagePickerController.isSourceTypeAvailable(.camera) else {
      throw floraCameraError(
        FloraCameraErrorCode.cameraUnavailable,
        "The device camera is unavailable."
      )
    }
    guard Bundle.main.object(forInfoDictionaryKey: "NSCameraUsageDescription") != nil else {
      throw floraCameraError(
        FloraCameraErrorCode.cameraUnavailable,
        "NSCameraUsageDescription is missing from Info.plist."
      )
    }
    switch AVCaptureDevice.authorizationStatus(for: .video) {
    case .authorized:
      try presentCameraPicker(promise: promise)
    case .notDetermined:
      AVCaptureDevice.requestAccess(for: .video) { [weak self] granted in
        DispatchQueue.main.async {
          guard let self else {
            return
          }
          if granted {
            do {
              try self.presentCameraPicker(promise: promise)
            } catch {
              promise.reject(error)
            }
          } else {
            promise.reject(floraCameraError(
              FloraCameraErrorCode.permissionDenied,
              "Camera permission is not granted."
            ))
          }
        }
      }
    case .denied, .restricted:
      throw floraCameraError(
        FloraCameraErrorCode.permissionDenied,
        "Camera permission is not granted."
      )
    @unknown default:
      throw floraCameraError(
        FloraCameraErrorCode.permissionDenied,
        "Camera permission is not granted."
      )
    }
  }

  private func presentCameraPicker(promise: Promise) throws {
    let presenter = try presentingViewController()
    let picker = UIImagePickerController()
    picker.sourceType = .camera
    picker.mediaTypes = [UTType.image.identifier]
    picker.cameraCaptureMode = .photo
    let coordinator = FloraCameraPickerCoordinator(promise: promise) { [weak self] in
      self?.activePicker = nil
    }
    activePicker = coordinator
    coordinator.present(picker, from: presenter)
  }

  private func presentingViewController() throws -> UIViewController {
    guard let controller = appContext?.utilities?.currentViewController() else {
      throw floraCameraError(
        FloraCameraErrorCode.cameraUnavailable,
        "No view controller is available to present the picker."
      )
    }
    return controller
  }

  private func cameraPermissionSnapshot() -> [String: Any] {
    guard Bundle.main.object(forInfoDictionaryKey: "NSCameraUsageDescription") != nil else {
      return ["granted": false, "canAskAgain": false]
    }
    switch AVCaptureDevice.authorizationStatus(for: .video) {
    case .authorized:
      return ["granted": true, "canAskAgain": true]
    case .notDetermined:
      return ["granted": false, "canAskAgain": true]
    case .denied, .restricted:
      return ["granted": false, "canAskAgain": false]
    @unknown default:
      return ["granted": false, "canAskAgain": false]
    }
  }

  private func requestCameraPermission(promise: Promise) {
    guard Bundle.main.object(forInfoDictionaryKey: "NSCameraUsageDescription") != nil else {
      promise.resolve(["granted": false, "canAskAgain": false])
      return
    }
    AVCaptureDevice.requestAccess(for: .video) { [weak self] _ in
      DispatchQueue.main.async {
        guard let self else {
          return
        }
        promise.resolve(self.cameraPermissionSnapshot())
      }
    }
  }
}
