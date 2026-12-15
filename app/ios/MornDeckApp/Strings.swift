import Foundation

/// 画面の言葉。Web の画面と同じく、端末の言語が日本語なら日本語、ほかは英語
enum L {
    static let ja = Locale.preferredLanguages.first?.hasPrefix("ja") ?? false

    static var tagline: String { ja ? "Mac の mdeck のタブと、チャットで話す" : "Chat with the tabs of mdeck on your Mac" }
    static var stepsTitle: String { ja ? "はじめに" : "Before you start" }
    static var step1: String { ja ? "この端末に Tailscale を入れ、Mac と同じ tailnet にログインします。" : "Install Tailscale on this device and sign in to the same tailnet as your Mac." }
    static var step2: String { ja ? "Mac で mdeck app pair を実行し、出た QR コードかリンクを用意します。" : "Run mdeck app pair on your Mac to get a QR code or a link." }
    static var scan: String { ja ? "QR コードを読む" : "Scan QR code" }
    static var paste: String { ja ? "リンクを貼り付け" : "Paste the link" }
    static var pasteHint: String { ja ? "またはリンクを貼り付け" : "Or paste the link" }
    static var linkPlaceholder: String { "https://…/mdeck/#token=…" }
    static var connect: String { ja ? "つなぐ" : "Connect" }
    static var badLink: String { ja ? "mdeck app pair のリンクではありません。" : "This is not a link from mdeck app pair." }
    static var saveFailed: String { ja ? "キーチェーンに保存できませんでした。" : "Could not save to the keychain." }
    static var tokenRejected: String { ja ? "トークンが合いません。Mac でもう一度 mdeck app pair を実行して、つなぎ直してください。" : "The token was rejected. Run mdeck app pair on your Mac again and reconnect." }
    static var cannotReach: String { ja ? "Mac につながりません" : "Cannot reach your Mac" }
    static func httpFailure(_ status: Int) -> String {
        switch status {
        case 502, 503, 504:
            ja ? "Mac には届きましたが、mdeck app が動いていません。Mac で mdeck app を実行してください。"
                : "Your Mac was reached, but mdeck app is not running. Run mdeck app on your Mac."
        case 404:
            ja ? "Mac には届きましたが、この場所に画面がありません。Mac で mdeck app pair を実行して、つなぎ直してください。"
                : "Your Mac was reached, but the page is not there. Run mdeck app pair on your Mac and reconnect."
        default:
            ja ? "Mac からエラーが返りました (HTTP \(status))。" : "Your Mac returned an error (HTTP \(status))."
        }
    }
    static func networkFailure(_ code: Int) -> String {
        switch code {
        case NSURLErrorCannotFindHost, NSURLErrorDNSLookupFailed:
            ja ? "Mac の名前が見つかりません。この端末の Tailscale をオンにして、Mac と同じ tailnet にログインしているか確かめてください。"
                : "Your Mac's name was not found. Turn on Tailscale on this device and check that it is signed in to the same tailnet as your Mac."
        case NSURLErrorNotConnectedToInternet:
            ja ? "この端末がネットワークにつながっていません。" : "This device is offline."
        default:
            ja ? "この端末の Tailscale がオンか、Mac が起きているかを確かめてください (\(code))。"
                : "Check that Tailscale is on on this device and that your Mac is awake (\(code))."
        }
    }
    static var retry: String { ja ? "もう一度" : "Try again" }
    static var unpair: String { ja ? "つなぎ直す" : "Reconnect" }
    static var scanTitle: String { ja ? "QR コードを読む" : "Scan QR code" }
    static var cancel: String { ja ? "やめる" : "Cancel" }
    static var cameraUnavailable: String { ja ? "この端末ではカメラで読めません。リンクを貼り付けてください。" : "This device cannot scan. Paste the link instead." }
}
