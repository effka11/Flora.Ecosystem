import Foundation
import Security

/// Installation preview capability registered with the server.
struct SecurePushCapability: Equatable {
  let installationUuid: String
  let previewKeyId: String
  let publicKeyBase64Url: String
}

/// Typed failure of the Keychain-backed capability store.
enum SecurePushKeyStoreError: Error, LocalizedError {
  case keychain(OSStatus)
  case contextEncoding

  var errorDescription: String? {
    switch self {
    case .keychain(let status):
      return "FloraSecurePush: keychain operation failed (status \(status))"
    case .contextEncoding:
      return "FloraSecurePush: preview context could not be encoded"
    }
  }
}

/// Secure-preview state of one installation, mirroring the Android `SecurePushKeyStore`.
///
/// The notification service extension (`targets/flora_secure_push_nse`) is the reader of this
/// state, so the cross-target contract is frozen: Keychain service
/// `social.flora.secure-push.v1` with the `preview-private-key` and `preview-context` accounts,
/// and the App Group defaults key `enabled`. The X25519 private key never leaves the Keychain
/// (device-only, non-synchronizable, excluded from backups) and is never written to UserDefaults.
/// Remaining defaults keys are non-secret routing/UI state in the App Group suite.
final class SecurePushKeyStore {
  private struct PreviewContext: Codable {
    let owner: String
    let installationUuid: String
    let previewKeyId: String
  }

  private enum DefaultKey {
    static let publicKeyBase64Url = "publicKeyBase64Url"
    static let enabled = "enabled"
    static let activeConversation = "activeConversation"
    static let appForeground = "appForeground"
  }

  private static let keychainService = "social.flora.secure-push.v1"
  private static let privateKeyAccount = "preview-private-key"
  private static let contextAccount = "preview-context"
  private static let appGroupInfoKey = "FloraSecurePushAppGroup"
  private static let keychainGroupInfoKey = "FloraSecurePushKeychainGroup"

  private let defaults: UserDefaults
  private let accessGroup: String?

  init() {
    let appGroup = Bundle.main.object(forInfoDictionaryKey: Self.appGroupInfoKey) as? String
    if let appGroup, !appGroup.isEmpty, let suite = UserDefaults(suiteName: appGroup) {
      defaults = suite
    } else {
      defaults = .standard
    }
    accessGroup = Bundle.main.object(forInfoDictionaryKey: Self.keychainGroupInfoKey) as? String
  }

  /// Reuses the stored capability when it belongs to `ownerUserUuid` and the private key is
  /// still readable; otherwise rotates the keypair and installation UUID together.
  func ensure(ownerUserUuid: String) throws -> SecurePushCapability {
    let owner = normalize(ownerUserUuid)
    if let context = readContext(),
       context.owner == owner,
       readPrivateKey() != nil,
       let publicKey = defaults.string(forKey: DefaultKey.publicKeyBase64Url) {
      return SecurePushCapability(
        installationUuid: context.installationUuid,
        previewKeyId: context.previewKeyId,
        publicKeyBase64Url: publicKey
      )
    }
    clear()
    let keypair = try FloraSecurePushFFI.generatePreviewKeypair()
    try savePrivateKey(keypair.privateKeyBase64Url)
    let capability = SecurePushCapability(
      installationUuid: UUID().uuidString.lowercased(),
      previewKeyId: keypair.previewKeyId,
      publicKeyBase64Url: keypair.publicKeyBase64Url
    )
    try saveContext(
      PreviewContext(
        owner: owner,
        installationUuid: capability.installationUuid,
        previewKeyId: capability.previewKeyId
      )
    )
    defaults.set(capability.publicKeyBase64Url, forKey: DefaultKey.publicKeyBase64Url)
    return capability
  }

  func capability() -> SecurePushCapability? {
    guard let context = readContext(),
          let publicKeyBase64Url = defaults.string(forKey: DefaultKey.publicKeyBase64Url) else {
      return nil
    }
    return SecurePushCapability(
      installationUuid: context.installationUuid,
      previewKeyId: context.previewKeyId,
      publicKeyBase64Url: publicKeyBase64Url
    )
  }

  func ownerUserUuid() -> String? {
    readContext()?.owner
  }

  func readPrivateKey() -> String? {
    guard let data = readKeychainItem(account: Self.privateKeyAccount),
          let value = String(data: data, encoding: .utf8),
          !value.isEmpty else {
      return nil
    }
    return value
  }

  /// Default-on, matching the Kotlin store and the `enabled` key read by the extension.
  func previewsEnabled() -> Bool {
    defaults.object(forKey: DefaultKey.enabled) == nil
      ? true
      : defaults.bool(forKey: DefaultKey.enabled)
  }

  func setPreviewsEnabled(_ enabled: Bool) {
    defaults.set(enabled, forKey: DefaultKey.enabled)
  }

  func activeConversation() -> String? {
    defaults.string(forKey: DefaultKey.activeConversation)
  }

  func isAppForeground() -> Bool {
    defaults.bool(forKey: DefaultKey.appForeground)
  }

  func setActiveConversation(_ conversationUuid: String?) {
    let normalized = normalize(conversationUuid ?? "")
    if normalized.isEmpty {
      defaults.removeObject(forKey: DefaultKey.activeConversation)
    } else {
      defaults.set(normalized, forKey: DefaultKey.activeConversation)
    }
  }

  func setAppForeground(_ foreground: Bool) {
    defaults.set(foreground, forKey: DefaultKey.appForeground)
  }

  /// Drops the keypair, preview context and routing state; the user's preview opt-out survives.
  func clear() {
    let enabled = previewsEnabled()
    deleteKeychainItem(account: Self.privateKeyAccount)
    deleteKeychainItem(account: Self.contextAccount)
    for key in [
      DefaultKey.publicKeyBase64Url,
      DefaultKey.activeConversation,
      DefaultKey.appForeground,
    ] {
      defaults.removeObject(forKey: key)
    }
    defaults.set(enabled, forKey: DefaultKey.enabled)
  }

  private func readContext() -> PreviewContext? {
    guard let data = readKeychainItem(account: Self.contextAccount) else {
      return nil
    }
    return try? JSONDecoder().decode(PreviewContext.self, from: data)
  }

  private func savePrivateKey(_ value: String) throws {
    try saveKeychainItem(account: Self.privateKeyAccount, data: Data(value.utf8))
  }

  private func saveContext(_ context: PreviewContext) throws {
    let data: Data
    do {
      data = try JSONEncoder().encode(context)
    } catch {
      throw SecurePushKeyStoreError.contextEncoding
    }
    try saveKeychainItem(account: Self.contextAccount, data: data)
  }

  private func readKeychainItem(account: String) -> Data? {
    var query = keychainQuery(account: account)
    query[kSecReturnData as String] = true
    query[kSecMatchLimit as String] = kSecMatchLimitOne
    var item: CFTypeRef?
    guard SecItemCopyMatching(query as CFDictionary, &item) == errSecSuccess else {
      return nil
    }
    return item as? Data
  }

  private func saveKeychainItem(account: String, data: Data) throws {
    deleteKeychainItem(account: account)
    var attributes = keychainQuery(account: account)
    attributes[kSecValueData as String] = data
    // The extension decrypts previews while the device is locked; neither item leaves this
    // device and both are excluded from backups and iCloud Keychain.
    attributes[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
    let status = SecItemAdd(attributes as CFDictionary, nil)
    guard status == errSecSuccess else {
      throw SecurePushKeyStoreError.keychain(status)
    }
  }

  private func deleteKeychainItem(account: String) {
    _ = SecItemDelete(keychainQuery(account: account) as CFDictionary)
  }

  private func keychainQuery(account: String) -> [String: Any] {
    var query: [String: Any] = [
      kSecClass as String: kSecClassGenericPassword,
      kSecAttrService as String: Self.keychainService,
      kSecAttrAccount as String: account,
    ]
    if let accessGroup {
      query[kSecAttrAccessGroup as String] = accessGroup
    }
    return query
  }

  private func normalize(_ value: String) -> String {
    value.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
  }
}
