// swiftc Monitor.swift Panel.swift Tests.swift -o /tmp/test-menu && /tmp/test-menu
import AppKit
import Network

@main
struct Tests {
    @MainActor static func main() throws {
        let fixture = Data(#"""
        {"ok":true,"tabs":[
          {"id":"1","name":"Build","agent":null,"cwd":"/work/Tools","busy":true},
          {"id":"2","title":"Review","agent":"claude","state":"waiting","busy":false},
          {"id":"3","state":"idle","busy":false},
          {"id":"4","state":"auth_required","busy":false},
          {"id":"5","state":"blocked","busy":false},
          {"id":"6","state":"working","agent":"codex","busy":true},
          {"id":"7","state":"future","busy":false}
        ]}
        """#.utf8)
        let sessions = try JSONDecoder().decode(Sessions.self, from: fixture)
        precondition(sessions.count(.all) == 7 && sessions.count(.working) == 2)
        precondition(sessions.rows(.attention, query: "").map(\.id) == ["4", "5", "2"])
        precondition(sessions.rows(.all, query: "review").first?.id == "2")
        precondition(sessions.rows(.working, query: "TOOLS").first?.id == "1")
        precondition(sessions.rows(.working, query: "Codex").first?.id == "6")
        precondition(sessions.rows(.working, query: "Review").isEmpty)
        precondition(sessions.tabs.last?.phase == .unknown)

        precondition(webHome.scheme == "http" && webHome.host == "localhost" && webHome.port == 8765)
        precondition(webHome.path == "/" && webHome.query == nil)
        for tab in sessions.tabs {
            let url = URLComponents(url: tab.webURL, resolvingAgainstBaseURL: false)!
            precondition(url.host == webHome.host && url.port == webHome.port)
            precondition(url.queryItems == [URLQueryItem(name: "tab", value: tab.id)])
        }

        NSApplication.shared.setActivationPolicy(.accessory)
        let path = "/tmp/\(UUID().uuidString).sock"
        let monitor = Monitor(path: path)
        let parameters = NWParameters.tcp
        parameters.requiredLocalEndpoint = .unix(path: path)
        let server = try NWListener(using: parameters)
        defer { server.cancel(); unlink(path) }
        var requests = 0
        var peer: NWConnection?
        server.newConnectionHandler = { conn in
            DispatchQueue.main.async { peer = conn }
            conn.start(queue: .main)
            conn.receive(minimumIncompleteLength: 20, maximumLength: 256) { bytes, _, _, _ in
                precondition(bytes == Data("{\"cmd\":\"list_tabs\"}\n".utf8))
                DispatchQueue.main.async { requests += 1 }
            }
        }
        server.start(queue: .main)
        func until(line: UInt = #line, _ check: () -> Bool) {
            let limit = Date(timeIntervalSinceNow: 4)
            while !check() {
                precondition(Date() < limit, "timed out", line: line)
                RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.02))
            }
        }
        until { server.state == .ready }
        monitor.refresh()
        until { requests == 1 }
        until { monitor.item?.button?.title == " mdeck" }
        monitor.refresh()
        peer?.send(content: fixture, completion: .contentProcessed { _ in })
        peer?.send(content: Data([10]), completion: .contentProcessed { _ in })
        until { monitor.item?.button?.title == " 2/7" }
        precondition(requests == 1)

        // 実サーバーは改行で終わる 1 行を送った直後に接続を閉じる。
        monitor.refresh()
        until { requests == 2 }
        let empty = Data("{\"ok\":true,\"tabs\":[]}\n".utf8)
        peer?.send(content: empty, contentContext: .finalMessage, isComplete: true,
                   completion: .contentProcessed { _ in })
        until { monitor.item?.button?.title == " 0/0" }
        server.cancel()
        until { server.state == .cancelled }
        monitor.refresh()
        until { monitor.item == nil }
        print("OK: filters, count, stalled socket, recovery and shutdown")
    }
}
