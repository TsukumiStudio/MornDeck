import CryptoKit
import SwiftUI
import WebKit
import UserNotifications

/// Mac の mdeck app の画面 (tailscale serve の /mdeck) を出す殻。画面と API は Web 版と同じものを使う
struct DeckView: View {
    let pairing: Pairing
    /// 開くタブの id (画面の ?tab=)
    var tab: String?
    /// トークンが合わない (画面がログインの欄を出した) ときに呼ぶ
    let onUnpair: (String?) -> Void

    /// つながらない理由。nil なら画面を出す
    @State private var failure: String?
    @State private var reloads = 0

    @State private var remote = false
    private var route: Pairing {
        var result = pairing
        if !remote, let local = pairing.local { result.url = local }
        return result
    }

    private var start: URL {
        guard let tab, var c = URLComponents(url: route.url, resolvingAgainstBaseURL: false) else { return route.url }
        c.queryItems = [URLQueryItem(name: "tab", value: tab)]
        return c.url ?? route.url
    }

    var body: some View {
        ZStack {
            Color(.systemBackground).ignoresSafeArea()
            DeckWebView(
                pairing: route,
                start: start,
                reloads: reloads,
                onLoad: { error in
                    if error != nil && route.url != pairing.url {
                        remote = true
                        failure = nil
                    } else { failure = error }
                },
                onDisconnect: { if route.url != pairing.url { remote = true } },
                onSignin: { onUnpair(L.tokenRejected) }
            )
            .id(route.url)
            .ignoresSafeArea()
            .opacity(failure == nil ? 1 : 0)
            if let failure {
                VStack(spacing: 16) {
                    Image(systemName: "wifi.exclamationmark")
                        .font(.system(size: 40))
                        .foregroundStyle(.secondary)
                    Text(L.cannotReach)
                        .font(.title3.bold())
                    Text(failure)
                        .font(.callout)
                        .foregroundStyle(.secondary)
                        .multilineTextAlignment(.center)
                    HStack(spacing: 12) {
                        Button(L.unpair) { onUnpair(nil) }
                            .buttonStyle(.bordered)
                        Button(L.retry) { remote = false; reloads += 1 }
                            .buttonStyle(.borderedProminent)
                    }
                    .controlSize(.large)
                    .padding(.top, 8)
                }
                .padding(32)
                .frame(maxWidth: 420)
            }
        }
    }
}

private struct DeckWebView: UIViewRepresentable {
    let pairing: Pairing
    let start: URL
    let reloads: Int
    /// 読み込めたら nil、だめなら理由
    let onLoad: (String?) -> Void
    let onDisconnect: () -> Void
    let onSignin: () -> Void

    func makeCoordinator() -> Coordinator {
        Coordinator(self)
    }

    func makeUIView(context: Context) -> WKWebView {
        let config = WKWebViewConfiguration()
        if pairing.url == pairing.local { config.websiteDataStore = .nonPersistent() }
        let content = WKUserContentController()
        // LAN の WebView は閉じると localStorage が消える。接続経路によらず端末の並び順を引き継ぐ。
        let order = UserDefaults.standard.string(forKey: "tabOrder") ?? ""
        // 画面は localStorage のトークンを読む。読み込みの前に、つないだ先の場所でだけ入れておく
        content.addUserScript(WKUserScript(
            source: """
            if (location.origin === \(js(origin(pairing.url)))) {
              window.mornNotifications = true;
              try { localStorage.setItem("morndeck.token", \(js(pairing.token))); } catch (e) {}
              const order = \(js(order));
              if (order && !sessionStorage.getItem("morndeck.orderLoaded")) {
                localStorage.setItem("morndeck.tabOrder", order);
              }
              sessionStorage.setItem("morndeck.orderLoaded", "1");
            }
            """,
            injectionTime: .atDocumentStart,
            forMainFrameOnly: true
        ))
        content.add(WeakHandler(context.coordinator), name: "morndeck")
        config.userContentController = content
        let web = WKWebView(frame: .zero, configuration: config)
        web.navigationDelegate = context.coordinator
        web.uiDelegate = context.coordinator
        web.isOpaque = false
        web.backgroundColor = .systemBackground
        // 余白は画面の CSS (env(safe-area-inset-*)) が持つ
        web.scrollView.contentInsetAdjustmentBehavior = .never
        web.scrollView.bounces = false
        web.allowsBackForwardNavigationGestures = true
        web.load(URLRequest(url: start, timeoutInterval: pairing.url == pairing.local ? 5 : 30))
        context.coordinator.loadedReloads = reloads
        return web
    }

    func updateUIView(_ web: WKWebView, context: Context) {
        context.coordinator.parent = self
        if context.coordinator.loadedReloads != reloads {
            context.coordinator.loadedReloads = reloads
            web.load(URLRequest(url: start, timeoutInterval: pairing.url == pairing.local ? 5 : 30))
        }
    }

    static func dismantleUIView(_ web: WKWebView, coordinator: Coordinator) {
        web.configuration.userContentController.removeScriptMessageHandler(forName: "morndeck")
    }

    final class Coordinator: NSObject, WKNavigationDelegate, WKUIDelegate, WKScriptMessageHandler {
        var parent: DeckWebView
        var loadedReloads = 0

        init(_ parent: DeckWebView) {
            self.parent = parent
        }

        private func isDeck(_ url: URL) -> Bool {
            url.scheme == "https" && url.host == parent.pairing.url.host && url.port == parent.pairing.url.port
                && url.path.hasPrefix(parent.pairing.url.path)
        }

        // /mdeck の外 (返事の中のリンクなど) は Safari で開く
        func webView(_ web: WKWebView, decidePolicyFor action: WKNavigationAction,
                     decisionHandler: @escaping (WKNavigationActionPolicy) -> Void) {
            guard let url = action.request.url else { return decisionHandler(.cancel) }
            if isDeck(url) || url.scheme == "about" {
                return decisionHandler(.allow)
            }
            if ["http", "https", "mailto"].contains(url.scheme ?? "") {
                UIApplication.shared.open(url)
            }
            decisionHandler(.cancel)
        }

        // tailscale serve は、mdeck app が止まっていても 502 のページを返す。空の画面を出さずに理由を知らせる
        func webView(_ web: WKWebView, decidePolicyFor response: WKNavigationResponse,
                     decisionHandler: @escaping (WKNavigationResponsePolicy) -> Void) {
            guard response.isForMainFrame, let status = (response.response as? HTTPURLResponse)?.statusCode, status >= 400 else {
                return decisionHandler(.allow)
            }
            decisionHandler(.cancel)
            parent.onLoad(L.httpFailure(status))
        }

        // target="_blank" のリンク
        func webView(_ web: WKWebView, createWebViewWith configuration: WKWebViewConfiguration,
                     for action: WKNavigationAction, windowFeatures: WKWindowFeatures) -> WKWebView? {
            if let url = action.request.url, ["http", "https"].contains(url.scheme ?? "") {
                UIApplication.shared.open(url)
            }
            return nil
        }

        func webView(_ web: WKWebView, didReceive challenge: URLAuthenticationChallenge,
                     completionHandler: @escaping (URLSession.AuthChallengeDisposition, URLCredential?) -> Void) {
            let space = challenge.protectionSpace
            let pair = parent.pairing
            guard pair.url == pair.local else { return completionHandler(.performDefaultHandling, nil) }
            guard space.authenticationMethod == NSURLAuthenticationMethodServerTrust,
                  space.host.lowercased() == pair.url.host?.lowercased(), space.port == pair.url.port,
                  let trust = space.serverTrust,
                  let cert = (SecTrustCopyCertificateChain(trust) as? [SecCertificate])?.first,
                  SHA256.hash(data: SecCertificateCopyData(cert) as Data).map({ String(format: "%02x", $0) }).joined() == pair.pin
            else {
                completionHandler(.cancelAuthenticationChallenge, nil)
                parent.onLoad(L.networkFailure(NSURLErrorServerCertificateUntrusted))
                return
            }
            completionHandler(.useCredential, URLCredential(trust: trust))
        }

        func webView(_ web: WKWebView, didFinish navigation: WKNavigation!) {
            parent.onLoad(nil)
            UNUserNotificationCenter.current().getNotificationSettings { [weak web] settings in
                let allowed = settings.authorizationStatus != .denied
                DispatchQueue.main.async {
                    web?.evaluateJavaScript("window.mornNotifications = \(allowed); window.dispatchEvent(new Event('mornPermission'))")
                }
            }
        }

        func webView(_ web: WKWebView, didFail navigation: WKNavigation!, withError error: Error) {
            failed(error)
        }

        func webView(_ web: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error) {
            failed(error)
        }

        private func failed(_ error: Error) {
            let e = error as NSError
            // 102 は上の応答の判定で自分が止めたもの (理由はもう出ている)
            if e.code == NSURLErrorCancelled || (e.domain == "WebKitErrorDomain" && e.code == 102) { return }
            parent.onLoad(L.networkFailure(e.code))
        }

        func userContentController(_ controller: WKUserContentController, didReceive message: WKScriptMessage) {
            guard message.frameInfo.isMainFrame, let url = message.webView?.url, isDeck(url),
                  let key = message.body as? String else { return }
            let center = UNUserNotificationCenter.current()
            switch key {
            case "tabOrder:execution", "tabOrder:name":
                UserDefaults.standard.set(String(key.dropFirst("tabOrder:".count)), forKey: "tabOrder")
            case "offline":
                if parent.pairing.url == parent.pairing.local { parent.onDisconnect() }
            case "signin":
                parent.onSignin()
            case "allowNotifications":
                center.requestAuthorization(options: [.alert, .sound]) { [weak web = message.webView] granted, _ in
                    DispatchQueue.main.async {
                        web?.evaluateJavaScript("window.mornNotifications = \(granted); window.dispatchEvent(new Event('mornPermission'))")
                    }
                }
            case "notifyAsk", "notifyDone":
                let content = UNMutableNotificationContent()
                content.title = "MornDeckApp"
                content.body = key == "notifyAsk"
                    ? (L.ja ? "回答が必要です" : "An agent needs your answer")
                    : (L.ja ? "作業が完了しました" : "An agent finished working")
                content.sound = .default
                center.add(UNNotificationRequest(identifier: UUID().uuidString, content: content, trigger: nil)) { _ in }
            default: break
            }
        }
    }
}

/// WKUserContentController は登録したハンドラーを強く持つので、間に挟んで循環を切る
private final class WeakHandler: NSObject, WKScriptMessageHandler {
    weak var target: WKScriptMessageHandler?

    init(_ target: WKScriptMessageHandler) {
        self.target = target
    }

    func userContentController(_ controller: WKUserContentController, didReceive message: WKScriptMessage) {
        target?.userContentController(controller, didReceive: message)
    }
}

private func origin(_ url: URL) -> String {
    var c = URLComponents()
    c.scheme = url.scheme
    c.host = url.host
    c.port = url.port
    return c.string ?? ""
}

/// JS の文字列リテラルにする (JSON の文字列と同じ書き方)
private func js(_ s: String) -> String {
    let data = (try? JSONEncoder().encode(s)) ?? Data("\"\"".utf8)
    return String(decoding: data, as: UTF8.self)
}
