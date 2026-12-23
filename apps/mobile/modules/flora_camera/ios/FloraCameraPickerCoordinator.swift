import ExpoModulesCore
import Foundation
import PhotosUI
import UIKit

final class FloraCameraPickerCoordinator: NSObject {
  private let promise: Promise
  private let onFinish: () -> Void
  private var didFinish = false

  init(promise: Promise, onFinish: @escaping () -> Void) {
    self.promise = promise
    self.onFinish = onFinish
    super.init()
  }

  func present(_ picker: UIViewController, from presenter: UIViewController) {
    if let photoPicker = picker as? PHPickerViewController {
      photoPicker.delegate = self
      if UIDevice.current.userInterfaceIdiom == .pad,
         let popover = photoPicker.popoverPresentationController {
        popover.sourceView = presenter.view
        popover.sourceRect = CGRect(
          x: presenter.view.bounds.midX,
          y: presenter.view.bounds.maxY,
          width: 0,
          height: 0
        )
        popover.permittedArrowDirections = []
      }
    }
    if let imagePicker = picker as? UIImagePickerController {
      imagePicker.delegate = self
      imagePicker.modalPresentationStyle = .fullScreen
    }
    presenter.present(picker, animated: true)
  }

  private func importResults(
    _ results: [PHPickerResult],
    index: Int,
    assets: [[String: Any]]
  ) {
    guard index < results.count else {
      finish(with: .success(assets))
      return
    }
    importResult(results[index]) { [weak self] result in
      guard let self else {
        return
      }
      switch result {
      case .success(let asset):
        self.importResults(results, index: index + 1, assets: assets + [asset])
      case .failure(let error):
        self.removeFiles(of: assets)
        self.finish(with: .failure(error))
      }
    }
  }

  private func importResult(
    _ result: PHPickerResult,
    completion: @escaping (Result<[String: Any], Error>) -> Void
  ) {
    let provider = result.itemProvider
    guard let (typeIdentifier, mimeType) = Self.supportedType(for: provider) else {
      completion(.failure(floraCameraError(
        FloraCameraErrorCode.assetUnsupportedType,
        "The selected asset type is not supported."
      )))
      return
    }
    _ = provider.loadFileRepresentation(forTypeIdentifier: typeIdentifier) { url, error in
      if let error {
        completion(.failure(floraCameraError(
          FloraCameraErrorCode.assetCopyFailed,
          "The selected asset could not be read.",
          cause: error
        )))
        return
      }
      guard let url else {
        completion(.failure(floraCameraError(
          FloraCameraErrorCode.assetCopyFailed,
          "The selected asset could not be read."
        )))
        return
      }
      do {
        completion(.success(try FloraCameraAssets.importFile(
          at: url,
          suggestedName: provider.suggestedName,
          mimeType: mimeType
        )))
      } catch {
        completion(.failure(error))
      }
    }
  }

  private static func supportedType(for provider: NSItemProvider) -> (String, String)? {
    for identifier in provider.registeredTypeIdentifiers {
      guard let mimeType = FloraCameraFileNames.mimeType(for: identifier),
            FloraCameraConstants.allowedMimeTypes.contains(mimeType) else {
        continue
      }
      return (identifier, mimeType)
    }
    return nil
  }

  private func removeFiles(of assets: [[String: Any]]) {
    for asset in assets {
      guard let uri = asset["uri"] as? String, let url = URL(string: uri) else {
        continue
      }
      try? FileManager.default.removeItem(at: url)
    }
  }

  private func finish(with result: Result<[[String: Any]], Error>) {
    DispatchQueue.main.async {
      guard !self.didFinish else {
        return
      }
      self.didFinish = true
      switch result {
      case .success(let assets):
        self.promise.resolve(assets)
      case .failure(let error):
        self.promise.reject(error)
      }
      self.onFinish()
    }
  }
}

extension FloraCameraPickerCoordinator: PHPickerViewControllerDelegate {
  func picker(_ picker: PHPickerViewController, didFinishPicking results: [PHPickerResult]) {
    picker.dismiss(animated: true)
    if results.isEmpty {
      finish(with: .success([]))
      return
    }
    importResults(results, index: 0, assets: [])
  }
}

extension FloraCameraPickerCoordinator: UIImagePickerControllerDelegate,
  UINavigationControllerDelegate {
  func imagePickerControllerDidCancel(_ picker: UIImagePickerController) {
    picker.dismiss(animated: true)
    finish(with: .success([]))
  }

  func imagePickerController(
    _ picker: UIImagePickerController,
    didFinishPickingMediaWithInfo info: [UIImagePickerController.InfoKey: Any]
  ) {
    picker.dismiss(animated: true)
    guard let image = (info[.editedImage] as? UIImage) ?? (info[.originalImage] as? UIImage) else {
      finish(with: .failure(floraCameraError(
        FloraCameraErrorCode.assetCopyFailed,
        "The camera returned no photo."
      )))
      return
    }
    do {
      finish(with: .success([try FloraCameraAssets.writeCapturedImage(image)]))
    } catch {
      finish(with: .failure(error))
    }
  }
}
