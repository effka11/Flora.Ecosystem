import AVFoundation
import ExpoModulesCore
import Foundation

/// Expo bridge over the native voice recorder.
///
/// The surface mirrors the Android `FloraAudioModule`: permission request, start/stop/cancel,
/// status, MPEG-4/AAC output in the module cache and the same duration and size caps. Playback
/// stays owned by `expo-audio`; this module only captures and finalizes recordings.
public final class FloraAudioModule: Module {
  private enum Limits {
    static let mimeType = "audio/mp4"
    static let cacheDirectoryName = "flora_audio"
    static let fileExtension = "m4a"
    static let minDurationMs: Double = 1_000
    static let maxDurationMs: Double = 30 * 60_000
    static let maxUploadBytes = 14 * 1024 * 1024
    static let sizeStopMarginBytes = 64 * 1024
    static let sizeCheckInterval: TimeInterval = 0.25
    static let minLevelDbfs: Double = -160
  }

  private enum ErrorCode {
    static let alreadyRecording = "recording_already_in_progress"
    static let notRecording = "not_recording"
    static let tooLarge = "recording_too_large"
    static let recordingFailed = "recording_failed"
    static let permissionDenied = "microphone_permission_denied"
    static let invalidSource = "invalid_source"
    static let playerNotFound = "player_not_found"
    static let playerFailed = "player_failed"
  }

  private var recorder: AVAudioRecorder?
  private var recordingFile: URL?
  private var startedAt: Date?
  private var sessionMaxDurationMs: Double = Limits.maxDurationMs
  private var pendingAsset: [String: Any]?
  private var pendingFile: URL?
  private var pendingFailureCode: String?
  private var cancelRequested = false
  private var watchdog: Timer?
  private var interruptionObserver: NSObjectProtocol?
  private var sessionConfigured = false
  private var previousCategory: AVAudioSession.Category?
  private var previousMode: AVAudioSession.Mode?
  private var previousOptions: AVAudioSession.CategoryOptions?
  private var players: [String: AVAudioPlayer] = [:]
  private var playbackSessionConfigured = false
  private var playbackPreviousCategory: AVAudioSession.Category?
  private var playbackPreviousMode: AVAudioSession.Mode?
  private var playbackPreviousOptions: AVAudioSession.CategoryOptions?

  public func definition() -> ModuleDefinition {
    Name("FloraAudio")

    OnCreate {
      self.observeInterruptions()
    }

    OnDestroy {
      self.teardown()
    }

    AsyncFunction("requestMicrophonePermissions") { (promise: Promise) in
      self.requestMicrophonePermissions(promise: promise)
    }

    AsyncFunction("startRecording") { (requestedMaxDurationMs: Double) -> [String: Any] in
      try self.startRecording(requestedMaxDurationMs: requestedMaxDurationMs)
    }.runOnQueue(.main)

    AsyncFunction("stopRecording") { () -> [String: Any]? in
      try self.stopRecording()
    }.runOnQueue(.main)

    AsyncFunction("cancelRecording") { () -> Void in
      self.cancelRecording()
    }.runOnQueue(.main)

    AsyncFunction("getRecordingStatus") { () -> String in
      self.recorder == nil ? "idle" : "recording"
    }.runOnQueue(.main)

    AsyncFunction("getRecordingLevel") { () -> Double in
      self.recordingLevel()
    }.runOnQueue(.main)

    AsyncFunction("createPlayer") { (sourceUri: String, promise: Promise) in
      self.createPlayer(sourceUri: sourceUri, promise: promise)
    }.runOnQueue(.main)

    AsyncFunction("play") { (playerId: String, promise: Promise) in
      self.play(playerId: playerId, promise: promise)
    }.runOnQueue(.main)

    AsyncFunction("pause") { (playerId: String) throws -> Void in
      try self.pausePlayer(playerId)
    }.runOnQueue(.main)

    AsyncFunction("seekTo") { (playerId: String, positionMs: Double) throws -> Void in
      try self.seekPlayer(playerId, positionMs: positionMs)
    }.runOnQueue(.main)

    AsyncFunction("getPlayerStatus") { (playerId: String) throws -> [String: Any] in
      try self.playerStatus(playerId)
    }.runOnQueue(.main)

    AsyncFunction("releasePlayer") { (playerId: String) -> Void in
      self.releasePlayer(playerId)
    }.runOnQueue(.main)

    AsyncFunction("releaseAllPlayers") { () -> Void in
      self.releaseAllPlayers()
    }.runOnQueue(.main)
  }

  // MARK: - Permissions

  private func requestMicrophonePermissions(promise: Promise) {
    let session = AVAudioSession.sharedInstance()
    switch session.recordPermission {
    case .granted:
      promise.resolve(["granted": true, "canAskAgain": true])
    case .denied:
      // iOS stops showing the system prompt after the first denial; only Settings can re-enable it.
      promise.resolve(["granted": false, "canAskAgain": false])
    case .undetermined:
      session.requestRecordPermission { granted in
        DispatchQueue.main.async {
          promise.resolve(["granted": granted, "canAskAgain": granted])
        }
      }
    @unknown default:
      promise.resolve(["granted": false, "canAskAgain": false])
    }
  }

  // MARK: - Recording lifecycle

  private func startRecording(requestedMaxDurationMs: Double) throws -> [String: Any] {
    if recorder != nil {
      throw audioError(ErrorCode.alreadyRecording, "A voice recording is already in progress.")
    }
    guard AVAudioSession.sharedInstance().recordPermission == .granted else {
      throw audioError(
        ErrorCode.permissionDenied,
        "Microphone permission is required to record voice messages."
      )
    }
    clearPending()

    let fileURL = try makeOutputURL()
    let session = AVAudioSession.sharedInstance()
    rememberSession(session)

    do {
      try session.setCategory(
        .playAndRecord,
        mode: .default,
        options: [.defaultToSpeaker, .allowBluetooth]
      )
      try session.setActive(true)
      sessionConfigured = true

      let newRecorder = try AVAudioRecorder(url: fileURL, settings: [
        AVFormatIDKey: Int(kAudioFormatMPEG4AAC),
        AVSampleRateKey: 44_100.0,
        AVNumberOfChannelsKey: 1,
        AVEncoderBitRateKey: 64_000,
        AVEncoderAudioQualityKey: AVAudioQuality.medium.rawValue,
      ])
      newRecorder.isMeteringEnabled = true
      guard newRecorder.prepareToRecord(), newRecorder.record() else {
        throw audioError(ErrorCode.recordingFailed, "The voice recorder could not start.")
      }

      recorder = newRecorder
      recordingFile = fileURL
      startedAt = Date()
      sessionMaxDurationMs = clampMaxDurationMs(requestedMaxDurationMs)
      scheduleWatchdog()
      return ["recordingId": fileURL.deletingPathExtension().lastPathComponent]
    } catch {
      cancelWatchdog()
      recorder?.stop()
      recorder = nil
      recordingFile = nil
      startedAt = nil
      try? FileManager.default.removeItem(at: fileURL)
      deactivateSession()
      if let exception = error as? Exception {
        throw exception
      }
      throw audioError(ErrorCode.recordingFailed, "The voice recorder could not start.")
    }
  }

  private func stopRecording() throws -> [String: Any]? {
    if let active = recorder {
      let fileURL = recordingFile
      cancelWatchdog()
      let durationMs = currentDurationMs(active)
      active.stop()
      recorder = nil
      recordingFile = nil
      startedAt = nil
      deactivateSession()

      guard let fileURL else {
        throw audioError(ErrorCode.recordingFailed, "The voice recording file is unavailable.")
      }
      return try consumeRecording(fileURL, durationMs: durationMs)
    }
    if cancelRequested {
      cancelRequested = false
      return nil
    }
    if let asset = pendingAsset {
      pendingAsset = nil
      pendingFile = nil
      return asset
    }
    if let code = pendingFailureCode {
      pendingFailureCode = nil
      throw failure(for: code)
    }
    throw audioError(ErrorCode.notRecording, "No voice recording is in progress.")
  }

  private func cancelRecording() {
    cancelWatchdog()
    if let active = recorder {
      active.stop()
    }
    recorder = nil
    if let fileURL = recordingFile {
      try? FileManager.default.removeItem(at: fileURL)
    }
    recordingFile = nil
    startedAt = nil
    if let pendingFile {
      try? FileManager.default.removeItem(at: pendingFile)
    }
    pendingAsset = nil
    pendingFile = nil
    pendingFailureCode = nil
    cancelRequested = true
    deactivateSession()
  }

  /// Live dBFS reading of the active capture. Metering is enabled at start; the surface reads as
  /// silence when no recorder is running and is clamped to [-160, 0].
  private func recordingLevel() -> Double {
    guard let active = recorder else {
      return Limits.minLevelDbfs
    }
    active.updateMeters()
    let power = Double(active.averagePower(forChannel: 0))
    guard power.isFinite else {
      return Limits.minLevelDbfs
    }
    return min(0, max(Limits.minLevelDbfs, power))
  }

  /// Finalizes the capture without a caller, e.g. on the duration/size cap or an interruption.
  /// The resulting asset is handed to the next `stopRecording` call.
  private func autoFinalize() {
    cancelWatchdog()
    guard let active = recorder else {
      return
    }
    let fileURL = recordingFile
    let durationMs = currentDurationMs(active)
    active.stop()
    recorder = nil
    recordingFile = nil
    startedAt = nil
    deactivateSession()

    guard let fileURL else {
      pendingFailureCode = ErrorCode.recordingFailed
      return
    }
    let sizeBytes = fileSize(fileURL)
    if sizeBytes <= 0 {
      try? FileManager.default.removeItem(at: fileURL)
      pendingFailureCode = ErrorCode.recordingFailed
      return
    }
    if sizeBytes > Limits.maxUploadBytes {
      try? FileManager.default.removeItem(at: fileURL)
      pendingFailureCode = ErrorCode.tooLarge
      return
    }
    pendingAsset = makeAsset(fileURL, durationMs: durationMs)
    pendingFile = fileURL
    pendingFailureCode = nil
  }

  private func consumeRecording(_ fileURL: URL, durationMs: Int) throws -> [String: Any] {
    let sizeBytes = fileSize(fileURL)
    if sizeBytes <= 0 {
      try? FileManager.default.removeItem(at: fileURL)
      throw audioError(ErrorCode.recordingFailed, "The voice recording is empty.")
    }
    if sizeBytes > Limits.maxUploadBytes {
      try? FileManager.default.removeItem(at: fileURL)
      throw audioError(ErrorCode.tooLarge, "The voice recording exceeds the maximum allowed size.")
    }
    return makeAsset(fileURL, durationMs: durationMs)
  }

  // MARK: - Playback

  private func createPlayer(sourceUri: String, promise: Promise) {
    guard let url = localFileURL(sourceUri) else {
      promise.reject(audioError(
        ErrorCode.invalidSource,
        "The audio source must be a local file:// URI."
      ))
      return
    }
    do {
      let player = try AVAudioPlayer(contentsOf: url)
      guard player.prepareToPlay() else {
        throw audioError(ErrorCode.playerFailed, "The audio player could not be prepared.")
      }
      let playerId = UUID().uuidString
      players[playerId] = player
      promise.resolve([
        "playerId": playerId,
        "durationMs": milliseconds(player.duration),
      ])
    } catch {
      promise.reject(normalizedPlaybackError(error, "The audio player could not be prepared."))
    }
  }

  private func play(playerId: String, promise: Promise) {
    guard let player = players[playerId] else {
      promise.reject(audioError(ErrorCode.playerNotFound, "The audio player is not available."))
      return
    }
    do {
      try preparePlaybackSession()
      guard player.play() else {
        throw audioError(ErrorCode.playerFailed, "The audio player could not start.")
      }
      promise.resolve()
    } catch {
      promise.reject(normalizedPlaybackError(error, "The audio player could not start."))
    }
  }

  private func pausePlayer(_ playerId: String) throws {
    let player = try playerFor(playerId)
    player.pause()
  }

  private func seekPlayer(_ playerId: String, positionMs: Double) throws {
    let player = try playerFor(playerId)
    let requestedSeconds = positionMs.isFinite ? max(0, positionMs / 1000) : 0
    player.currentTime = min(requestedSeconds, player.duration)
  }

  private func playerStatus(_ playerId: String) throws -> [String: Any] {
    let player = try playerFor(playerId)
    let durationMs = milliseconds(player.duration)
    let positionMs = min(milliseconds(player.currentTime), durationMs)
    return [
      "playing": player.isPlaying,
      "positionMs": positionMs,
      "durationMs": durationMs,
    ]
  }

  private func releasePlayer(_ playerId: String) {
    players.removeValue(forKey: playerId)?.stop()
    deactivatePlaybackIfIdle()
  }

  private func releaseAllPlayers() {
    players.values.forEach { $0.stop() }
    players.removeAll()
    deactivatePlaybackIfIdle()
  }

  private func playerFor(_ playerId: String) throws -> AVAudioPlayer {
    guard let player = players[playerId] else {
      throw audioError(ErrorCode.playerNotFound, "The audio player is not available.")
    }
    return player
  }

  private func localFileURL(_ sourceUri: String) -> URL? {
    guard !sourceUri.isEmpty, !sourceUri.contains("\u{0}") else {
      return nil
    }
    guard let url = URL(string: sourceUri), url.isFileURL else {
      return nil
    }
    return url
  }

  private func milliseconds(_ seconds: TimeInterval) -> Int {
    guard seconds.isFinite, seconds > 0 else {
      return 0
    }
    return Int((seconds * 1000).rounded())
  }

  private func normalizedPlaybackError(_ error: Error, _ description: String) -> Exception {
    if let exception = error as? Exception {
      return exception
    }
    return audioError(ErrorCode.playerFailed, description)
  }

  // MARK: - Playback session

  private func preparePlaybackSession() throws {
    // An active recorder owns the session; playback then rides its playAndRecord category.
    guard recorder == nil, !playbackSessionConfigured else {
      return
    }
    let session = AVAudioSession.sharedInstance()
    playbackPreviousCategory = session.category
    playbackPreviousMode = session.mode
    playbackPreviousOptions = session.categoryOptions
    try session.setCategory(.playback, mode: .default, options: [])
    try session.setActive(true)
    playbackSessionConfigured = true
  }

  private func deactivatePlaybackIfIdle() {
    guard players.isEmpty, playbackSessionConfigured else {
      return
    }
    playbackSessionConfigured = false
    let session = AVAudioSession.sharedInstance()
    try? session.setActive(false, options: .notifyOthersOnDeactivation)
    if let category = playbackPreviousCategory,
       let mode = playbackPreviousMode,
       let options = playbackPreviousOptions {
      try? session.setCategory(category, mode: mode, options: options)
    }
    playbackPreviousCategory = nil
    playbackPreviousMode = nil
    playbackPreviousOptions = nil
  }

  private func teardown() {
    releaseAllPlayers()
    cancelWatchdog()
    if let active = recorder {
      active.stop()
    }
    recorder = nil
    if let fileURL = recordingFile {
      try? FileManager.default.removeItem(at: fileURL)
    }
    recordingFile = nil
    startedAt = nil
    if let pendingFile {
      try? FileManager.default.removeItem(at: pendingFile)
    }
    pendingAsset = nil
    pendingFile = nil
    pendingFailureCode = nil
    cancelRequested = false
    deactivateSession()
    if let interruptionObserver {
      NotificationCenter.default.removeObserver(interruptionObserver)
      self.interruptionObserver = nil
    }
  }

  // MARK: - Limits

  private func scheduleWatchdog() {
    cancelWatchdog()
    watchdog = Timer.scheduledTimer(
      withTimeInterval: Limits.sizeCheckInterval,
      repeats: true
    ) { [weak self] _ in
      self?.checkLimits()
    }
    // Keep the cap watchdog running while the user tracks a scroll gesture.
    if let watchdog {
      RunLoop.main.add(watchdog, forMode: .common)
    }
  }

  private func cancelWatchdog() {
    watchdog?.invalidate()
    watchdog = nil
  }

  private func checkLimits() {
    guard let active = recorder, let fileURL = recordingFile else {
      return
    }
    let reachedDuration = Double(currentDurationMs(active)) >= sessionMaxDurationMs
    let reachedSize = fileSize(fileURL) >= Limits.maxUploadBytes - Limits.sizeStopMarginBytes
    if reachedDuration || reachedSize {
      autoFinalize()
    }
  }

  private func currentDurationMs(_ active: AVAudioRecorder) -> Int {
    let recordedMs = active.currentTime * 1000
    let elapsedMs = startedAt.map { Date().timeIntervalSince($0) * 1000 } ?? 0
    return max(0, Int(max(recordedMs, elapsedMs).rounded()))
  }

  private func clampMaxDurationMs(_ requested: Double) -> Double {
    guard requested.isFinite else {
      return Limits.maxDurationMs
    }
    return min(Limits.maxDurationMs, max(Limits.minDurationMs, requested.rounded()))
  }

  private func fileSize(_ fileURL: URL) -> Int {
    let attributes = try? FileManager.default.attributesOfItem(atPath: fileURL.path)
    return (attributes?[.size] as? NSNumber)?.intValue ?? 0
  }

  // MARK: - Files

  private func makeOutputURL() throws -> URL {
    let caches = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask)[0]
    let directory = caches.appendingPathComponent(Limits.cacheDirectoryName, isDirectory: true)
    do {
      try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
    } catch {
      throw audioError(ErrorCode.recordingFailed, "The recording directory could not be prepared.")
    }
    let name = "voice_\(timestamp()).\(Limits.fileExtension)"
    return directory.appendingPathComponent(name, isDirectory: false)
  }

  private func timestamp() -> String {
    let formatter = DateFormatter()
    formatter.locale = Locale(identifier: "en_US_POSIX")
    formatter.timeZone = TimeZone(identifier: "UTC")
    formatter.dateFormat = "yyyyMMdd'T'HHmmssSSS'Z'"
    return formatter.string(from: Date())
  }

  private func makeAsset(_ fileURL: URL, durationMs: Int) -> [String: Any] {
    [
      "uri": fileURL.absoluteString,
      "fileName": fileURL.lastPathComponent,
      "mimeType": Limits.mimeType,
      "durationMs": durationMs,
      "sizeBytes": fileSize(fileURL),
    ]
  }

  private func clearPending() {
    if let pendingFile {
      try? FileManager.default.removeItem(at: pendingFile)
    }
    pendingAsset = nil
    pendingFile = nil
    pendingFailureCode = nil
    cancelRequested = false
  }

  // MARK: - Audio session

  private func rememberSession(_ session: AVAudioSession) {
    guard previousCategory == nil else {
      return
    }
    previousCategory = session.category
    previousMode = session.mode
    previousOptions = session.categoryOptions
  }

  private func deactivateSession() {
    guard sessionConfigured else {
      return
    }
    sessionConfigured = false
    let session = AVAudioSession.sharedInstance()
    try? session.setActive(false, options: .notifyOthersOnDeactivation)
    if let category = previousCategory, let mode = previousMode, let options = previousOptions {
      try? session.setCategory(category, mode: mode, options: options)
    }
    previousCategory = nil
    previousMode = nil
    previousOptions = nil
  }

  private func observeInterruptions() {
    guard interruptionObserver == nil else {
      return
    }
    interruptionObserver = NotificationCenter.default.addObserver(
      forName: AVAudioSession.interruptionNotification,
      object: nil,
      queue: .main
    ) { [weak self] notification in
      self?.handleInterruption(notification)
    }
  }

  private func handleInterruption(_ notification: Notification) {
    guard
      let rawValue = notification.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt,
      let type = AVAudioSession.InterruptionType(rawValue: rawValue)
    else {
      return
    }
    if type == .began, recorder != nil {
      autoFinalize()
    }
    // `.ended` never resumes capture on its own: resuming without an explicit caller action would
    // surprise the user and break the pending-asset contract.
  }

  private func audioError(_ code: String, _ description: String) -> Exception {
    Exception(name: "FloraAudioError", description: description, code: code)
  }

  private func failure(for code: String) -> Exception {
    switch code {
    case ErrorCode.tooLarge:
      return audioError(code, "The voice recording exceeds the maximum allowed size.")
    default:
      return audioError(code, "The voice recording could not be finalized.")
    }
  }
}
