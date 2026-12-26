// The checks that need the real app: its own launch path, sound output, save-state list, printer
// folder, achievements screen and rumble, in the iOS Simulator with the real engine and cores.
//
// tools/verify/sim/build.sh makes the test bundle, hosted in the app. FIXTURES is the folder of
// games the Linux half made and OUT the file the rows go to, both on the Mac (a simulator app can
// read and write there); xcodebuild passes them on from TEST_RUNNER_FIXTURES and TEST_RUNNER_OUT.

import AVFAudio
import Combine
import QuartzCore
import XCTest
@testable import Continuum

private let fixtures = URL(fileURLWithPath: ProcessInfo.processInfo.environment["FIXTURES"] ?? "/")

struct Failed: Error, CustomStringConvertible {
    let description: String
}

func need(_ ok: Bool, _ why: @autoclosure () -> String) throws {
    if !ok { throw Failed(description: why()) }
}

/// The rows, written after every check so that a crash keeps the ones before it.
private enum Rows {
    static var all: [[String: Any]] = []

    static func add(_ row: [String: Any]) {
        all.append(row)
        guard let path = ProcessInfo.processInfo.environment["OUT"] else { return }
        let device = ProcessInfo.processInfo.environment["SIMULATOR_DEVICE_NAME"] ?? "?"
        let file: [String: Any] = ["where": "iOS Simulator arm64 (\(device))", "rows": all]
        try? JSONSerialization.data(withJSONObject: file, options: [.prettyPrinted, .sortedKeys])
            .write(to: URL(fileURLWithPath: path))
    }
}

struct Picture {
    let width: Int
    let height: Int
    /// 0xRRGGBB, top row first.
    let dots: [UInt32]

    init(_ frame: CapturedFrame) {
        width = Int(frame.width)
        height = Int(frame.height)
        let b = [UInt8](frame.rgba)
        dots = Self.dots(b, width * height, step: 4)
    }

    init(rgb file: URL, width: Int, height: Int) throws {
        let b = [UInt8](try Data(contentsOf: file))
        try need(b.count == width * height * 3, "\(file.lastPathComponent) is \(b.count) bytes")
        (self.width, self.height) = (width, height)
        dots = Self.dots(b, width * height, step: 3)
    }

    private static func dots(_ bytes: [UInt8], _ count: Int, step: Int) -> [UInt32] {
        (0..<count).map { (i: Int) -> UInt32 in
            let at = i * step
            let red = UInt32(bytes[at]), green = UInt32(bytes[at + 1]), blue = UInt32(bytes[at + 2])
            return red << 16 | green << 8 | blue
        }
    }

    var blank: Bool { dots.allSatisfy { $0 == dots[0] } }

    /// The share of dots whose colour here goes with that dot's usual colour in `other`: the
    /// colours themselves differ, since the app corrects them for its screen.
    func likeness(_ other: Picture) -> Double {
        guard dots.count == other.dots.count else { return 0 }
        var pairs: [UInt64: Int] = [:]
        for (a, b) in zip(dots, other.dots) { pairs[UInt64(a) << 32 | UInt64(b), default: 0] += 1 }
        var best: [UInt64: Int] = [:]
        for (pair, n) in pairs { best[pair >> 32] = max(best[pair >> 32] ?? 0, n) }
        return Double(best.values.reduce(0, +)) / Double(dots.count)
    }
}

/// The frame loop with a check in it: a display link that does what `MetalCanvas.tick` does to
/// the engine, and times it.
@MainActor
private final class Loop: NSObject {
    private let engine: ContinuumEngine
    private var link: CADisplayLink?
    private var body: ((Loop) -> Bool)?
    private var done: CheckedContinuation<Void, Never>?
    /// How long the engine took for each tick that ran one frame, in ms.
    private(set) var ms: [Double] = []
    /// Frames the game has run since the loop started, and how many this tick ran.
    private(set) var frames = 0
    private(set) var steps = 0

    /// The engine's clock moves by one of the game's frames a tick, whatever the screen does, so
    /// that every frame is seen: a slow test machine otherwise has two run in one tick, and three
    /// frames a game leaves empty look like one or two.
    var frameByFrame = false
    private var clock = 0.0

    init(_ engine: ContinuumEngine) { self.engine = engine }

    /// Runs until `body`, called after each tick, returns false.
    func run(_ body: @escaping (Loop) -> Bool) async {
        self.body = body
        let link = CADisplayLink(target: self, selector: #selector(tick(_:)))
        link.preferredFrameRateRange = CAFrameRateRange(minimum: 30, maximum: 120, preferred: 60)
        self.link = link
        await withCheckedContinuation { done in
            self.done = done
            link.add(to: .main, forMode: .common)
        }
    }

    @objc private func tick(_ link: CADisplayLink) {
        let start = CACurrentMediaTime()
        clock = frameByFrame && clock > 0 ? clock + 1000 / 59.74 : link.timestamp * 1000
        let telemetry = engine.tick(nowMillis: clock)
        let spent = (CACurrentMediaTime() - start) * 1000
        steps = Int(telemetry.steps)
        frames += steps
        if steps == 1 { ms.append(spent) }
        if body?(self) != true {
            link.invalidate()
            self.link = nil
            body = nil
            done?.resume()
            done = nil
        }
    }
}

private func percentile(_ values: [Double], _ p: Double) -> Double {
    let sorted = values.sorted()
    return sorted.isEmpty ? .nan : sorted[Int(Double(sorted.count - 1) * p)]
}

/// Frames of one colour, two at most in a row, between drawn ones (as the engine half counts them).
private func flickers(_ blank: [Bool]) -> Int {
    var n = 0, i = 0
    while i < blank.count {
        var end = i
        while end < blank.count, blank[end] == blank[i] { end += 1 }
        if blank[i], i > 0, end < blank.count, end - i <= 2 { n += end - i }
        i = end
    }
    return n
}

/// Stands in for retroachievements.org, which has no set for these games: answers what the app
/// asks from the file made beside each game.
final class Server: URLProtocol {
    static var answers: [String: Any] = [:]
    static var asked: [String] = []
    static let lock = NSLock()

    static let install: Void = {
        let old = class_getClassMethod(URLSessionConfiguration.self, #selector(getter: URLSessionConfiguration.default))!
        let new = class_getClassMethod(URLSessionConfiguration.self, #selector(getter: URLSessionConfiguration.withServer))!
        method_exchangeImplementations(old, new)
    }()

    override class func canInit(with request: URLRequest) -> Bool {
        request.url?.host?.hasSuffix("retroachievements.org") == true
    }

    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }

    override func startLoading() {
        var body = request.httpBody ?? Data()
        if body.isEmpty, let stream = request.httpBodyStream {
            stream.open()
            var chunk = [UInt8](repeating: 0, count: 4096)
            while true {
                let n = stream.read(&chunk, maxLength: chunk.count)
                guard n > 0 else { break }
                body.append(chunk, count: n)
            }
            stream.close()
        }
        let text = String(decoding: body, as: UTF8.self) + "&" + (request.url?.query ?? "")
        var fields: [String: String] = [:]
        for part in text.split(separator: "&") {
            let kv = part.split(separator: "=", maxSplits: 1).map(String.init)
            if kv.count == 2 { fields[kv[0]] = kv[1] }
        }
        let kind = fields["r"] ?? "?"
        Self.lock.lock()
        Self.asked.append(kind == "awardachievement" ? "\(kind) \(fields["a"] ?? "?")" : kind)
        var answer = Self.answers[kind] as? [String: Any]
        Self.lock.unlock()
        if kind == "awardachievement" { answer?["AchievementID"] = Int(fields["a"] ?? "") ?? 0 }
        let response = HTTPURLResponse(url: request.url!, statusCode: answer == nil ? 404 : 200,
                                       httpVersion: "HTTP/1.1", headerFields: nil)!
        client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
        if let answer, let data = try? JSONSerialization.data(withJSONObject: answer) {
            client?.urlProtocol(self, didLoad: data)
        }
        client?.urlProtocolDidFinishLoading(self)
    }

    override func stopLoading() {}
}

extension URLSessionConfiguration {
    @objc fileprivate class var withServer: URLSessionConfiguration {
        // The two are exchanged, so this is the system's own.
        let configuration = Self.withServer
        configuration.protocolClasses = [Server.self] + (configuration.protocolClasses ?? [])
        return configuration
    }
}

@MainActor
final class AppChecks: XCTestCase {
    private var host: EngineHost { EngineHost.shared! }
    private var engine: ContinuumEngine { host.engine }

    // MARK: Helpers

    private func check(_ row: String, _ name: String, _ body: @MainActor () async throws -> [String: Any]) async {
        let ready = await until(60) { EngineHost.shared?.engine.rendererSummary() != nil }
        var result: [String: Any] = ["row": row, "name": name]
        do {
            try need(ready, "the app's screen never came up: \(EngineHost.shared?.status ?? "no host")")
            GameCubeUnlockState.shared.set(true, host: host)
            for system in [GameSystem.gb, .gbc, .gba] { host.setCoreChoice("continuum_gb", for: system) }
            host.setCoreChoice("continuum_mini", for: .pokemini)
            result["metrics"] = try await body()
            result["pass"] = true
        } catch {
            result["pass"] = false
            result["why"] = "\(error)"
            XCTFail("#\(row) \(name): \(error)")
        }
        if let host = EngineHost.shared, host.running { try? await leave() }
        print("@@ROW \(result)")
        Rows.add(result)
    }

    private func until(_ seconds: Double, _ done: @MainActor () -> Bool) async -> Bool {
        let end = CACurrentMediaTime() + seconds
        while CACurrentMediaTime() < end {
            if done() { return true }
            try? await Task.sleep(nanoseconds: 20_000_000)
        }
        return done()
    }

    /// Puts a game in the app's folder and opens it the way a tap in the Library does.
    @discardableResult
    private func open(_ path: String, on core: String) throws -> LibraryEntry {
        let from = fixtures.appendingPathComponent(path)
        let to = documents.appendingPathComponent(from.lastPathComponent)
        try? FileManager.default.removeItem(at: to)
        try FileManager.default.copyItem(at: from, to: to)
        let entry = LibraryEntry(url: to)
        host.launch(entry: entry, resumingAuto: false)
        try need(host.running && host.activeCoreId == core,
                 "\(entry.name) did not open on \(core): \(host.status)")
        return entry
    }

    private var documents: URL {
        FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0]
    }

    /// Lets the app's own frame loop run the game for `frames`.
    private func play(_ frames: UInt64) async throws {
        let from = engine.frameCount()
        let ran = await until(Double(frames) / 15 + 20) { engine.frameCount() >= from + frames }
        try need(ran, "only \(engine.frameCount() - from) of \(frames) frames ran: \(host.status)")
    }

    /// The app's frame loop, stopped so that a check can run its own.
    private func takeOver() async throws -> Loop {
        // The screen starts its loop a moment after the game opens; stopped before that, it
        // would start all the same.
        try await play(1)
        guard let canvas else { throw Failed(description: "no game screen in the app") }
        canvas.stop()
        return Loop(engine)
    }

    private var canvas: MetalCanvas? {
        func find(_ view: UIView) -> MetalCanvas? {
            (view as? MetalCanvas) ?? view.subviews.lazy.compactMap(find).first
        }
        let windows = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.flatMap(\.windows)
        return windows.lazy.compactMap(find).first
    }

    /// Closes the game and waits for the screen to follow, as it has long done when a player taps
    /// the next one: a game opened in the same moment would find the loop `takeOver` stopped.
    private func leave() async throws {
        host.leavePlayer()
        let closed = await until(10) {
            guard let canvas = self.canvas else { return true }
            return Mirror(reflecting: canvas).children.first { $0.label == "drivesFrames" }?.value as? Bool == false
        }
        try need(closed, "the game's screen stayed on after closing")
    }

    private func option(_ core: String, _ key: String, _ value: String) throws {
        _ = try engine.setCoreOptionValue(coreId: core, key: key, value: value, forGame: false)
    }

    private func picture(_ width: Int, _ height: Int) throws -> Picture {
        Picture(try engine.captureFrame(width: UInt32(width), height: UInt32(height)))
    }

    // MARK: The checks

    func test02FourGames() async {
        await check("2", "Four GB and GBC games, 600 frames each") {
            var games: [[String: Any]] = []
            for game in ["libbet.gb", "adjustris.gb", "ucity.gbc", "petris.gbc"] {
                let theirs = Int(try String(contentsOf: fixtures.appendingPathComponent("bess/\(game).blanks"))
                    .trimmingCharacters(in: .whitespacesAndNewlines)) ?? 0
                try open("homebrew/\(game)", on: "continuum_gb")
                let loop = try await takeOver()
                loop.frameByFrame = true
                var blank: [Bool] = [], sound: [Float] = [], trouble: String?
                await loop.run { loop in
                    // Start and A in turn, a few frames each, to get past the title.
                    var buttons = [Bool](repeating: false, count: 17)
                    if (20..<26).contains(loop.frames % 60) { buttons[loop.frames / 60 % 2 == 0 ? 9 : 1] = true }
                    self.engine.applyGamepadFrom(port: 0, source: .gamepad, buttons: buttons, axes: [0, 0, 0, 0])
                    sound += self.engine.drainAudio(maxFrames: 4096)
                    if loop.steps > 1, loop.frames > loop.steps { trouble = "\(loop.steps) frames in one tick" }
                    if loop.steps > 0 {
                        do { blank.append(try self.picture(160, 144).blank) } catch { trouble = "\(error)" }
                    }
                    return loop.frames < 600 && trouble == nil
                }
                self.engine.applyGamepadFrom(port: 0, source: .gamepad, buttons: [], axes: [])
                if let trouble { throw Failed(description: "\(game): \(trouble)") }
                let median = percentile(loop.ms, 0.5), p99 = percentile(loop.ms, 0.99)
                let drawn = blank.filter { !$0 }.count
                let rms = (sound.reduce(0) { $0 + Double($1 * $1) } / Double(max(1, sound.count))).squareRoot()
                let clipped = sound.filter { abs($0) >= 0.9999 }.count
                try need(drawn * 2 > blank.count, "\(game): \(drawn) of \(blank.count) frames had a picture")
                try need(flickers(blank) <= theirs, "\(game): \(flickers(blank)) blank frames flickered, \(theirs) on SameBoy")
                try need(rms > 0.0005, "\(game): silent (\(rms))")
                try need(clipped == 0, "\(game): \(clipped) sound samples were cut off")
                try need(median < 16.7, "\(game): \(median) ms a frame")
                games.append(["game": game, "frames": loop.frames, "drawn": drawn, "median_ms": median, "p99_ms": p99,
                              "flicker": max(0, flickers(blank) - theirs), "rms": rms * 32768, "clipped": clipped])
                try await leave()
            }
            return ["games": games]
        }
    }

    func test03AdvanceSaves() async {
        await check("3", "GBA saves, through the app's own save files") {
            var saves: [[String: Any]] = []
            for kind in ["sram", "flash64", "flash128", "eeprom"] {
                @MainActor func now() throws -> Data {
                    try engine.readMemory(region: .saveRam, offset: 0, length: Self.saveSizes[kind]!)
                }
                let entry = try open("roms/save_\(kind).gba", on: "continuum_gb")
                try await play(180)
                let made = try now()
                try need(Set(made).count > 16, "\(kind): the game wrote no save")
                try await leave()
                let file = SaveStateDisk.batteryURL(gameId: SaveStates.gameId(for: entry))!
                let kept = try Data(contentsOf: file)
                try need(kept.prefix(made.count) == made, "\(kind): the file is not the save the game made")
                try open("roms/save_\(kind).gba", on: "continuum_gb")
                try await play(180)
                try need(try now() == made, "\(kind): the save changed on reopening")
                try await leave()
                saves.append(["kind": kind, "bytes": made.count, "file_bytes": kept.count])
            }
            return ["saves": saves]
        }
    }

    private static let saveSizes: [String: UInt64] =
        ["sram": 0x8000, "flash64": 0x10000, "flash128": 0x20000, "eeprom": 0x2000]

    /// The same minute before anything else, not a row of the table: a simulator that has just
    /// started is still busy with itself, and its figures say how much that matters.
    func test01Settling() async { await soak("0", steady: true) }
    func test04SteadySoundOn() async { await soak("4", steady: true) }
    func test06SteadySoundOff() async { await soak("6", steady: false) }

    /// A minute of a heavy Advance game with the app's own sound output playing it.
    private func soak(_ row: String, steady: Bool) async {
        await check(row, "A minute of a heavy GBA game, Steady Sound \(steady ? "on" : "off")") {
            host.emulation.steadySound = steady
            defer { host.emulation.steadySound = true }
            try open("roms/soak.gba", on: "continuum_gb")
            let audio = host.audio
            try need(audio.isRunning, "no sound: \(audio.status)")
            let loop = try await takeOver()
            let start = CACurrentMediaTime() + 3 // the queue has filled by then
            var from: (gaps: Int, silent: Int, dropped: Int, played: Int, overruns: UInt64, frames: Int, ticks: Int)?
            var stretch: [Double] = [], depth: [Double] = []
            // A stall of the test machine itself: this loop called late, or its sound device
            // asking for much more than the time that passed, to catch up. A gap in the sound
            // within half a second of one is put down to it; any other is the app's own.
            var stalls = 0, stalled = 0.0, unexplained = 0
            var last: (at: Double, asked: Int, gaps: Int)?
            // Every ten seconds, for the log.
            var tens: [String] = []
            var ten = (at: start, ticks: 0, gaps: 0, stalls: 0, played: 0)
            await loop.run { loop in
                audio.pump()
                let now = CACurrentMediaTime()
                guard now >= start else { return true }
                let ring = audio.ring
                if from == nil {
                    from = (ring.underruns, ring.silenceFrames, ring.droppedFrames, ring.renderedFrames,
                            self.engine.audioStats().overruns, loop.frames, loop.ms.count)
                }
                let asked = ring.renderedFrames + ring.silenceFrames
                if let last {
                    let passed = now - last.at, wanted = Double(asked - last.asked) / audio.sampleRate
                    if passed > 0.033 || wanted > passed + 0.033 { stalls += 1; stalled = now }
                    if ring.underruns > last.gaps, now - stalled > 0.5 { unexplained += ring.underruns - last.gaps }
                }
                last = (now, asked, ring.underruns)
                if ten.played == 0 { ten = (now, depth.count, ring.underruns, stalls, ring.renderedFrames) }
                if now >= ten.at + 10 {
                    let part = depth[ten.ticks...], pulled = stretch[ten.ticks...]
                    tens.append(String(format: "%d gaps, %d stalls, queue %.0f ms, stretch %+.2f%%, %.2f s played",
                                       ring.underruns - ten.gaps, stalls - ten.stalls, part.reduce(0, +) / Double(part.count),
                                       pulled.reduce(0, +) / Double(pulled.count),
                                       Double(ring.renderedFrames - ten.played) / audio.sampleRate))
                    ten = (now, depth.count, ring.underruns, stalls, ring.renderedFrames)
                }
                stretch.append(self.engine.audioStretchPercent())
                depth.append(Double(ring.bufferedFrames) / audio.sampleRate * 1000)
                return now < start + 60
            }
            let ring = audio.ring, was = from!
            let ms = Array(loop.ms[was.ticks...])
            let (low, high) = (stretch.min()!, stretch.max()!)
            let played = Double(ring.renderedFrames - was.played) / audio.sampleRate
            let metrics: [String: Any] = [
                "seconds": 60, "frames": loop.frames - was.frames, "sound_seconds_played": played,
                "median_ms": percentile(ms, 0.5), "p99_ms": percentile(ms, 0.99), "max_ms": ms.max() ?? 0,
                "underruns": ring.underruns - was.gaps, "underruns_unexplained": unexplained, "stalls": stalls,
                "silent_frames": ring.silenceFrames - was.silent,
                "overflow_frames": ring.droppedFrames - was.dropped,
                "engine_overruns": Int(self.engine.audioStats().overruns - was.overruns),
                "stretch_low_percent": low, "stretch_high_percent": high,
                "queue_low_ms": depth.min()!, "queue_high_ms": depth.max()!, "rate": audio.sampleRate,
            ]
            print("@@SOAK \(metrics)")
            print("@@SOAK io \(AVAudioSession.sharedInstance().ioBufferDuration * 1000) ms, tens: \(tens)")
            try need(played > 55, "only \(played) s of sound played: \(metrics)")
            try need(steady ? low < high && low >= -2 && high <= 2 : low == 0 && high == 0,
                     "the stretch was \(low) to \(high)%: \(metrics)")
            try need(percentile(ms, 0.5) < 16.7, "too slow: \(metrics)")
            try need(ring.droppedFrames == was.dropped, "sound was thrown away: \(metrics)")
            try need(unexplained == 0, "gaps with nothing to blame but the app: \(metrics)")
            return metrics
        }
    }

    func test09Achievements() async {
        await check("9", "Achievements unlock and are shown") {
            _ = Server.install
            let store = host.achievements
            var sets: [[String: Any]] = []
            for game in ["ra.gb", "ra.gbc", "ra_gba.gba"] {
                let data = try Data(contentsOf: fixtures.appendingPathComponent("roms/\(game).json"))
                let answers = try JSONSerialization.jsonObject(with: data) as? [String: Any] ?? [:]
                Server.lock.withLock {
                    Server.answers = answers
                    Server.asked = []
                }
                if store.username == nil {
                    store.login(username: "verify", password: "verify")
                    let inside = await until(20) { store.username != nil }
                    try need(inside, "the login did not finish: \(store.line)")
                }
                var toasts: [String] = [], lines: [String] = []
                let watch = [store.$toast.sink { if let t = $0?.title { toasts.append(t) } },
                             host.$status.sink { if $0.hasPrefix("achievement unlocked: ") { lines.append($0) } }]
                defer { watch.forEach { $0.cancel() } }
                try open("roms/\(game)", on: "continuum_gb")
                let unlocked = await until(60) { !store.liveRows.isEmpty && store.liveRows.allSatisfy(\.unlocked) }
                let rows = store.liveRows
                try need(unlocked, "\(game): \(rows.filter(\.unlocked).count) of \(rows.count) unlocked; \(store.line); asked \(Server.asked)")
                // The pop-ups take turns, four seconds each.
                let shown = await until(Double(rows.count) * 4 + 10) { toasts.count >= rows.count }
                try need(shown && lines.count == rows.count,
                         "\(game): \(rows.count) unlocked, \(toasts.count) pop-ups, \(lines.count) lines")
                let told = Set(Server.asked.filter { $0.hasPrefix("awardachievement") }).count
                try need(told == rows.count, "\(game): the server was told of \(told) of \(rows.count)")
                sets.append(["game": game, "unlocked": rows.map(\.title), "popups": toasts.count, "sent_to_server": told])
                try await leave()
            }
            store.logout()
            return ["sets": sets]
        }
    }

    func test11Printer() async {
        await check("11", "Game Boy Printer pictures in Files") {
            let folder = documents.appendingPathComponent("Game Boy Printer")
            try? FileManager.default.removeItem(at: folder)
            try open("roms/printer.gb", on: "continuum_gb")
            try option("continuum_gb", "cboy_printer", "on")
            defer { try? option("continuum_gb", "cboy_printer", "off") }
            try open("roms/printer.gb", on: "continuum_gb")
            @MainActor func files() -> [URL] {
                ((try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil)) ?? [])
                    .filter { $0.pathExtension == "png" }
            }
            let printed = await until(60) { !files().isEmpty }
            try need(printed, "nothing was printed in a minute: \(host.status)")
            let file = files()[0]
            guard let image = UIImage(contentsOfFile: file.path)?.cgImage else {
                throw Failed(description: "\(file.lastPathComponent) is not a picture")
            }
            var grey = [UInt8](repeating: 0, count: image.width * image.height)
            let space = CGColorSpaceCreateDeviceGray()
            let drawn = grey.withUnsafeMutableBytes { b -> Bool in
                guard let c = CGContext(data: b.baseAddress, width: image.width, height: image.height, bitsPerComponent: 8,
                                        bytesPerRow: image.width, space: space, bitmapInfo: CGImageAlphaInfo.none.rawValue)
                else { return false }
                c.interpolationQuality = .none
                c.draw(image, in: CGRect(x: 0, y: 0, width: image.width, height: image.height))
                return true
            }
            try need(drawn, "the picture could not be read back")
            try need(image.width == 640 && image.height % 4 == 0 && image.height >= 128,
                     "the picture is \(image.width)x\(image.height), not four times a 160-dot print")
            let shades = Set(grey).count
            try need(shades > 1, "the picture is blank")
            // Four times the size: every dot is a block of sixteen.
            let blocks = stride(from: 0, to: image.height, by: 4).allSatisfy { y in
                stride(from: 0, to: image.width, by: 4).allSatisfy { x in
                    (0..<16).allSatisfy { grey[(y + $0 / 4) * image.width + x + $0 % 4] == grey[y * image.width + x] }
                }
            }
            try need(blocks, "the picture is not a clean four times enlargement")
            return ["file": "Game Boy Printer/\(file.lastPathComponent)", "width": image.width, "height": image.height,
                    "shades": shades, "said": host.status]
        }
    }

    func test12SameBoyStates() async {
        await check("12", "SameBoy states through the app's import") {
            var states: [[String: Any]] = []
            for game in ["adjustris.gb", "ucity.gbc"] {
                let entry = try open("homebrew/\(game)", on: "continuum_gb")
                try await play(10)
                let data = try Data(contentsOf: fixtures.appendingPathComponent("bess/\(game).s0"))
                let theirs = try Picture(rgb: fixtures.appendingPathComponent("bess/\(game).rgb"), width: 160, height: 144)
                let id = SaveStates.gameId(for: entry)
                let before = Set(host.saveStates.records.map(\.id))
                try need(host.saveStates.importState(data, named: "\(game).s0", intoGameId: id), "\(game): \(host.status)")
                guard let record = host.saveStates.records.first(where: { !before.contains($0.id) }) else {
                    throw Failed(description: "\(game): the import made no slot")
                }
                let loop = try await takeOver()
                try need(host.saveStates.load(record), "\(game): \(host.status)")
                var black = 0, like = 0.0, trouble: String?
                await loop.run { loop in
                    guard loop.steps > 0 else { return true }
                    do {
                        let p = try self.picture(160, 144)
                        if p.blank { black += 1 }
                        if loop.frames >= 57 { like = max(like, p.likeness(theirs)) }
                    } catch { trouble = "\(error)" }
                    return loop.frames < 63 && trouble == nil
                }
                if let trouble { throw Failed(description: "\(game): \(trouble)") }
                try need(black <= 1, "\(game): \(black) blank frames")
                try need(like > 0.95, "\(game): \(like * 100)% like SameBoy's own picture 60 frames on")
                states.append(["game": game, "state_bytes": data.count, "like_sameboy_percent": like * 100, "black_frames": black])
                try await leave()
            }
            return ["states": states]
        }
    }

    func test18MiniRestart() async {
        await check("18", "Pokemon Mini save across Restart") {
            // What the test game writes: one byte while it plays, one only as the console goes off.
            let bytes: [(Int, UInt8)] = [(0x0456, 0xA7), (0x0123, 0x5A)]
            @MainActor func save() throws -> Data { try engine.readMemory(region: .saveRam, offset: 0, length: 0x2000) }
            let entry = try open("roms/eeprom.min", on: "continuum_mini")
            try await play(240)
            try need([UInt8](try save())[bytes[0].0] == bytes[0].1, "the game saved nothing")
            host.restartForCoreSettings()
            try need(host.running, "the game did not come back: \(host.status)")
            let file = SaveStateDisk.batteryURL(gameId: SaveStates.gameId(for: entry))!
            let kept = [UInt8](try Data(contentsOf: file))
            for (at, v) in bytes {
                try need(at < kept.count && kept[at] == v, String(format: "byte $%04X was lost from the save file", at))
            }
            // It resumed where it was, with the console still on: the second byte is not due yet.
            try await play(120)
            try need([UInt8](try save())[bytes[0].0] == bytes[0].1, "the save was lost over Restart")
            // With auto-save off Restart starts the game afresh, from the save file alone.
            host.saveStates.autoSavesEnabled = false
            defer { host.saveStates.autoSavesEnabled = true }
            host.restartForCoreSettings()
            try need(host.running, "the game did not come back: \(host.status)")
            try await play(120)
            let after = [UInt8](try save())
            for (at, v) in bytes { try need(after[at] == v, String(format: "byte $%04X was lost over Restart", at)) }
            try await leave()
            try open("roms/eeprom.min", on: "continuum_mini")
            try await play(120)
            let again = [UInt8](try save())
            for (at, v) in bytes { try need(again[at] == v, String(format: "byte $%04X was lost over closing", at)) }
            return ["save_bytes": kept.count, "kept": bytes.count, "restarts": 2, "closes": 1]
        }
    }

    /// A word the GameCube test game draws: 32 columns, a quarter of the screen each.
    private func word(_ p: Picture, _ band: Int) -> UInt32 {
        let y = (band * 60 + 30) * p.height / 240
        return (0..<32).reduce(0) { v, i in
            v << 1 | (p.dots[y * p.width + (i * 20 + 10) * p.width / 640] & 0xFF > 0x80 ? 1 : 0)
        }
    }

    func test19CardB() async {
        await check("19", "GameCube memory card B, set in Core settings") {
            var sizes: [[String: Any]] = []
            try open("roms/cards.dol", on: "continuum_gc")
            defer { try? option("continuum_gc", "cgc_memory_card_b", "empty") }
            for (size, bytes) in [("59", 512 << 10), ("251", 2 << 20), ("1019", 8 << 20), ("empty", 0)] {
                try option("continuum_gc", "cgc_memory_card_b", size)
                // Restart from the settings screen resumes where the game was, and this one asks
                // about its cards only at the start.
                try open("roms/cards.dol", on: "continuum_gc")
                try await play(15)
                let p = try picture(640, 480)
                let (status, id, a) = (word(p, 0), word(p, 1), word(p, 3))
                try need((status & 0x1000 != 0) == (bytes > 0), String(format: "%@: slot B's status is %08X", size, status))
                try need(Int(id) == bytes >> 17, String(format: "%@: slot B's card says %08X", size, id))
                try need(a == 16, String(format: "%@: slot A's card says %08X", size, a))
                sizes.append(["blocks": size, "card_id": String(format: "%08X", id), "bytes": bytes])
            }
            return ["sizes": sizes]
        }
    }

    func test20Rumble() async {
        await check("20", "GameCube rumble stops when the game closes") {
            // `RumblePlayer` is what turns the engine's rumble into haptics. The simulator has no
            // motors, so what is read is whether the player is playing, not a motor.
            @MainActor func playing() -> Bool {
                Mirror(reflecting: RumblePlayer.shared).children.first { $0.label == "lastActive" }?.value as? Bool ?? false
            }
            @MainActor func asked() -> String {
                let phone = Mirror(reflecting: RumblePlayer.shared).children.first { $0.label == "phone" }!.value
                let said = Mirror(reflecting: phone).children.first { $0.label == "lastFailure" }?.value
                return "\(said ?? "?")"
            }
            try open("roms/rumble.dol", on: "continuum_gc")
            let on = await until(30) { engine.rumbleState(port: 0).strong > 0 && playing() }
            let strong = engine.rumbleState(port: 0).strong
            try need(on, "the game's rumble never reached the player (engine \(strong), playing \(playing()))")
            let motor = asked()
            try await play(30)
            try need(playing(), "the rumble did not last")
            host.leavePlayer()
            let from = CACurrentMediaTime()
            let off = await until(3) { !playing() }
            let after = (CACurrentMediaTime() - from) * 1000
            try need(engine.rumbleState(port: 0).strong == 0, "the engine still rumbles after closing")
            try need(off, "the rumble was still on three seconds after the game closed")
            return ["strength": strong, "off_after_ms": after, "motor": motor]
        }
    }
}
