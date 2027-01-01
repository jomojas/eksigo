import AVFoundation
import Foundation

/// The microphone, for Real Talk: a conversation into a file on this phone, also with the screen locked. A call stops
/// it (iOS gives the microphone to the call) and it carries on afterwards when it can.
@Observable
final class TalkRecorder {
    enum Refusal: Error { case microphone, failed }

    /// The conversation being recorded.
    private(set) var id: String?
    private(set) var paused = false
    /// Paused by a call or another app, not by the learner.
    private(set) var interrupted = false
    /// How loud it is now, 0 to 1.
    private(set) var level: Double = 0
    /// Without the pauses.
    private(set) var seconds: Double = 0

    /// It stopped by itself: the longest time is up, or the phone is full.
    @ObservationIgnored var onEnd: (() -> Void)?

    static let longest: Double = 3 * 3600

    @ObservationIgnored private var recorder: AVAudioRecorder?
    @ObservationIgnored private var ticking: Task<Void, Never>?
    @ObservationIgnored private var watching: [NSObjectProtocol] = []
    @ObservationIgnored private var silentFor: Double = 0
    @ObservationIgnored private var goneFor: Double = 0
    @ObservationIgnored private var lastTick = ContinuousClock.now
    /// Nothing at all comes from the microphone.
    private(set) var silent = false

    static func allowed() async -> Bool { await AVAudioApplication.requestRecordPermission() }

    func start(_ id: String, into url: URL) async throws {
        guard self.id == nil else { return }
        guard await Self.allowed() else { throw Refusal.microphone }
        guard self.id == nil else { return }
        do {
            try await AudioSession.record()
            // Plain samples in a CAF file: it can still be read when the app is closed in the middle.
            let r = try AVAudioRecorder(url: url, settings: [AVFormatIDKey: kAudioFormatLinearPCM, AVSampleRateKey: 16_000, AVNumberOfChannelsKey: 1,
                                                             AVLinearPCMBitDepthKey: 16, AVLinearPCMIsFloatKey: false, AVLinearPCMIsBigEndianKey: false])
            r.isMeteringEnabled = true
            guard r.record() else { throw Refusal.failed }
            recorder = r
        } catch {
            AudioSession.endRecord()
            throw Refusal.failed
        }
        self.id = id
        (paused, interrupted, silent, seconds, level, silentFor, goneFor, lastTick) = (false, false, false, 0, 0, 0, 0, .now)
        watch()
        ticking = Task { [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(for: .milliseconds(100))
                self?.tick()
            }
        }
    }

    func pause() {
        guard id != nil, !paused else { return }
        recorder?.pause()
        (paused, level) = (true, 0)
    }

    func resume() async {
        guard id != nil, paused else { return }
        try? await AudioSession.record()
        guard let recorder, recorder.record() else { return }
        (paused, interrupted, goneFor) = (false, false, 0)
    }

    /// Ends it and says how long it was.
    @discardableResult
    func stop() -> Double {
        let length = seconds
        recorder?.stop()
        recorder = nil
        ticking?.cancel()
        ticking = nil
        watching.forEach(NotificationCenter.default.removeObserver)
        watching = []
        (id, paused, interrupted, level) = (nil, false, false, 0)
        AudioSession.endRecord()
        return length
    }

    private func tick() {
        let now = ContinuousClock.now
        let since = lastTick.duration(to: now) / .seconds(1)
        lastTick = now
        guard let recorder, !paused else { return }
        guard recorder.isRecording else {
            // A call says so in a moment (see `watch`). Nothing does when the phone is full: what there is, is kept.
            goneFor += since
            if goneFor > 3 { onEnd?() }
            return
        }
        goneFor = 0
        seconds += since
        recorder.updateMeters()
        let db = Double(recorder.averagePower(forChannel: 0))
        level = min(1, max(0, (db + 50) / 45))
        silentFor = db <= -119 ? silentFor + since : 0
        silent = silentFor > 5
        if seconds >= Self.longest { onEnd?() }
    }

    private func watch() {
        let center = NotificationCenter.default
        watching = [
            center.addObserver(forName: AVAudioSession.interruptionNotification, object: nil, queue: .main) { [weak self] note in
                let type = (note.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt).flatMap(AVAudioSession.InterruptionType.init)
                MainActor.assumeIsolated {
                    guard let self, self.id != nil else { return }
                    switch type {
                    case .began where !self.paused:
                        self.pause()
                        self.interrupted = true
                    case .ended: self.carryOn()
                    default: break
                    }
                }
            },
            center.addObserver(forName: AVAudioSession.mediaServicesWereResetNotification, object: nil, queue: .main) { [weak self] _ in
                // The recorder is gone with them; its file isn't.
                MainActor.assumeIsolated { self?.onEnd?() }
            },
        ]
    }

    /// After a call, or back in the app. iOS may refuse while the app isn't on the screen: then it is tried again
    /// when it is.
    func carryOn() {
        guard interrupted else { return }
        Task { await resume() }
    }

    #if DEBUG
    /// The recording screen without a microphone, to look at in the simulator.
    func pretend() { (id, seconds, level) = ("pretend", 754, 0.5) }
    #endif
}
