import ExpoModulesCore
import Foundation
import UIKit
import UniformTypeIdentifiers

/**
 Expo bridge for the native document picker.

 `UIDocumentPickerViewController` runs with `asCopy: true`, so the selected URLs are
 temporary app-owned copies. They are copied into `caches/flora_files` before the promise
 resolves. No manifest permission or Info.plist usage description is required for the
 picker. No path or document content is ever logged.
 */
public final class FloraFilesModule: Module {
  private let store = FloraFilesStore()
  private let cacheQueue = DispatchQueue(label: "social.flora.mobile.flora_files")
  private var pickingInProgress = false
  private var activePickerDelegate: FloraFilesPickerDelegate?

  public func definition() -> ModuleDefinition {
    Name("FloraFiles")

    AsyncFunction("pickDocuments") { (options: FloraFilesPickOptions, promise: Promise) in
      guard !self.pickingInProgress else {
        throw FloraFilesError(
          code: "pick_in_progress",
          message: "Another document picking session is already in progress."
        )
      }
      guard let presenter = self.appContext?.utilities?.currentViewController() else {
        throw FloraFilesError(
          code: "read_failed",
          message: "The current view controller is unavailable."
        )
      }

      let delegate = FloraFilesPickerDelegate()
      let controller = UIDocumentPickerViewController(
        forOpeningContentTypes: FloraFilesStore.contentTypes(for: options.mimeTypes),
        asCopy: true
      )
      controller.allowsMultipleSelection = options.multiple
      controller.delegate = delegate
      controller.presentationController?.delegate = delegate

      if UIDevice.current.userInterfaceIdiom == .pad,
         let popover = controller.popoverPresentationController {
        popover.sourceView = presenter.view
        popover.sourceRect = CGRect(
          x: presenter.view.bounds.midX,
          y: presenter.view.bounds.maxY,
          width: 0,
          height: 0
        )
        popover.permittedArrowDirections = []
      }

      delegate.onPick = { [weak self] urls in
        guard let self else {
          return
        }
        self.pickingInProgress = false
        self.activePickerDelegate = nil
        do {
          let selected = options.multiple ? urls : Array(urls.prefix(1))
          let assets = try self.cacheQueue.sync {
            try self.store.importPicked(urls: selected)
          }
          promise.resolve(assets)
        } catch {
          promise.reject(error)
        }
      }

      delegate.onCancel = { [weak self] in
        guard let self else {
          return
        }
        self.pickingInProgress = false
        self.activePickerDelegate = nil
        promise.resolve([] as [[String: Any]])
      }

      self.pickingInProgress = true
      self.activePickerDelegate = delegate
      presenter.present(controller, animated: true)
    }.runOnQueue(.main)

    AsyncFunction("getInfo") { (uri: String) throws -> [String: Any] in
      try self.cacheQueue.sync {
        try self.store.getInfo(uri: uri)
      }
    }

    AsyncFunction("deleteCacheFile") { (uri: String) throws in
      try self.cacheQueue.sync {
        try self.store.deleteCacheFile(uri: uri)
      }
    }

    AsyncFunction("clearCache") { () throws in
      try self.cacheQueue.sync {
        try self.store.clearCache()
      }
    }
  }
}

/**
 JS-facing options. Defaults apply when the key is absent; the TypeScript wrapper always
 sends both fields.
 */
internal struct FloraFilesPickOptions: Record {
  @Field var multiple: Bool = false
  @Field var mimeTypes: [String] = []
}

internal final class FloraFilesPickerDelegate: NSObject, UIDocumentPickerDelegate,
  UIAdaptivePresentationControllerDelegate {
  var onPick: (([URL]) -> Void)?
  var onCancel: (() -> Void)?
  private var settled = false

  func documentPicker(_ controller: UIDocumentPickerViewController, didPickDocumentsAt urls: [URL]) {
    settle {
      self.onPick?(urls)
    }
  }

  func documentPickerWasCancelled(_ controller: UIDocumentPickerViewController) {
    settle {
      self.onCancel?()
    }
  }

  func presentationControllerDidDismiss(_ presentationController: UIPresentationController) {
    settle {
      self.onCancel?()
    }
  }

  private func settle(_ action: () -> Void) {
    guard !settled else {
      return
    }
    settled = true
    action()
  }
}
