import AppKit
import SwiftUI

/// CLI は停止中のサーバーを起動するため、ローカルソケットに直接問い合わせる。
/// サーバーは 1 行返すとすぐ切断する。切断通知より先に届いた分を最後まで読む。
private func readSessions(path: String) -> Sessions? {
    var address = sockaddr_un()
    address.sun_family = sa_family_t(AF_UNIX)
    let bytes = Array(path.utf8) + [0]
    guard bytes.count <= MemoryLayout.size(ofValue: address.sun_path) else { return nil }
    withUnsafeMutableBytes(of: &address.sun_path) { $0.copyBytes(from: bytes) }
    let fd = socket(AF_UNIX, SOCK_STREAM, 0)
    guard fd >= 0 else { return nil }
    defer { close(fd) }
    let length = socklen_t(MemoryLayout<sockaddr_un>.size)
    let connected = withUnsafePointer(to: &address) {
        $0.withMemoryRebound(to: sockaddr.self, capacity: 1) { connect(fd, $0, length) }
    }
    guard connected == 0 else { return nil }
    var on: Int32 = 1
    guard setsockopt(fd, SOL_SOCKET, SO_NOSIGPIPE, &on, socklen_t(MemoryLayout.size(ofValue: on))) == 0
        else { return nil }
    let stream = FileHandle(fileDescriptor: fd, closeOnDealloc: false)
    do {
        try stream.write(contentsOf: Data("{\"cmd\":\"list_tabs\"}\n".utf8))
        var response = Data()
        var buffer = [UInt8](repeating: 0, count: 16384)
        while true {
            let n = read(fd, &buffer, buffer.count)
            if n < 0 && errno == EINTR { continue }
            guard n > 0 else { return nil }
            response.append(contentsOf: buffer.prefix(n))
            guard response.count <= 4 << 20 else { return nil }
            if response.last == 10 {
                return try JSONDecoder().decode(Sessions.self, from: response)
            }
        }
    } catch {}
    return nil
}

final class Monitor {
    private let path: String
    private var inFlight = false
    private var timer: Timer?
    private let snapshot = Snapshot()
    private let popover = NSPopover()
    private(set) var item: NSStatusItem?

    init(path: String) {
        self.path = path
        popover.behavior = .transient
        popover.contentViewController = NSHostingController(rootView: Panel(snapshot: snapshot))
    }

    func refresh() {
        guard !inFlight else { return }
        inFlight = true
        timer?.invalidate()
        DispatchQueue.global(qos: .utility).async { [path] in
            let result = readSessions(path: path)
            DispatchQueue.main.async { self.finish(result) }
        }
        // 応答が止まっても、サーバーに待ちスレッドを増やさない。同じ接続で復帰を待つ。
        timer = Timer.scheduledTimer(withTimeInterval: 2, repeats: false) { [weak self] _ in
            self?.display(nil)
        }
    }

    private func finish(_ sessions: Sessions?) {
        inFlight = false
        timer?.invalidate()
        if let sessions {
            display(sessions)
        } else if let item {
            popover.close()
            NSStatusBar.system.removeStatusItem(item)
            self.item = nil
            snapshot.sessions = nil
        }
        timer = Timer.scheduledTimer(withTimeInterval: popover.isShown ? 2 : 5, repeats: false) {
            [weak self] _ in self?.refresh()
        }
    }

    private func display(_ sessions: Sessions?) {
        if item != nil && sessions == snapshot.sessions { return }
        snapshot.sessions = sessions
        if item == nil { item = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength) }
        guard let button = item?.button else { return }
        button.target = self
        button.action = #selector(toggle)
        let icon = sessions == nil ? "exclamationmark.triangle" : "terminal"
        button.image = NSImage(systemSymbolName: icon, accessibilityDescription: "MornDeck")
        button.imagePosition = .imageLeading
        button.font = .monospacedDigitSystemFont(ofSize: 12, weight: .medium)
        if let sessions {
            let active = sessions.count(.working)
            let all = sessions.tabs.count
            let waiting = sessions.count(.attention)
            button.title = " \(active)/\(all)"
            button.toolTip = "MornDeck  ·  " + label("全\(all)件  作業中 \(active)  要確認 \(waiting)",
                                                      "\(all) total  \(active) working  \(waiting) need input")
        } else {
            button.title = " mdeck"
            button.toolTip = label("MornDeck が応答していません", "MornDeck is not responding")
        }
        button.setAccessibilityLabel(button.toolTip)
    }

    @objc private func toggle() {
        guard let button = item?.button else { return }
        if popover.isShown {
            popover.performClose(nil)
        } else {
            refresh()
            // 初期値 320×320 のまま位置を決めると、一覧の展開後に上端が画面からはみ出す。
            if let view = popover.contentViewController?.view { popover.contentSize = view.fittingSize }
            popover.show(relativeTo: button.bounds, of: button, preferredEdge: .minY)
            popover.contentViewController?.view.window?.makeKey()
        }
    }
}
