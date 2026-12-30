import ExpoModulesCore
import Foundation
import UserNotifications

/// Expo bridge over the native secure-push state.
///
/// The surface mirrors the Android `FloraSecurePushModule`: capability bootstrap, preview
/// opt-out and foreground/active-conversation routing. The private preview key never leaves the
/// Keychain, and no APNs or preview material is ever logged.
///
/// iOS keeps APNs registration inside the Expo notifications package, so `getPushToken`
/// returns `nil` and `clearPushToken` is a no-op; the Android module owns its FCM token.
public final class FloraSecurePushModule: Module {
  private let store = SecurePushKeyStore()

  public func definition() -> ModuleDefinition {
    Name("FloraSecurePush")

    Function("ensureCapability") { (ownerUserUuid: String) -> [String: Any] in
      let capability = try self.store.ensure(ownerUserUuid: ownerUserUuid)
      return [
        "installationUuid": capability.installationUuid,
        "securePreviewVersion": 1,
        "previewKeyId": capability.previewKeyId,
        "previewPublicKeyBase64Url": capability.publicKeyBase64Url,
      ]
    }

    Function("setPreviewsEnabled") { (enabled: Bool) in
      self.store.setPreviewsEnabled(enabled)
    }

    Function("arePreviewsEnabled") { () -> Bool in
      self.store.previewsEnabled()
    }

    Function("setActiveConversation") { (conversationUuid: String?) in
      self.store.setActiveConversation(conversationUuid)
    }

    Function("setAppForeground") { (foreground: Bool) in
      self.store.setAppForeground(foreground)
    }

    Function("cancelConversationNotification") { (conversationUuid: String) in
      let identifier = conversationUuid
        .trimmingCharacters(in: .whitespacesAndNewlines)
        .lowercased()
      guard !identifier.isEmpty else {
        return
      }
      let center = UNUserNotificationCenter.current()
      center.removePendingNotificationRequests(withIdentifiers: [identifier])
      center.removeDeliveredNotifications(withIdentifiers: [identifier])
    }

    Function("getPushToken") { () -> String? in
      nil
    }

    Function("clearPushToken") { () -> Void in
    }

    Function("clear") { () -> Void in
      self.store.clear()
    }
  }
}
